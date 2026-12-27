use super::*;
use cloud::Section;
use explore::Provider;
use neri_platform::{
    api::netease::{
        client::NeteaseClient,
        playlist_sync::{NeteaseSyncMessage, NeteaseSyncSong},
    },
    auth::state::YouTubeAuth,
};

pub(super) struct Unlike {
    pub prompt: String,
    epoch: u64,
    ids: Vec<u64>,
}
struct Account {
    net: Option<Arc<NeteaseClient>>,
    uid: Option<u64>,
    bili: Option<Arc<reqwest::cookie::Jar>>,
    yt: Option<YouTubeAuth>,
    season: Option<Provider>,
    folders: Value,
    epoch: u64,
}
enum Reply {
    Snapshot(Vec<TrackInfo>),
    Data(Value),
    Confirm(Unlike),
    Likes(Vec<u64>, bool, Value),
}
fn number(id: &str) -> Result<u64, String> {
    id.parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id && *n <= 9007199254740991)
        .ok_or("平台编号错误".into())
}
fn songs(rows: Vec<TrackInfo>) -> Value {
    Value::Array(rows.iter().map(share).collect())
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v[k].as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("缺少 {k}"))
}
impl Account {
    async fn match_one(&self, platform: &str, t: &Value, signed: bool) -> Result<Value, String> {
        field(t, "title")?;
        if t["source"] == platform {
            return Ok(json!({"song":t,"score":100,"sure":true}));
        }
        if !signed {
            return Err("平台未登录".into());
        }
        let (query, retry) = matching::queries(t);
        let mut items = self
            .search(platform, &query)
            .await?
            .iter()
            .map(share)
            .collect::<Vec<_>>();
        let mut hit = matching::closest(t, &items)?;
        if hit["sure"] != true
            && let Some(q) = retry
        {
            items.extend(self.search(platform, &q).await?.iter().map(share));
            hit = matching::closest(t, &items)?;
        }
        if let Some(i) = hit["index"].as_u64() {
            hit.as_object_mut().unwrap().remove("index");
            hit["song"] = items[i as usize].clone()
        }
        Ok(hit)
    }
    async fn search(&self, platform: &str, q: &str) -> Result<Vec<TrackInfo>, String> {
        let q: String = q.chars().take(200).collect();
        match platform {
            "netease" => {
                cloud::Cloud::mod_rows(
                    self.net.as_ref().ok_or("未登录")?,
                    self.uid.ok_or("未登录")?,
                    Section::Search,
                    q,
                )
                .await
            }
            "youtube" => explore::mod_tracks(Provider::Youtube, &q, None).await,
            _ => explore::mod_tracks(Provider::Music, &q, self.bili.clone()).await,
        }
    }
    async fn run(&self, op: &str, v: &Value, confirmed: Option<Unlike>) -> Result<Reply, String> {
        let data = |x| Ok(Reply::Data(x));
        let signed = [self.uid.is_some(), self.bili.is_some(), self.yt.is_some()];
        let names = [
            ("netease", "网易云音乐"),
            ("bilibili", "哔哩哔哩"),
            ("youtube", "YouTube Music"),
        ];
        if op == "platform.list" {
            return data(Value::Array(
                names
                    .iter()
                    .enumerate()
                    .map(|(i, (id, name))| json!({"id":id,"name":name,"signedIn":signed[i]}))
                    .collect(),
            ));
        }
        let platform = field(v, "platform")?;
        let idx = names
            .iter()
            .position(|(id, _)| *id == platform)
            .ok_or("未知平台")?;
        if op == "platform.offers" {
            return data(match idx {
                0 => json!(["playlists", "albums", "recommended", "daily", "cloud"]),
                1 => json!(["playlists", "later"]),
                _ => json!(["recommended"]),
            });
        }
        if op == "platform.match" {
            let rows = v["songs"]
                .as_array()
                .filter(|a| !a.is_empty() && a.len() <= 200)
                .ok_or("曲目数量错误")?;
            use futures_util::{StreamExt, stream};
            let results = stream::iter(
                rows.iter()
                    .map(|t| self.match_one(platform, t, signed[idx]))
                    .collect::<Vec<_>>(),
            )
            .buffered(3)
            .collect::<Vec<_>>()
            .await;
            if results.iter().all(Result::is_err) {
                return Err("平台未登录或查询失败".into());
            }
            return data(Value::Array(
                results
                    .into_iter()
                    .map(|r| {
                        r.unwrap_or_else(
                            |_| json!({"song":null,"score":0,"sure":false,"error":"平台不可用"}),
                        )
                    })
                    .collect(),
            ));
        }
        if !signed[idx] {
            return Err("平台未登录".into());
        }
        if op == "platform.search" {
            return data(songs(self.search(platform, field(v, "query")?).await?));
        }
        let id = v["id"].as_str().unwrap_or("");
        let what = v["what"].as_str().unwrap_or("");
        let kind = if op == "platform.songs" {
            "playlist"
        } else {
            v["kind"].as_str().unwrap_or("")
        };
        if matches!(
            op,
            "platform.songs" | "platform.songsOf" | "platform.song" | "platform.lyrics"
        ) {
            if id.is_empty() || id.len() > 256 {
                return Err("无效编号".into());
            }
            if op == "platform.songsOf" && !matches!(kind, "playlist" | "album") {
                return Err("不支持此合集".into());
            }
        }
        let unavailable = "此平台在桌面版不支持该操作";
        if op == "library.save" {
            saved::key(v).map_err(|e| e.message)?;
            let tracks = match idx {
                0 => {
                    cloud::Cloud::mod_rows(
                        self.net.as_ref().ok_or("账号已断开")?,
                        self.uid.unwrap(),
                        if kind == "album" {
                            Section::Album(number(id)?)
                        } else {
                            Section::Playlist(number(id)?)
                        },
                        String::new(),
                    )
                    .await?
                }
                1 => {
                    let p = match self.season {
                        Some(p) => p,
                        None => {
                            number(id)?;
                            Provider::Folder
                        }
                    };
                    explore::mod_tracks(p, id, self.bili.clone()).await?
                }
                _ => explore::music::mod_snapshot(self.yt.clone().unwrap(), id).await?,
            };
            return Ok(Reply::Snapshot(tracks));
        }
        if idx == 1 {
            let p = match op {
                "platform.playlists" => return data(self.folders.clone()),
                "platform.collections" if what == "playlists" => return data(self.folders.clone()),
                "platform.tracks" if what == "later" => Provider::Later,
                "platform.song" => {
                    return data(share(&explore::mod_video(id, self.bili.clone()).await?));
                }
                "platform.songsOf" | "platform.songs" if kind == "playlist" => match self.season {
                    Some(p) => p,
                    None => {
                        number(id)?;
                        Provider::Folder
                    }
                },
                _ => return Err(unavailable.into()),
            };
            return data(songs(explore::mod_tracks(p, id, self.bili.clone()).await?));
        }
        if idx == 2 {
            let action = match op {
                "platform.playlists" => "playlists",
                "platform.collections" if what == "recommended" => "recommended",
                "platform.lyrics" => "lyrics",
                "platform.songs" | "platform.songsOf" => "songs",
                "platform.song" => {
                    return data(
                        self.search(platform, id)
                            .await?
                            .iter()
                            .find(|t| t.id == id)
                            .map(share)
                            .unwrap_or_default(),
                    );
                }
                _ => return Err(unavailable.into()),
            };
            return data(explore::music::mod_library(self.yt.clone().unwrap(), action, id).await?);
        }
        let api = self.net.as_ref().ok_or("账号已断开")?;
        let uid = self.uid.unwrap();
        let err = "网易云请求失败";
        let rows = |section| cloud::Cloud::mod_rows(api, uid, section, String::new());
        match op {
            "platform.song" => {
                let n = number(id)?;
                let body = api.get_song_detail(&[n]).await.map_err(|_| err)?;
                data(
                    cloud::Cloud::home_tracks(&body)
                        .iter()
                        .find(|t| t.id == id)
                        .map(share)
                        .unwrap_or_default(),
                )
            }
            "platform.lyrics" => {
                let l = api.get_lyrics(number(id)?).await.map_err(|_| err)?;
                data(l.lrc.filter(|s| !s.is_empty()).map_or(
                    Value::Null,
                    |lyric| json!({"lyric":lyric,"translated":l.tlyric,"romanized":l.romalrc}),
                ))
            }
            "platform.songs" | "platform.songsOf" => data(songs(
                rows(if kind == "album" {
                    Section::Album(number(id)?)
                } else {
                    Section::Playlist(number(id)?)
                })
                .await?,
            )),
            "platform.tracks" => data(songs(
                rows(match what {
                    "daily" => Section::Daily,
                    "cloud" => Section::Drive,
                    _ => return Err(unavailable.into()),
                })
                .await?,
            )),
            "platform.collections" if matches!(what, "albums" | "recommended") => {
                let mut items = vec![];
                let mut seen = HashSet::new();
                loop {
                    let (body, key) = if what == "albums" {
                        (
                            api.get_user_stared_albums(items.len() as u32, 50).await,
                            "data",
                        )
                    } else {
                        (api.get_recommended_playlists(50).await, "result")
                    };
                    let body = body.map_err(|_| err)?;
                    let before = items.len();
                    for a in body[key].as_array().ok_or(err)? {
                        let Some(n) = a["id"].as_u64().filter(|n| seen.insert(*n)) else {
                            continue;
                        };
                        items.push(json!({"platform":"netease","kind":if what=="albums"{"album"}else{"playlist"},"id":n.to_string(),"title":a["name"],"creator":a["artist"]["name"].as_str().unwrap_or(""),"songCount":a.get("size").unwrap_or(&a["trackCount"]),"coverUrl":a["picUrl"],"editable":false}))
                    }
                    if what != "albums" || body["hasMore"] != true {
                        break;
                    }
                    if items.len() == before || items.len() > 10000 {
                        return Err("收藏分页异常".into());
                    }
                }
                data(Value::Array(items))
            }
            "platform.playlists"
            | "platform.collections"
            | "platform.add"
            | "platform.remove"
            | "platform.setLiked" => {
                if op == "platform.collections" && what != "playlists" {
                    return Err(unavailable.into());
                }
                let lists = api.get_user_playlists(uid).await.map_err(|_| err)?;
                let lists = lists["playlist"].as_array().ok_or(err)?;
                let own = |a: &Value| a["userId"] == uid || a["creator"]["userId"] == uid;
                if matches!(op, "platform.playlists" | "platform.collections") {
                    let saved = op == "platform.collections";
                    return data(Value::Array(lists.iter().filter(|a|if saved{!own(a)&&a["subscribed"]==true}else{own(a)}).filter_map(|a|{
                        let id=a["id"].as_u64()?.to_string();
                        Some(if saved{json!({"platform":"netease","kind":"playlist","id":id,"title":a["name"],"creator":a["creator"]["nickname"],"songCount":a["trackCount"],"coverUrl":a["coverImgUrl"],"editable":false})}
                        else{json!({"id":id,"title":a["name"],"liked":a["specialType"]==5,"songCount":a["trackCount"],"coverUrl":a["coverImgUrl"]})})
                    }).collect()));
                }
                let single = op == "platform.setLiked";
                let liked = single && v["liked"].as_bool().ok_or("缺少喜欢状态")?;
                let tracks = if single {
                    std::slice::from_ref(&v["song"])
                } else {
                    v["songs"]
                        .as_array()
                        .filter(|a| !a.is_empty() && a.len() <= 1000)
                        .ok_or("曲目数量错误")?
                        .as_slice()
                };
                let mut ids = vec![];
                for t in tracks {
                    if t["source"] != "netease" {
                        return Err("需要网易云歌曲".into());
                    }
                    let n = number(field(t, "id")?)?;
                    if !ids.contains(&n) {
                        ids.push(n)
                    }
                }
                let account = api.comment_account().ok_or("账号已断开")?;
                if !liked {
                    let list = lists
                        .iter()
                        .find(|a| {
                            own(a)
                                && if single {
                                    a["specialType"] == 5
                                } else {
                                    a["id"].as_u64().is_some_and(|n| n.to_string() == id)
                                }
                        })
                        .ok_or("不是自建歌单")?;
                    let target = list["id"].as_u64().ok_or(err)?;
                    if op == "platform.add" {
                        let batch: Vec<_> = ids
                            .iter()
                            .map(|n| NeteaseSyncSong {
                                netease_id: Some(*n),
                                ..Default::default()
                            })
                            .collect();
                        let result = api
                            .sync_songs_to_playlist(Some(uid), Some(target), &batch, || async {
                                Err(neri_common::error::AppError::Api("需要验证".into()))
                            })
                            .await;
                        if result.added == 0
                            && (result.failed > 0
                                || matches!(
                                    result.message,
                                    Some(
                                        NeteaseSyncMessage::CompareFailed
                                            | NeteaseSyncMessage::LoginRequired
                                            | NeteaseSyncMessage::NoSupportedSongs
                                    )
                                ))
                        {
                            return Err(err.into());
                        }
                        return data(json!(result.added));
                    }
                    if list["specialType"] != 5 {
                        return Err(unavailable.into());
                    }
                    let tracks = rows(Section::Playlist(target)).await?;
                    let mut names = vec![];
                    for n in &ids {
                        let t = tracks
                            .iter()
                            .find(|t| t.id == n.to_string())
                            .ok_or("歌曲不在喜欢列表")?;
                        names.push(format!("{} · {}", t.title, t.artist))
                    }
                    if let Some(b) = confirmed {
                        if b.epoch != self.epoch || b.ids != ids {
                            return Err("账号或歌曲已更新".into());
                        }
                    } else {
                        return Ok(Reply::Confirm(Unlike {
                            prompt: names.join("\n"),
                            epoch: self.epoch,
                            ids,
                        }));
                    }
                }
                let mut done = vec![];
                for n in ids {
                    if !api
                        .set_like_as(&account, n, liked)
                        .await
                        .is_ok_and(|v| v["code"] == 200)
                    {
                        break;
                    }
                    done.push(n)
                }
                if done.is_empty() {
                    return Err(err.into());
                }
                let value = if single {
                    Value::Null
                } else {
                    json!(done.len())
                };
                Ok(Reply::Likes(done, liked, value))
            }
            _ => Err(unavailable.into()),
        }
    }
}
pub(super) fn handle(p: &mut Player, req: Request, cx: &mut Context<Player>) {
    start(p, req, None, cx)
}
pub(super) fn unlike(p: &mut Player, req: Request, b: Unlike, cx: &mut Context<Player>) {
    start(p, req, Some(b), cx)
}
fn start(
    p: &mut Player,
    (r, mut reply): Request,
    confirmed: Option<Unlike>,
    cx: &mut Context<Player>,
) {
    let s = p.shell.as_ref().unwrap();
    let saving = r.operation == "library.save";
    if saving && !s.mods.allowed(&r, Permission::LibraryWrite) {
        let _ = reply.send(Err(CallError::denied(Permission::LibraryWrite)));
        return;
    }
    let write = matches!(
        r.operation.as_str(),
        "platform.create" | "platform.add" | "platform.remove" | "platform.setLiked"
    );
    let permission = if write {
        Permission::PlatformWrite
    } else {
        Permission::PlatformRead
    };
    if !s.mods.allowed(&r, permission) {
        let _ = reply.send(Err(CallError::denied(permission)));
        return;
    }
    let input: Value = serde_json::from_str(r.input.get()).unwrap_or_default();
    let epoch = (s.cloud.epoch, s.music.serial, s.explore.cookies());
    let account = Account {
        net: s.cloud.session.clone(),
        uid: s.cloud.uid(),
        bili: epoch.2.clone(),
        yt: s.music.auth.clone(),
        season: s.explore.mod_season(input["id"].as_str().unwrap_or("")),
        folders: s.explore.mod_folders(r.operation == "platform.playlists"),
        epoch: epoch.0,
    };
    let service = s.mods.service.clone().unwrap();
    let owner = r.mod_id.clone();
    let op = r.operation.clone();
    let task = runtime().spawn(async move {
        static WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let work = async {
            let _guard = if write {
                Some(WRITES.lock().await)
            } else {
                None
            };
            account.run(&op, &input, confirmed).await
        };
        tokio::pin!(work);
        let result = loop {
            if !service.find(&owner).is_some_and(|m| {
                m.running()
                    && m.is_granted(permission)
                    && (!saving || m.is_granted(Permission::LibraryWrite))
            }) {
                break Err("授权已撤销".into());
            }
            tokio::select! {
                biased;
                _=reply.closed()=>return None,
                value=&mut work=>break value,
                _=tokio::time::sleep(Duration::from_millis(100))=>{}
            }
        };
        Some((reply, result))
    });
    cx.spawn(async move |this, cx| {
        let Ok(Some((reply, result))) = task.await else {
            return;
        };
        let _ = this.update(cx, |p, cx| {
            let s = p.shell.as_mut().unwrap();
            let same = match (epoch.2, s.explore.cookies()) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(&a, &b),
                _ => false,
            };
            if reply.is_closed()
                || !s.mods.allowed(&r, permission)
                || s.cloud.epoch != epoch.0
                || s.music.serial != epoch.1
                || !same
            {
                let _ = reply.send(Err("授权或账号已变更".into()));
                return;
            }
            let value = match result {
                Ok(Reply::Snapshot(tracks)) => {
                    cx.notify();
                    saved::handle(s, &r, Some(tracks))
                }
                Ok(Reply::Data(v)) => Ok(v),
                Ok(Reply::Likes(ids, liked, v)) => {
                    s.cloud.mod_liked(&ids, liked);
                    cx.notify();
                    Ok(v)
                }
                Ok(Reply::Confirm(b)) if s.mods.question.is_none() => {
                    s.mods.question_id += 1;
                    s.mods.question = Some(Question {
                        sink: Default::default(),
                        request: (r, reply),
                        decision: Decision::Unlike(b),
                        permission,
                    });
                    cx.notify();
                    return;
                }
                Ok(Reply::Confirm(_)) => Err("正在等待其他答复".into()),
                Err(e) => Err(CallError::new(e)),
            };
            let _ = reply.send(value.map(|v| neri_mod::json::json(&v)));
        });
    })
    .detach()
}
