use super::*;
use neri_common::security;
use neri_platform::{
    api::youtube::playlist,
    auth::state::{AuthState, YouTubeAuth},
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(in crate::shell) enum Op {
    Local(bool),
    Sync,
    Disconnect,
    Open(usize),
}
struct Card {
    id: String,
    title: String,
    sub: String,
    cover: String,
}
#[derive(Default)]
pub(in crate::shell) struct Library {
    pub auth: Option<YouTubeAuth>,
    pub local: bool,
    cards: Vec<Card>,
    pub(in crate::shell) serial: u64,
    busy: bool,
    note: String,
}
fn walk<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Array(items) => {
            for item in items {
                walk(item, key, out)
            }
        }
        Value::Object(map) => {
            for (k, item) in map {
                if k == key {
                    out.push(item)
                } else {
                    walk(item, key, out)
                }
            }
        }
        _ => {}
    }
}
fn values<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    let mut found = vec![];
    walk(v, key, &mut found);
    found
}
fn strings<'a>(v: &'a Value, key: &str) -> Vec<&'a str> {
    values(v, key)
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}
fn card(v: &Value) -> Option<Card> {
    let modern = v.get("lockupViewModel");
    let r = modern.or_else(|| v.get("musicTwoRowItemRenderer"))?;
    let raw = r
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .or_else(|| r.get("contentId"))
        .and_then(Value::as_str)
        .or_else(|| strings(r, "browseId").first().copied())?;
    if raw.is_empty()
        || raw.starts_with("UC")
        || raw.starts_with("MP")
        || raw.starts_with("FE")
        || r["contentType"]
            .as_str()
            .is_some_and(|s| !s.contains("PLAYLIST"))
    {
        return None;
    }
    let id = playlist::normalize_playlist_browse_id(raw);
    let (title, sub, image, key) = if modern.is_some() {
        let meta = r.get("metadata").unwrap_or(r);
        let labels = strings(meta, "content");
        let title = meta
            .pointer("/lockupMetadataViewModel/title/content")
            .and_then(Value::as_str)
            .unwrap_or(*labels.first()?);
        (
            title.to_owned(),
            labels
                .into_iter()
                .filter(|s| *s != title)
                .take(6)
                .collect::<Vec<_>>()
                .join(" · "),
            r.get("contentImage").unwrap_or(r),
            "sources",
        )
    } else {
        (
            strings(&r["title"], "text").concat(),
            strings(&r["subtitle"], "text").concat(),
            r,
            "thumbnails",
        )
    };
    if title.trim().is_empty() {
        return None;
    }
    let cover = values(image, key)
        .into_iter()
        .filter_map(Value::as_array)
        .find_map(|a| a.iter().rev().find_map(|t| t["url"].as_str()))
        .unwrap_or("")
        .to_owned();
    Some(Card {
        id,
        title,
        sub,
        cover,
    })
}
fn cards(root: &Value) -> Vec<Card> {
    fn collect(v: &Value, seen: &mut HashSet<String>, out: &mut Vec<Card>) {
        if let Some(c) = card(v) {
            if seen.insert(c.id.clone()) {
                out.push(c)
            }
            return;
        }
        match v {
            Value::Array(a) => {
                for i in a {
                    collect(i, seen, out)
                }
            }
            Value::Object(o) => {
                for (k, i) in o {
                    if k != "_neriLibraryContinuationPages" {
                        collect(i, seen, out)
                    }
                }
            }
            _ => {}
        }
    }
    let mut seen = HashSet::new();
    let mut out = vec![];
    collect(root, &mut seen, &mut out);
    collect(&root["_neriLibraryContinuationPages"], &mut seen, &mut out);
    out
}
pub(in crate::shell) async fn mod_snapshot(
    auth: YouTubeAuth,
    id: &str,
) -> Result<Vec<TrackInfo>, String> {
    let (_, data) = fetch_music(Some(auth), Some(id.to_owned()), false).await?;
    Ok(youtube::entries(&data)
        .into_iter()
        .map(|(t, _)| t)
        .collect())
}
pub(in crate::shell) async fn mod_library(
    auth: YouTubeAuth,
    what: &str,
    id: &str,
) -> Result<Value, String> {
    let api = YouTubeClient::with_transport(client()?);
    match what {
        "lyrics" => Ok(api
            .get_lyrics(id)
            .await
            .map_err(|_| "歌词读取失败")?
            .map_or(Value::Null, |l| json!({"lyric":l}))),
        "recommended" | "playlists" => {
            let data = if what == "recommended" {
                api.get_home_feed(&auth).await.map_err(|_| "推荐读取失败")?
            } else {
                fetch_music(Some(auth), None, false).await?.1
            };
            Ok(Value::Array(cards(&data).into_iter().map(|c|if what=="recommended"{
                json!({"id":c.id,"platform":"youtube","kind":"playlist","title":c.title,"creator":c.sub,"coverUrl":c.cover,"editable":false,"songCount":null})
            }else{json!({"id":c.id,"title":c.title,"coverUrl":c.cover,"liked":false,"songCount":null})}).collect()))
        }
        _ => {
            let (_, data) = fetch_music(Some(auth), Some(id.to_owned()), false).await?;
            Ok(Value::Array(
                youtube::entries(&data)
                    .iter()
                    .map(|(t, _)| mods::share(t))
                    .collect(),
            ))
        }
    }
}
fn saved() -> Option<YouTubeAuth> {
    let raw = security::get_secret(security::AUTH_STATE_KEY).ok()??;
    serde_json::from_str::<AuthState>(&raw).ok()?.youtube
}
async fn fetch_music(
    auth: Option<YouTubeAuth>,
    id: Option<String>,
    fixture: bool,
) -> Result<(YouTubeAuth, Value), &'static str> {
    let auth = if fixture {
        Some(
            serde_json::from_value(
                json!({"cookies":[{"name":"SAPISID","value":"fixture","domain":".youtube.com"}]}),
            )
            .unwrap(),
        )
    } else {
        auth.or_else(saved)
    };
    let auth = playlist::playlist_session(auth.as_ref())
        .ok_or("未找到有效会话，请先在本机原版登录 YouTube Music")?;
    if fixture {
        let data = if let Some(id) = id {
            assert_eq!(id, "VLPL2");
            let song = |id: &str| json!({"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":id},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":id}]}}}]}});
            json!({"contents":[song("track1"),song("track2")]})
        } else {
            let old = json!({"musicTwoRowItemRenderer":{"navigationEndpoint":{"browseEndpoint":{"browseId":"VLLM"}},"title":{"runs":[{"text":"喜欢的音乐"}]},"subtitle":{"runs":[{"text":"128 首歌曲"}]},"thumbnailRenderer":{"thumbnails":[{"url":"https://i.ytimg.com/vi/M7lc1UVf-VE/hqdefault.jpg"}]}}});
            let new = json!({"lockupViewModel":{"contentId":"PL2","metadata":{"lockupMetadataViewModel":{"title":{"content":"午后 · 轻音乐"},"metadata":{"content":"32 首歌曲"}}}}});
            playlist::expand_library_continuations(
                json!({"items":[old.clone()],"nextContinuationData":{"continuation":"second"}}),
                |token| {
                    assert_eq!(token, "second");
                    std::future::ready(Ok(json!({"items":[old,new]})))
                },
            )
            .await
        };
        return Ok((auth.clone(), data));
    }
    let api = YouTubeClient::with_transport(client().map_err(|_| "网络初始化失败")?);
    let (data, update) = if let Some(id) = id {
        playlist::fetch_playlist_detail_pages(&api, &id, Some(auth), 80).await
    } else {
        api.get_library_playlists(auth).await
    }
    .map_err(|_| "读取失败，请检查网络或重新登录")?;
    let next = update.map(|u| u.updated).unwrap_or_else(|| auth.clone());
    if playlist::playlist_session(Some(&next)).is_none() {
        return Err("会话已失效，请重新登录");
    }
    Ok((next, data))
}
impl Explore {
    pub(in crate::shell) fn from_library(&self) -> bool {
        self.library_detail
    }
}
impl Library {
    pub(in crate::shell) fn home_cards(&self) -> impl Iterator<Item = (usize, &str, &str)> {
        self.cards
            .iter()
            .enumerate()
            .map(|(i, c)| (i, c.title.as_str(), c.cover.as_str()))
    }
    pub fn verify_cards(&self) {
        assert_eq!(self.cards.len(), 2);
        assert_eq!(self.cards[0].id, "VLLM");
        assert!(self.cards[0].cover.starts_with("https://i.ytimg.com/"));
        assert_eq!(self.cards[1].title, "午后 · 轻音乐");
        assert_eq!(self.cards[1].sub, "32 首歌曲");
        println!(
            "PASS YouTube fixture session, library continuation, dedup, legacy cover and lockup metadata"
        );
    }
    pub fn toolbar(&self, cx: &mut Context<Player>) -> Div {
        let b = |label, active, op, cx: &mut Context<Player>| {
            button(label, active, Action::Music(op), cx)
        };
        row()
            .flex_wrap()
            .child(b("账号歌单", !self.local, Op::Local(false), cx))
            .child(b("本机收藏", self.local, Op::Local(true), cx))
            .child(div().flex_1())
            .child(button(
                "搜索歌单",
                false,
                Action::SearchVideo(Provider::Featured, false),
                cx,
            ))
            .when(!self.local, |r| {
                r.child(b(
                    if self.busy {
                        "正在同步…"
                    } else if self.auth.is_some() {
                        "刷新"
                    } else {
                        "使用本机登录"
                    },
                    false,
                    Op::Sync,
                    cx,
                ))
                .when(self.auth.is_some() || self.busy, |r| {
                    r.child(b("断开", false, Op::Disconnect, cx))
                })
            })
    }
    pub fn view(&self, cx: &mut Context<Player>) -> Div {
        let mut v = column().min_h_0().flex_1().gap_2();
        if !self.note.is_empty() {
            v = v.child(self.note.clone())
        }
        if self.cards.is_empty() {
            return v
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .size(px(78.))
                        .rounded_full()
                        .bg(rgba(0xff00331a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0xff0033))
                        .child(symbol(14, 38.)),
                )
                .child("YouTube Music")
                .child(div().text_sm().opacity(0.65).child(if self.busy {
                    "正在读取歌单…"
                } else if self.auth.is_some() {
                    "暂无歌单"
                } else {
                    "使用本机原版登录态同步账号歌单"
                }));
        }
        v.child(
            uniform_list(
                "yt-library",
                self.cards.len(),
                cx.processor(|p, range: std::ops::Range<usize>, _, cx| {
                    let s = p.shell.as_mut().unwrap();
                    range
                        .filter_map(|i| {
                            let c = s.music.cards.get(i)?;
                            let cover = if c.cover.is_empty() {
                                div()
                                    .size(px(48.))
                                    .rounded_xl()
                                    .bg(rgba(0xff00331a))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(0xff0033))
                                    .child(symbol(14, 22.))
                            } else {
                                s.cloud.library_cover(&c.cover, cx)
                            };
                            Some(
                                row()
                                    .id(("yt-list", i))
                                    .w_full()
                                    .h(px(68.))
                                    .px_3()
                                    .gap(px(14.))
                                    .rounded_xl()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgba(0x99999920)))
                                    .child(cover)
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(c.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .opacity(0.68)
                                                    .child(if c.sub.is_empty() {
                                                        "YouTube Music".into()
                                                    } else {
                                                        c.sub.clone()
                                                    }),
                                            ),
                                    )
                                    .child(symbol(41, 20.).opacity(0.6))
                                    .on_click(cx.listener(move |p, _, _, cx| {
                                        p.act(Action::Music(Op::Open(i)), cx)
                                    })),
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h_0(),
        )
    }
}
impl Player {
    pub(in crate::shell) fn music_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        s.batch = None;
        let m = &mut s.music;
        match op {
            Op::Local(local) => {
                m.local = local;
                return self.refresh();
            }
            Op::Disconnect => {
                s.home.reset();
                *m = Library {
                    serial: m.serial + 1,
                    ..Default::default()
                };
                if s.explore.library_detail {
                    s.explore
                        .search(Provider::Youtube, String::new(), false, cx)
                }
                s.cancel_open();
                return self.refresh();
            }
            Op::Sync if m.busy => return,
            _ => {}
        }
        let detail = if let Op::Open(i) = op {
            let Some(c) = m.cards.get(i) else { return };
            let e = &mut s.explore;
            e.search(Provider::Youtube, String::new(), false, cx);
            e.provider = Provider::Detail(false);
            e.library_detail = true;
            e.query = c.id.clone();
            e.profile.cover = Some(c.cover.clone());
            e.heading = c.title.clone();
            e.message = "正在读取…".into();
            s.page = Page::Explore;
            s.field = Default::default();
            Some((c.id.clone(), e.serial))
        } else {
            None
        };
        m.serial += 1;
        m.note.clear();
        m.busy = true;
        let serial = m.serial;
        let auth = m.auth.clone();
        let fixture = s.smoke && std::env::var_os("NERI_YT_LIBRARY_CAPTURE").is_some();
        let (id, detail_serial) = detail.unzip();
        self.refresh();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| "网络初始化失败")?
                        .block_on(fetch_music(auth, id, fixture))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                let m = &mut s.music;
                if m.serial != serial {
                    return;
                }
                m.busy = false;
                let e = &mut s.explore;
                let (auth, body) = match result {
                    Ok(r) => r,
                    Err(msg) => {
                        if detail_serial == Some(e.serial) {
                            e.message = msg.into()
                        } else {
                            m.note = msg.into()
                        }
                        cx.notify();
                        return;
                    }
                };
                m.auth = Some(auth);
                s.home.reset();
                let partial = body["_neriContinuationIncomplete"].as_bool() == Some(true);
                if let Some(key) = detail_serial {
                    let warning = if partial {
                        "部分曲目未能加载"
                    } else {
                        ""
                    };
                    e.accept(key, Ok((youtube::entries(&body), None, warning)));
                } else {
                    let rows = cards(&body);
                    if !partial || m.cards.is_empty() {
                        m.cards = rows
                    }
                    if partial {
                        m.note = "歌单未完整加载，请刷新重试".into()
                    }
                }
                p.refresh();
                cx.notify()
            });
        })
        .detach();
    }
}
