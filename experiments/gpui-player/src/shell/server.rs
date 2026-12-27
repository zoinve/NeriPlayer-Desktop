use super::*;
use neri_model::{ServerSongRef, server_song::ServerResourceKind};
use neri_platform::api::subsonic::{
    AccountStore, Credentials, ServerProfile, SubsonicClient,
    library::{AlbumOrder, BrowseRequest as Request, ServerPage},
};

#[derive(Clone, Copy)]
pub(super) enum Command {
    Profiles,
    Select(usize),
    Albums,
    Artists,
    Playlists,
    Favorites,
    Random,
    Songs,
    Open(usize),
    Back,
    More,
}

#[derive(Default)]
pub(super) struct Server {
    pub loaded: bool,
    pub address: String,
    pub username: String,
    pub rows: Vec<TrackInfo>,
    profiles: Vec<ServerProfile>,
    selected: Option<String>,
    links: Vec<(String, Request)>,
    stack: Vec<Request>,
    more: bool,
    serial: u64,
    message: String,
}

pub(super) fn bound(song: &ServerSongRef) -> Result<SubsonicClient, String> {
    let store = AccountStore::shared();
    let c = store
        .credentials(&song.profile_id)
        .map_err(|_| "服务器不可用")?;
    Ok(client(c)?.with_store(store.clone()))
}
pub(super) fn lyrics(t: &TrackInfo, words: bool) -> Option<crate::local::Lyrics> {
    use neri_library::lyrics::manager::LyricsManager;
    let http = crate::shell::http()
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let mgr = LyricsManager::new(&http).with_match_preferences(&t.album, words);
    let rt = runtime().ok()?;
    let result = if t.source == neri_model::TrackSource::Subsonic {
        let song = ServerSongRef::from_track_id(&t.id)?;
        rt.block_on(mgr.fetch_server_lyrics(
            Ok(bound(&song).ok()?),
            &song,
            &t.title,
            &t.artist,
            t.duration_ms,
        ))
    } else {
        let yt = (t.source == neri_model::TrackSource::Youtube).then_some(t.id.as_str());
        rt.block_on(
            mgr.fetch_lyrics(
                &t.title,
                &t.artist,
                t.duration_ms / 1000,
                None,
                (t.source == neri_model::TrackSource::Netease)
                    .then(|| t.id.parse().ok())
                    .flatten(),
                None,
                yt,
            ),
        )
    }
    .ok()?;
    (!result.lines.is_empty()).then(|| crate::local::Lyrics::sourced(result.lines, result.source))
}
fn client(c: Credentials) -> Result<SubsonicClient, String> {
    let http = routing::transport("subsonic", 25, |b| {
        b.redirect(reqwest::redirect::Policy::none())
    })?;
    Ok(SubsonicClient::new(http, c))
}
fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "网络初始化失败".into())
}
pub(super) fn stream(id: &str) -> Result<String, String> {
    let song = ServerSongRef::from_track_id(id).ok_or("服务器歌曲编号无效")?;
    Ok(song.resource_url(ServerResourceKind::Stream))
}

impl Server {
    fn reset(&mut self) {
        self.stack.clear();
        self.rows.clear();
        self.links.clear();
        self.more = false;
        self.serial += 1;
    }
    pub fn connect(&mut self, password: String, cx: &mut Context<Player>) {
        let Ok(profile) = ServerProfile::draft("", &self.address, &self.username) else {
            self.message = "请检查服务器地址与用户名".into();
            return;
        };
        self.profiles(Some(Credentials { profile, password }), cx);
    }
    fn profiles(&mut self, add: Option<Credentials>, cx: &mut Context<Player>) {
        self.reset();
        let serial = self.serial;
        self.message = "正在读取服务器账号…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let store = AccountStore::shared();
                    if let Some(c) = add {
                        runtime()?
                            .block_on(client(c.clone())?.ping())
                            .map_err(|_| "服务器验证失败")?;
                        store.add(c).map_err(|_| "账号重复或无法保存")?;
                    }
                    store
                        .profiles()
                        .map_err(|_| String::from("无法读取服务器配置"))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = &mut p.shell.as_mut().unwrap().server;
                if s.serial != serial {
                    return;
                }
                match result {
                    Ok(profiles) => {
                        s.loaded = true;
                        s.profiles = profiles.into_iter().filter(|v| v.enabled).collect();
                        s.selected = None;
                        s.message = "Navidrome / OpenSubsonic".into();
                    }
                    Err(e) => s.message = e,
                }
                p.refresh();
                cx.notify();
            });
        })
        .detach();
    }
    pub fn search(&mut self, query: String, cx: &mut Context<Player>) {
        self.browse(
            Request::Songs {
                query,
                offset: 0,
                size: 100,
            },
            cx,
        );
    }
    pub fn command(&mut self, cmd: Command, cx: &mut Context<Player>) {
        use Command::*;
        let req = match cmd {
            Profiles => return self.profiles(None, cx),
            Select(i) => {
                let Some(profile) = self.profiles.get(i) else {
                    return;
                };
                self.selected = Some(profile.id.clone());
                self.reset();
                Request::Albums {
                    order: AlbumOrder::Newest,
                    offset: 0,
                    size: 100,
                }
            }
            Albums => Request::Albums {
                order: AlbumOrder::Name,
                offset: 0,
                size: 100,
            },
            Artists => Request::Artists,
            Playlists => Request::Playlists,
            Favorites => Request::Favorites,
            Random => Request::Random { size: 50 },
            Songs => return self.search(String::new(), cx),
            Open(i) => {
                let Some((_, r)) = self.links.get(i) else {
                    return;
                };
                r.clone()
            }
            Back => {
                if self.stack.len() < 2 {
                    return;
                }
                self.stack.pop();
                self.stack.pop().unwrap()
            }
            More => {
                let Some(mut r) = self.stack.last().cloned() else {
                    return;
                };
                match &mut r {
                    Request::Songs { offset, size, .. } | Request::Albums { offset, size, .. } => {
                        *offset = offset.saturating_add(*size)
                    }
                    _ => return,
                }
                r
            }
        };
        self.browse(req, cx);
    }
    fn browse(&mut self, req: Request, cx: &mut Context<Player>) {
        let Some(profile) = self.selected.clone() else {
            return;
        };
        self.serial += 1;
        let serial = self.serial;
        self.message = "正在加载曲库…".into();
        cx.spawn(async move |this, cx| {
            let request = req.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let store = AccountStore::shared();
                    let c = store.credentials(&profile).map_err(|_| "服务器不可用")?;
                    let api = client(c)?.with_store(store.clone());
                    runtime()?
                        .block_on(api.browse(&request))
                        .map_err(|_| String::from("无法读取服务器曲库"))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = &mut p.shell.as_mut().unwrap().server;
                if serial != s.serial {
                    return;
                }
                match result {
                    Ok(page) => s.accept(req, page),
                    Err(e) => s.message = e,
                }
                p.refresh();
                cx.notify();
            });
        })
        .detach();
    }
    fn accept(&mut self, req: Request, page: ServerPage) {
        if self.stack.last() != Some(&req) {
            self.stack.push(req);
        }
        self.more = page.has_more;
        self.links = page
            .artists
            .into_iter()
            .map(|v| (v.name, Request::Artist { id: v.id }))
            .chain(page.albums.into_iter().map(|v| {
                let r = if v.playlist {
                    Request::Playlist { id: v.id }
                } else {
                    Request::Album { id: v.id }
                };
                (format!("{} · {}", v.name, v.artist), r)
            }))
            .collect();
        self.rows = page
            .songs
            .into_iter()
            .filter_map(|mut t| {
                t.url = stream(&t.id).ok()?;
                Some(t)
            })
            .collect();
        self.message = format!("{} 个条目 · {} 首歌曲", self.links.len(), self.rows.len());
    }
    pub fn toolbar(&self, cx: &mut Context<Player>) -> Div {
        use super::Action::{Edit, Server as Cmd};
        use Command::*;
        let mut bar = column().gap_2().child(
            row()
                .flex_wrap()
                .child(button("添加服务器", false, Edit(input::Kind::Address), cx))
                .child(button("刷新账号", false, Cmd(Profiles), cx))
                .children(self.profiles.iter().enumerate().map(|(i, p)| {
                    button(
                        format!("{} · {}", p.label, p.username),
                        self.selected.as_ref() == Some(&p.id),
                        Cmd(Select(i)),
                        cx,
                    )
                })),
        );
        if self.selected.is_some() {
            bar = bar.child(
                row()
                    .flex_wrap()
                    .children(
                        [
                            ("返回", Back),
                            ("歌曲", Songs),
                            ("专辑", Albums),
                            ("歌手", Artists),
                            ("歌单", Playlists),
                            ("收藏", Favorites),
                            ("随机", Random),
                        ]
                        .into_iter()
                        .map(|(l, c)| button(l, false, Cmd(c), cx)),
                    )
                    .child(button("搜索", false, Edit(input::Kind::ServerSearch), cx))
                    .when(self.more, |d| {
                        d.child(button("下一页", true, Cmd(More), cx))
                    }),
            );
        }
        bar.child(self.message.clone())
            .when(!self.links.is_empty(), |d| {
                let height = if self.rows.is_empty() { 280. } else { 112. };
                d.child(
                    uniform_list(
                        "server-items",
                        self.links.len(),
                        cx.processor(|p, range: std::ops::Range<usize>, _, cx| {
                            let links = &p.shell.as_ref().unwrap().server.links;
                            range
                                .filter_map(|i| {
                                    links.get(i).map(|(name, _)| {
                                        button(name.clone(), false, Cmd(Open(i)), cx)
                                    })
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .h(px(height)),
                )
            })
    }
}

pub(super) fn verify() {
    let Some(port) = std::env::var("NERI_TEST_PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
    else {
        return;
    };
    let profile = ServerProfile::draft("", &format!("http://127.0.0.1:{port}"), "fixture").unwrap();
    let api = client(Credentials {
        profile,
        password: "fixture-only".into(),
    })
    .unwrap();
    let rt = runtime().unwrap();
    rt.block_on(api.ping()).unwrap();
    let mut s = Server::default();
    let req = Request::Playlists;
    s.accept(req.clone(), rt.block_on(api.browse(&req)).unwrap());
    let req = s.links[0].1.clone();
    assert!(matches!(&req,Request::Playlist{id} if id=="test-list"));
    s.accept(req.clone(), rt.block_on(api.browse(&req)).unwrap());
    assert_eq!(s.rows.len(), 2);
    assert_ne!(s.rows[0].url, s.rows[1].url);
    assert!(s.rows[0].url.contains("neri-server.invalid"));
    assert!(
        !serde_json::to_string(&s.rows)
            .unwrap()
            .contains("fixture-only")
    );
    println!("PASS Subsonic loopback ping -> playlists -> 2 distinct unsigned stream references");
}
