use super::*;
use reqwest::cookie::Jar;
use serde_json::Value;
use std::sync::Arc;

pub(crate) type Cookies = Arc<Jar>;
include!("../accounts/bili.rs");
const ERROR: &str = "B 站登录未完成，请重新扫码";
const GENERATE: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/generate";
const POLL: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode/poll";

#[derive(Default)]
pub(super) struct Session {
    epoch: u64,
    busy: bool,
    jar: Option<Cookies>,
    image: Option<Arc<RenderImage>>,
    message: String,
    folders: Vec<Folder>,
}
struct Folder {
    created: bool,
    id: u64,
    name: String,
    collection_mid: Option<u64>,
    count: u64,
    owner: String,
    cover: String,
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|v| *v > 0)
}
pub(super) fn archives(body: &Value, mid: u64, page: u32) -> Result<Results, String> {
    let data = &body["data"];
    let list = data["archives"].as_array().ok_or("合集内容不可用")?;
    let info = &data["meta"];
    let total = number(&data["page"]["total"])
        .or_else(|| number(&info["total"]))
        .unwrap_or(0);
    let rows: Vec<_> = list
        .iter()
        .filter_map(|v| {
            let id = v["bvid"].as_str()?.trim();
            if id.is_empty() {
                return None;
            }
            let owner = v["owner"]["name"]
                .as_str()
                .or_else(|| info["upper"]["name"].as_str())
                .unwrap_or_default();
            Some((
                track(
                    TrackSource::Bilibili,
                    id.into(),
                    v["title"].as_str()?.into(),
                    owner.into(),
                    info["name"].as_str().unwrap_or_default().into(),
                    number(&v["duration"]).unwrap_or(0).saturating_mul(1000),
                    v["pic"].as_str().map(String::from),
                ),
                mid,
            ))
        })
        .collect();
    let more = !rows.is_empty() && u64::from(page) * 30 < total && page < 500;
    Ok((rows, more.then(|| Continuation::Bili(page + 1)), ""))
}
fn http(jar: Cookies) -> Result<reqwest::Client, String> {
    crate::shell::http()
        .cookie_provider(jar)
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Mozilla/5.0")
        .build()
        .map_err(|_| ERROR.into())
}
pub(super) fn api(jar: Option<Cookies>) -> Result<BiliClient, String> {
    let jar = jar.unwrap_or_default();
    let transport = routing::transport("bilibili", 15, |b| {
        b.cookie_provider(jar.clone())
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("Mozilla/5.0")
    })?;
    Ok(BiliClient::with_transport(transport).with_cookie_jar(jar))
}
fn challenge(v: &Value) -> Result<(String, String), String> {
    if v["code"] != 0 {
        return Err(ERROR.into());
    }
    let data = &v["data"];
    let url = reqwest::Url::parse(data["url"].as_str().ok_or(ERROR)?).map_err(|_| ERROR)?;
    if url.scheme() != "https"
        || url.host_str() != Some("passport.bilibili.com")
        || url.port().is_some()
    {
        return Err(ERROR.into());
    }
    Ok((
        url.to_string(),
        data["qrcode_key"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(ERROR)?
            .into(),
    ))
}
fn folders(v: &Value) -> Vec<Folder> {
    let mut seen = HashSet::new();
    v["data"]["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let id = number(&f["id"])?;
            let name = f["title"].as_str().or_else(|| f["name"].as_str())?.trim();
            let collection_mid = if number(&f["type"]) == Some(21) {
                Some(number(&f["mid"]).or_else(|| number(&f["upper"]["mid"]))?)
            } else {
                None
            };
            if name.is_empty()
                || f["state"].as_i64().unwrap_or(0) != 0
                || !seen.insert((id, collection_mid.is_some()))
            {
                return None;
            }
            Some(Folder {
                created: false,
                id,
                name: name.into(),
                collection_mid,
                count: number(&f["media_count"])
                    .or_else(|| number(&f["total"]))
                    .unwrap_or(0),
                owner: f["upper"]["name"].as_str().unwrap_or_default().into(),
                cover: f["cover"]
                    .as_str()
                    .or_else(|| f["pic"].as_str())
                    .unwrap_or_default()
                    .into(),
            })
        })
        .collect()
}
enum Step {
    Show(String, String),
    Wait(&'static str),
    Connected(String, Vec<Folder>),
}
async fn poll(jar: Cookies, key: Option<String>) -> Result<Step, String> {
    let http = http(jar.clone())?;
    let req = match &key {
        None => http.get(GENERATE),
        Some(k) => http.get(POLL).query(&[("qrcode_key", k)]),
    };
    let body = req
        .header("Referer", "https://www.bilibili.com/")
        .send()
        .await
        .map_err(|_| ERROR)?
        .json::<Value>()
        .await
        .map_err(|_| ERROR)?;
    if key.is_none() {
        let (url, k) = challenge(&body)?;
        return Ok(Step::Show(url, k));
    }
    if body["code"] != 0 {
        return Err(ERROR.into());
    }
    match body["data"]["code"].as_i64() {
        Some(86101) => Ok(Step::Wait("请使用哔哩哔哩扫码")),
        Some(86090) => Ok(Step::Wait("请在手机上确认")),
        Some(0) => {
            let client = api(Some(jar))?;
            let nav = client.get_user_info().await.map_err(|_| ERROR)?;
            let uid = nav["data"]["mid"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or(ERROR)?;
            if nav["code"] != 0 || nav["data"]["isLogin"] != true {
                return Err(ERROR.into());
            }
            let name = nav["data"]["uname"].as_str().unwrap_or("已登录");
            let list = client.get_user_favorites(uid).await;
            let mut label = if list.is_ok() {
                name.to_owned()
            } else {
                format!("{name} · 收藏夹加载失败")
            };
            let mut entries = list.as_ref().map(folders).unwrap_or_default();
            for folder in &mut entries {
                folder.created = folder.collection_mid.is_none();
            }
            let mut seen: HashSet<_> = entries
                .iter()
                .map(|f| (f.id, f.collection_mid.is_some()))
                .collect();
            for page in 1..=50 {
                let Ok(body) = client.get_user_collected_favorites(uid, page, 20).await else {
                    label.push_str(" · 订阅加载不完整");
                    break;
                };
                if body["code"] != 0 {
                    label.push_str(" · 订阅加载不完整");
                    break;
                }
                let old = entries.len();
                entries.extend(
                    folders(&body)
                        .into_iter()
                        .filter(|f| seen.insert((f.id, f.collection_mid.is_some()))),
                );
                if entries.len() == old
                    || body["data"]["has_more"] == false
                    || number(&body["data"]["count"]).is_some_and(|n| n <= u64::from(page) * 20)
                    || body["data"]["list"].as_array().is_none_or(|v| v.len() < 20)
                {
                    break;
                }
                if page == 50 {
                    label.push_str(" · 仅显示前 50 页订阅");
                }
            }
            Ok(Step::Connected(label, entries))
        }
        _ => Err(ERROR.into()),
    }
}
impl Session {
    fn finish(&mut self, epoch: u64, jar: Cookies, name: String, list: Vec<Folder>) {
        if self.epoch != epoch || !self.busy {
            return;
        }
        self.busy = false;
        self.image = None;
        self.jar = Some(jar);
        self.message = name;
        self.folders = list;
    }
    pub(super) fn view(&self, cx: &mut Context<Player>) -> Div {
        let label = if self.busy {
            "取消扫码"
        } else if self.jar.is_some() {
            "退出 B 站"
        } else {
            "登录 B 站"
        };
        row()
            .child(button(label, false, Action::BiliLogin, cx))
            .when_some(self.image.clone(), |d, img_data| {
                d.child(img(img_data).size(px(180.)))
            })
            .child(self.message.clone())
            .when(self.jar.is_some(), |d| {
                d.child(button(
                    "稍后再看",
                    false,
                    Action::SearchVideo(Provider::Later, false),
                    cx,
                ))
                .child(
                    row()
                        .id("bili-folders")
                        .flex_1()
                        .min_w_0()
                        .overflow_x_scroll()
                        .children(
                            self.folders
                                .iter()
                                .filter(|f| f.collection_mid.is_none())
                                .map(|f| {
                                    button(f.name.clone(), false, Action::BiliFolder(f.id), cx)
                                }),
                        ),
                )
            })
    }
}
impl Explore {
    pub(in crate::shell) fn home_folders(&self) -> impl Iterator<Item = (u64, &str, &str)> {
        self.login
            .folders
            .iter()
            .filter(|f| f.created)
            .map(|f| (f.id, f.name.as_str(), f.cover.as_str()))
    }
    pub(in crate::shell) fn fetch_home_music(
        &self,
        kind: u32,
    ) -> impl std::future::Future<Output = Option<(u64, Vec<TrackInfo>)>> + Send + 'static + use<>
    {
        let jar = self.cookies();
        async move {
            let api = api(jar).ok()?;
            let (period, videos) = if kind == 0 {
                (0, api.get_music_hot_rank_videos().await.ok()?)
            } else {
                let rank = api.get_latest_music_rank(kind).await.ok()?;
                (rank.period.period_number, rank.videos)
            };
            let mut seen = HashSet::new();
            let tracks = videos
                .into_iter()
                .filter(|v| !v.bvid.is_empty() && seen.insert(v.bvid.clone()))
                .map(|v| {
                    video(
                        v,
                        if kind == 0 {
                            "Bilibili 音乐热门"
                        } else {
                            "Bilibili 音乐榜"
                        },
                    )
                    .0
                })
                .collect();
            Some((period, tracks))
        }
    }
    pub(in crate::shell) fn bili_library(
        &self,
        collections: bool,
        cx: &mut Context<Player>,
    ) -> Div {
        use Action::{BiliFolder, BiliLogin, Go, SearchVideo};
        let l = &self.login;
        let mut view = column().flex_1().min_h_0().gap_2().child(
            row()
                .child(button("收藏夹", !collections, Go(Page::BiliLibrary), cx))
                .child(button("合集", collections, Go(Page::Collections), cx))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(13.))
                        .opacity(0.75)
                        .child(l.message.clone()),
                )
                .when(l.jar.is_some() || l.busy, |d| {
                    d.child(button(
                        if l.busy {
                            "取消扫码"
                        } else {
                            "退出 B 站"
                        },
                        false,
                        BiliLogin,
                        cx,
                    ))
                }),
        );
        let entry = |name: String,
                     sub: String,
                     icon,
                     action,
                     cover: Option<Div>,
                     index: usize,
                     cx: &mut Context<Player>| {
            row()
                .id(("bili-folder", index))
                .w_full()
                .h(px(68.))
                .flex_none()
                .px_3()
                .gap(px(14.))
                .rounded_xl()
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0x99999920)))
                .child(cover.unwrap_or_else(|| {
                    div()
                        .size(px(48.))
                        .rounded_xl()
                        .bg(rgba(0x00a1d620))
                        .text_color(rgb(0x00a1d6))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(symbol(icon, 22.))
                }))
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
                                .child(name),
                        )
                        .child(div().truncate().text_size(px(12.)).opacity(0.68).child(sub)),
                )
                .child(symbol(41, 20.).opacity(0.6))
                .on_click(cx.listener(move |p, _, _, cx| p.act(action, cx)))
        };
        if l.jar.is_some() {
            let indices: Vec<_> = l
                .folders
                .iter()
                .enumerate()
                .filter_map(|(i, f)| (f.collection_mid.is_some() == collections).then_some(i))
                .collect();
            let count = indices.len() + usize::from(!collections);
            if count > 0 {
                return view.child(
                    uniform_list(
                        "bili-library",
                        count,
                        cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                            let s = p.shell.as_mut().unwrap();
                            range
                                .filter_map(|index| {
                                    if !collections && index == 0 {
                                        return Some(entry(
                                            "稍后再看".into(),
                                            "哔哩哔哩".into(),
                                            8,
                                            SearchVideo(Provider::Later, false),
                                            None,
                                            index,
                                            cx,
                                        ));
                                    }
                                    let f = s
                                        .explore
                                        .login
                                        .folders
                                        .get(indices[index - usize::from(!collections)])?;
                                    let action = f.collection_mid.map_or(BiliFolder(f.id), |mid| {
                                        SearchVideo(Provider::Collection(mid, f.id), false)
                                    });
                                    let sub = if f.owner.is_empty() {
                                        format!("{} 个视频", f.count)
                                    } else {
                                        format!("{} · {} 个视频", f.owner, f.count)
                                    };
                                    let cover = (!f.cover.is_empty())
                                        .then(|| s.cloud.library_cover(&f.cover, cx));
                                    Some(entry(
                                        f.name.clone(),
                                        sub,
                                        if collections { 5 } else { 6 },
                                        action,
                                        cover,
                                        index,
                                        cx,
                                    ))
                                })
                                .collect()
                        }),
                    )
                    .flex_1()
                    .min_h_0(),
                );
            }
        }
        view = view.child(
            column()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .when_some(l.image.clone(), |d, image| {
                    d.child(img(image).size(px(180.)))
                })
                .when(l.image.is_none(), |d| {
                    d.child(
                        div()
                            .size(px(84.))
                            .rounded_full()
                            .bg(rgba(0x00a1d61c))
                            .text_color(rgb(0x00a1d6))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(symbol(6, 40.)),
                    )
                })
                .child(if l.jar.is_some() {
                    "还没有收藏的合集"
                } else if l.busy {
                    "请使用哔哩哔哩扫码"
                } else {
                    "登录后查看收藏夹和合集"
                })
                .when(l.jar.is_none() && !l.busy, |d| {
                    d.child(button("登录哔哩哔哩", true, BiliLogin, cx))
                }),
        );
        view
    }
    pub(in crate::shell) fn library_fixture(&mut self) {
        self.login = Session {
            jar: Some(Default::default()),
            message: "离线测试".into(),
            folders: folders(&serde_json::json!({"data":{"list":[
                {"id":1,"title":"收藏夹"},
                {"type":21,"id":1,"title":"独立音乐现场","upper":{"mid":11,"name":"现场录音室"},"media_count":32},
                {"type":21,"id":2,"title":"旅途中的声音","mid":12,"total":8},
                {"type":21,"id":3,"title":"钢琴即兴演奏","mid":13,"total":16}
            ]}})),
            ..Default::default()
        };
        assert_eq!(self.login.folders.len(), 4);
        self.login.folders[0].created = true;
    }
    pub(in crate::shell) fn cookies(&self) -> Option<Cookies> {
        self.login.jar.clone()
    }
    pub(in crate::shell) fn mod_folders(&self, owned: bool) -> Value {
        Value::Array(self.login.folders.iter().filter(|v|v.created==owned).map(|f|{
            let id=if f.collection_mid.is_some(){format!("season:{}",f.id)}else{f.id.to_string()};
            if owned{serde_json::json!({"id":id,"title":f.name,"coverUrl":f.cover,"songCount":f.count,"liked":false})}
            else{serde_json::json!({"id":id,"title":f.name,"coverUrl":f.cover,"songCount":f.count,"creator":f.owner,"editable":false,"kind":"playlist","platform":"bilibili"})}
        }).collect())
    }
    pub(in crate::shell) fn mod_season(&self, id: &str) -> Option<Provider> {
        let n = id.strip_prefix("season:")?.parse::<u64>().ok()?;
        Some(Provider::Collection(
            self.login
                .folders
                .iter()
                .find(|f| f.id == n)?
                .collection_mid?,
            n,
        ))
    }
    pub(in crate::shell) fn reset_login(&mut self, cx: &mut Context<Player>) -> bool {
        let epoch = self.login.epoch + 1;
        if self.login.busy || self.login.jar.is_some() {
            *self = Self {
                serial: self.serial + 1,
                login: Session {
                    epoch,
                    ..Default::default()
                },
                ..Default::default()
            };
            return true;
        }
        self.login = Session {
            epoch,
            busy: true,
            message: "请求二维码…".into(),
            ..Default::default()
        };
        cx.spawn(async move |this, cx| {
            let jar = Cookies::default();
            let mut key = None;
            for i in 0..=90 {
                if !this
                    .update(cx, |p, _| {
                        p.shell.as_ref().unwrap().explore.login.epoch == epoch
                    })
                    .unwrap_or(false)
                {
                    return;
                }
                let j = jar.clone();
                let k = key.clone();
                let result = if i == 90 {
                    Err(ERROR.into())
                } else {
                    cx.background_executor()
                        .spawn(async move { cloud::runtime()?.block_on(poll(j, k)) })
                        .await
                };
                let result = result.and_then(|step| match step {
                    Step::Show(url, k) => {
                        key = Some(k);
                        Ok((
                            Step::Wait("请使用哔哩哔哩扫码"),
                            Some(cloud::qr_image(&url)?),
                        ))
                    }
                    s => Ok((s, None)),
                });
                if !this
                    .update(cx, |p, cx| {
                        let l = &mut p.shell.as_mut().unwrap().explore.login;
                        if l.epoch != epoch {
                            return false;
                        }
                        match result {
                            Ok((Step::Wait(text), image)) => {
                                l.message = text.into();
                                if image.is_some() {
                                    l.image = image
                                }
                            }
                            Ok((Step::Connected(name, list), _)) => {
                                l.finish(epoch, jar.clone(), name, list)
                            }
                            _ => {
                                l.message = ERROR.into();
                                l.image = None;
                                l.busy = false
                            }
                        }
                        cx.notify();
                        l.busy
                    })
                    .unwrap_or(false)
                {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
        false
    }
}
pub(super) fn verify() {
    use serde_json::json;
    let mut body = json!({"code":0,"data":{"url":"https://passport.bilibili.com/h5-app/passport/login/scan","qrcode_key":"offline","list":[{"id":12,"title":"A"},{"id":12,"title":"B"},{"id":0,"title":"C"}]}});
    assert!(challenge(&body).is_ok());
    body["data"]["url"] = json!("https://passport.bilibili.com.invalid/");
    assert!(challenge(&body).is_err());
    let mut login = Session {
        busy: true,
        epoch: 2,
        ..Default::default()
    };
    login.finish(1, Default::default(), "stale".into(), vec![]);
    assert!(login.jar.is_none());
    login.finish(2, Default::default(), "offline".into(), folders(&body));
    assert_eq!(login.folders.len(), 1);
    assert_eq!(
        (login.folders[0].id, login.folders[0].name.as_str()),
        (12, "A")
    );
    let entries = folders(
        &json!({"data":{"list":[{"id":"12","title":"收藏夹"},{"id":12,"title":"合集","type":21,"upper":{"mid":"99"}},{"id":18,"state":1,"title":"失效"},{"id":3,"type":21,"title":"缺少 mid"}]}}),
    );
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].collection_mid, Some(99));
    let (items,next,_)=archives(&json!({"data":{"page":{"total":31},"archives":[{"bvid":"BV1abcd","title":"测试","duration":42}]}}),99,1).unwrap();
    assert_eq!(items[0].0.duration_ms, 42000);
    assert!(matches!(next, Some(Continuation::Bili(2))));
    println!(
        "PASS Bili library folder/collection same ID, invalid entries, owner, duration and pagination"
    );
    println!(
        "PASS Bili QR origin, stale login isolation, folder identifiers and duplicate filtering"
    );
}
