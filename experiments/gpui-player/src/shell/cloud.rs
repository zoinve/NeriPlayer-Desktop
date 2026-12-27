use super::*;
use neri_platform::api::netease::client::NeteaseClient;
use serde_json::Value;
use std::sync::Arc;
mod browse;
mod detail;
mod manage;
mod saved;
mod search;
pub(super) use manage::Change;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Daily,
    Recent,
    Week,
    All,
    Drive,
    Playlist(u64),
    Search,
    Discover,
    Featured,
    Artist(u64),
    ArtistAlbums(u64),
    Album(u64),
    Following,
    Saved,
    FindArtists,
    FindAlbums,
    FindLists,
}
impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Daily => "每日推荐",
            Self::Recent => "云端最近播放",
            Self::Week => "最近一周",
            Self::All => "全部时间",
            Self::Drive => "云盘",
            Self::Playlist(_) => "歌单",
            Self::Search => "单曲",
            Self::Discover => "推荐歌单",
            Self::Featured => "精品",
            Self::Artist(_) => "歌手单曲",
            Self::ArtistAlbums(_) => "歌手专辑",
            Self::Album(_) => "专辑详情",
            Self::Following => "关注歌手",
            Self::Saved => "收藏专辑",
            Self::FindArtists => "歌手",
            Self::FindAlbums => "专辑",
            Self::FindLists => "歌单",
        }
    }
}
#[derive(Default)]
pub(super) struct Cloud {
    jar: Option<Arc<reqwest::cookie::Jar>>,
    pub(super) session: Option<Arc<NeteaseClient>>,
    account: Option<(u64, String)>,
    lists: Vec<manage::Playlist>,
    pending: Option<Change>,
    writing: bool,
    notice: String,
    liked: Option<HashSet<u64>>,
    changing: HashSet<u64>,
    qr: Option<Arc<RenderImage>>,
    pub(super) epoch: u64,
    request: u64,
    message: String,
    section: Option<Section>,
    rows: Vec<Entry>,
    detail: detail::Detail,
    pub(super) origin: Option<Page>,
    back: Vec<(Section, String, u32)>,
    offset: u32,
    searched: String,
    pub(super) query: String,
}
#[derive(Default)]
struct Entry {
    target: Option<Section>,
    artist_id: Option<u64>,
    album_id: Option<u64>,
    cover: Option<String>,
    id: u64,
    name: String,
    artist: String,
    album: String,
    ms: u64,
    count: Option<u64>,
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn entry(v: &Value) -> Option<Entry> {
    let song = v.get("song").or_else(|| v.get("data")).unwrap_or(v);
    let id = number(&song["id"]).filter(|id| *id > 0)?;
    let artists = song["ar"].as_array().or_else(|| song["artists"].as_array());
    Some(Entry {
        target: None,
        artist_id: artists
            .and_then(|a| a.first())
            .and_then(|a| number(&a["id"])),
        album_id: number(&song["al"]["id"]).or_else(|| number(&song["album"]["id"])),
        cover: song["al"]["picUrl"]
            .as_str()
            .or_else(|| song["album"]["picUrl"].as_str())
            .map(str::to_owned),
        id,
        name: song["name"].as_str()?.to_owned(),
        artist: artists
            .into_iter()
            .flatten()
            .filter_map(|a| a["name"].as_str())
            .collect::<Vec<_>>()
            .join(" / "),
        album: song["al"]["name"]
            .as_str()
            .or_else(|| song["album"]["name"].as_str())
            .unwrap_or_default()
            .into(),
        ms: number(&song["dt"])
            .or_else(|| number(&song["duration"]))
            .unwrap_or_default(),
        count: number(&v["playCount"]),
    })
}
fn parse(v: &Value, path: &str) -> Result<Vec<Entry>, String> {
    let rows = v
        .pointer(path)
        .and_then(Value::as_array)
        .ok_or("未能读取网易云数据，请检查登录状态")?;
    Ok(rows.iter().filter_map(entry).collect())
}
pub(super) fn session() -> Result<Arc<NeteaseClient>, String> {
    with_jar(Default::default())
}
fn with_jar(jar: Arc<reqwest::cookie::Jar>) -> Result<Arc<NeteaseClient>, String> {
    let http = routing::transport("netease", 18, |b| b.cookie_provider(jar.clone()))?;
    Ok(Arc::new(
        NeteaseClient::with_transport(http).with_cookie_jar(jar),
    ))
}
fn qr(key: &str) -> Result<Arc<RenderImage>, String> {
    let mut url = reqwest::Url::parse("https://music.163.com/login").unwrap();
    url.query_pairs_mut().append_pair("codekey", key);
    qr_image(url.as_str())
}
pub(super) fn qr_image(url: &str) -> Result<Arc<RenderImage>, String> {
    let code = qrcode::QrCode::new(url).map_err(|_| "无法生成二维码")?;
    let side = (code.width() + 8) as u32 * 8;
    Ok(crate::controls::texture(image::RgbaImage::from_fn(
        side,
        side,
        |x, y| {
            let (x, y) = ((x / 8) as usize, (y / 8) as usize);
            let black = x >= 4
                && y >= 4
                && x < code.width() + 4
                && y < code.width() + 4
                && code[(x - 4, y - 4)] == qrcode::Color::Dark;
            if black {
                image::Rgba([0, 0, 0, 255])
            } else {
                image::Rgba([255; 4])
            }
        },
    )))
}
pub(super) fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
}
const ERROR: &str = "网易云请求失败，请稍后重试";
async fn fetch(
    api: &NeteaseClient,
    uid: u64,
    section: Section,
    query: String,
    offset: u32,
    detail: &mut detail::Detail,
) -> Result<Vec<Entry>, String> {
    use Section::*;
    match section {
        Artist(id) | ArtistAlbums(id) => {
            let (header, rows) = tokio::join!(
                api.get_artist_detail(id),
                browse::fetch_page(api, section, "", offset)
            );
            let rows = rows?;
            detail.artist(header.as_ref().ok(), &rows);
            Ok(rows)
        }
        Album(id) => {
            let data = api.get_album_detail(id).await.map_err(|_| ERROR)?;
            detail.album(&data["album"]);
            parse(&data, "/songs")
        }
        Week | All => {
            let week = section == Week;
            let data = api
                .get_user_record(uid, u8::from(week))
                .await
                .map_err(|_| ERROR)?;
            parse(&data, if week { "/weekData" } else { "/allData" })
        }
        Daily => {
            let v = api.get_recommended_songs().await.map_err(|_| ERROR)?;
            parse(&v, "/data/dailySongs").or_else(|_| parse(&v, "/recommend"))
        }
        Recent => parse(
            &api.get_recent_play_songs(1000).await.map_err(|_| ERROR)?,
            "/data/list",
        ),
        Playlist(id) => {
            let data = api.get_playlist(id).await.map_err(|_| ERROR)?;
            detail.metadata(&data["playlist"]);
            let ids = data["playlist"]["trackIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| number(&v["id"]))
                .collect::<Vec<_>>();
            let mut songs = parse(&data, "/playlist/tracks")?;
            if ids.len() > songs.len() {
                songs.clear();
                for batch in ids.chunks(300) {
                    songs.extend(parse(
                        &api.get_song_detail(batch).await.map_err(|_| ERROR)?,
                        "/songs",
                    )?);
                }
            }
            Ok(songs)
        }
        Drive => {
            let mut songs = vec![];
            let mut pages = HashSet::new();
            let mut offset = 0;
            loop {
                let page = api.get_cloud_page(offset).await.map_err(|_| ERROR)?;
                if !pages.insert(page.fingerprint) {
                    break;
                }
                songs.extend(page.songs.into_iter().map(|v| Entry {
                    id: v.id,
                    name: v.name,
                    artist: v.artist,
                    album: v.album,
                    ms: v.duration_ms,
                    count: None,
                    album_id: Some(v.album_id).filter(|id| *id > 0),
                    cover: v.cover_url,
                    ..Default::default()
                }));
                if !page.has_more || page.consumed == 0 {
                    break;
                }
                offset = offset.checked_add(page.consumed).ok_or(ERROR)?;
            }
            Ok(songs)
        }
        _ => browse::fetch_page(api, section, query.trim(), offset).await,
    }
}
impl Cloud {
    pub(super) fn uid(&self) -> Option<u64> {
        self.account.as_ref().map(|a| a.0)
    }
    #[cfg(all(windows, debug_assertions))]
    pub(super) fn live_session(&mut self, api: Arc<NeteaseClient>, uid: u64) {
        self.session = Some(api);
        self.account = Some((uid, "测试账号".into()));
    }
    pub(super) fn mod_liked(&mut self, ids: &[u64], liked: bool) {
        if let Some(list) = &mut self.liked {
            for id in ids {
                if liked {
                    list.insert(*id);
                } else {
                    list.remove(id);
                }
            }
        }
    }
    pub(super) async fn mod_rows(
        api: &NeteaseClient,
        uid: u64,
        section: Section,
        q: String,
    ) -> Result<Vec<TrackInfo>, String> {
        let rows = fetch(api, uid, section, q, 0, &mut Default::default()).await?;
        Ok(Self {
            rows,
            ..Default::default()
        }
        .tracks())
    }
    pub(super) fn reroute(&mut self) -> Result<(), String> {
        if self.session.is_some()
            && let Some(jar) = self.jar.clone()
        {
            self.session = Some(with_jar(jar)?);
        }
        Ok(())
    }
    pub(super) fn home_tracks(data: &Value) -> Vec<TrackInfo> {
        Self::home_tracks_limit(data, 30)
    }
    pub(super) fn home_tracks_limit(data: &Value, limit: usize) -> Vec<TrackInfo> {
        let mut seen = HashSet::new();
        let rows = [
            "/data/dailySongs",
            "/data/songs",
            "/data",
            "/result",
            "/songs",
            "/playlist/tracks",
        ]
        .into_iter()
        .find_map(|path| parse(data, path).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !e.name.trim().is_empty() && seen.insert(e.id))
        .take(limit)
        .collect();
        Self {
            rows,
            ..Default::default()
        }
        .tracks()
    }
    pub(super) async fn home_batch(
        api: &NeteaseClient,
        station: Option<(&str, Option<&str>)>,
    ) -> Result<Vec<TrackInfo>, String> {
        let rows = if let Some((mode, sub)) = station {
            let data = api.get_roaming_songs(mode, sub).await.map_err(|_| ERROR)?;
            [
                "/data/dailySongs",
                "/data/songs",
                "/data",
                "/result",
                "/songs",
                "/playlist/tracks",
            ]
            .into_iter()
            .find_map(|path| parse(&data, path).ok())
            .ok_or(ERROR)?
        } else {
            fetch(
                api,
                0,
                Section::Daily,
                String::new(),
                0,
                &mut Default::default(),
            )
            .await?
        };
        Ok(Self {
            rows,
            ..Default::default()
        }
        .tracks())
    }
    pub(super) fn like(&mut self, id: u64, cx: &mut Context<Player>) {
        let (Some(api), Some(ids)) = (self.session.clone(), self.liked.as_ref()) else {
            return;
        };
        let Some(account) = api.comment_account() else {
            return;
        };
        if !self.changing.insert(id) {
            return;
        }
        let epoch = self.epoch;
        let target = !ids.contains(&id);
        cx.spawn(async move |this, cx| {
            let success = cx
                .background_executor()
                .spawn(async move {
                    let Ok(rt) = runtime() else { return false };
                    rt.block_on(api.set_like_as(&account, id, target))
                        .is_ok_and(|v| number(&v["code"]) == Some(200))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let c = &mut p.shell.as_mut().unwrap().cloud;
                if epoch != c.epoch {
                    return;
                }
                c.changing.remove(&id);
                if success {
                    if let Some(ids) = &mut c.liked {
                        if target {
                            ids.insert(id);
                        } else {
                            ids.remove(&id);
                        }
                    }
                } else {
                    c.message = "红心更新失败，请稍后重试".into()
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn song_count(&self) -> usize {
        self.rows.iter().filter(|r| r.target.is_none()).count()
    }
    pub(super) fn song_key(&self, i: usize) -> Option<String> {
        let item = self.rows.get(i)?;
        item.target
            .is_none()
            .then(|| format!("netease:{}", item.id))
    }
    pub(super) fn tracks(&self) -> Vec<TrackInfo> {
        self.rows
            .iter()
            .filter(|r| r.target.is_none())
            .map(|r| TrackInfo {
                id: r.id.to_string(),
                title: r.name.clone(),
                artist: r.artist.clone(),
                album: r.album.clone(),
                duration_ms: r.ms,
                source: neri_model::TrackSource::Netease,
                url: format!("netease:{}", r.id),
                cover_url: r.cover.clone(),
                added_at: 0,
                sync_payload: None,
                playlist_key: None,
            })
            .collect()
    }
    pub(super) fn logout(&mut self) {
        *self = Self {
            epoch: self.epoch + 1,
            ..Self::default()
        };
    }
    pub(super) fn signed_in(&self) -> bool {
        self.account.is_some()
    }
    pub(super) fn login(&mut self, cx: &mut Context<Player>) {
        self.logout();
        let epoch = self.epoch;
        self.message = "正在生成二维码…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let jar: Arc<reqwest::cookie::Jar> = Default::default();
                    let api = with_jar(jar.clone())?;
                    let data = runtime()?.block_on(api.qr_login_key()).map_err(|_| ERROR)?;
                    let key = data["unikey"].as_str().ok_or(ERROR)?.to_owned();
                    Ok::<_, String>((api, key, jar))
                })
                .await;
            let result = result.and_then(|(api, key, jar)| Ok((api, qr(&key)?, key, jar)));
            let mut login = None;
            let _ = this.update(cx, |p, cx| {
                let c = &mut p.shell.as_mut().unwrap().cloud;
                if c.epoch != epoch {
                    return;
                }
                match result {
                    Ok((api, image, key, jar)) => {
                        c.jar = Some(jar);
                        c.qr = Some(image);
                        c.message = "请使用网易云音乐扫码".into();
                        login = Some((api, key));
                    }
                    Err(err) => c.message = err,
                }
                cx.notify();
            });
            let Some((api, key)) = login else { return };
            for turn in 0..60 {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if !this
                    .update(cx, |p, _| p.shell.as_ref().unwrap().cloud.epoch == epoch)
                    .unwrap_or(false)
                {
                    return;
                }
                let (api, key) = (api.clone(), key.clone());
                let work = api.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        runtime()?.block_on(async {
                            let status = work.qr_login_status(&key).await.map_err(|_| ERROR)?;
                            match number(&status["code"]) {
                                Some(801 | 802) => Ok(None),
                                Some(803) => saved::profile(&work, None).await.map(Some),
                                _ => Err::<_, String>("二维码已过期，请重新扫码".into()),
                            }
                        })
                    })
                    .await;
                let again = this
                    .update(cx, |p, cx| {
                        let s = p.shell.as_mut().unwrap();
                        let c = &mut s.cloud;
                        if c.epoch != epoch {
                            return false;
                        }
                        match result {
                            Ok(None) if turn < 59 => return true,
                            Ok(None) => c.message = "二维码超时".into(),
                            Ok(Some((uid, name, lists, liked))) => {
                                c.request += 1;
                                c.session = Some(api);
                                c.account = Some((uid, name));
                                c.lists = lists;
                                c.liked = liked;
                                c.message.clear();
                                if s.state.remember && !s.smoke {
                                    c.persist();
                                }
                            }
                            Err(err) => c.message = err,
                        }
                        c.qr = None;
                        cx.notify();
                        false
                    })
                    .unwrap_or(false);
                if !again {
                    return;
                }
            }
        })
        .detach();
    }
    pub(super) fn load(&mut self, section: Section, cx: &mut Context<Player>) {
        if let Some(old) = self.section {
            if old != section
                && !matches!((old,section),(Section::Artist(a),Section::ArtistAlbums(b))|(Section::ArtistAlbums(a),Section::Artist(b)) if a==b)
                && !matches!(old, Section::Week | Section::All)
                && !matches!(section, Section::Week | Section::All)
            {
                if self.back.len() >= 32 {
                    self.back.remove(0);
                }
                self.back.push((old, self.searched.clone(), self.offset));
            }
        }
        self.searched = self.query.clone();
        self.page(section, 0, cx);
    }
    fn page(&mut self, section: Section, offset: u32, cx: &mut Context<Player>) {
        self.pending = None;
        self.notice.clear();
        self.offset = offset;
        self.request += 1;
        let (epoch, request) = (self.epoch, self.request);
        self.rows.clear();
        self.section = Some(section);
        self.detail = Default::default();
        if matches!(
            section,
            Section::Daily
                | Section::Recent
                | Section::Drive
                | Section::Week
                | Section::All
                | Section::Saved
                | Section::Following
        ) && self.account.is_none()
        {
            self.message = "请先登录网易云音乐".into();
            return;
        }
        let uid = self.account.as_ref().map_or(0, |a| a.0);
        let query = self.searched.clone();
        if section.is_search() && query.trim().is_empty() {
            self.message = "请输入搜索词".into();
            return;
        }
        self.message = "正在加载…".into();
        let api = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let client = match api {
                        Some(api) => api,
                        None => session()?,
                    };
                    let mut detail = detail::Detail::default();
                    runtime()?
                        .block_on(fetch(&client, uid, section, query, offset, &mut detail))
                        .map(|rows| (rows, detail))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let c = &mut p.shell.as_mut().unwrap().cloud;
                if (c.epoch, c.request) != (epoch, request) {
                    return;
                }
                match result {
                    Ok((rows, detail)) => {
                        c.detail = detail;
                        c.rows = rows;
                        c.message = format!("{} · {} 项", section.title(), c.rows.len());
                    }
                    Err(err) => c.message = err,
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn sidebar(&self, cx: &mut Context<Player>) -> impl IntoElement {
        column().flex_none().children(self.lists.iter().map(|list| {
            let section = Section::Playlist(list.id);
            button(
                list.name.clone(),
                self.section == Some(section),
                Action::Load(section),
                cx,
            )
            .truncate()
        }))
    }
    pub(super) fn view(&self, page: Page, cx: &mut Context<Player>) -> Div {
        let mut header = row().flex_wrap();
        let choices: &[Section] = if page == Page::Stats {
            &[Section::Week, Section::All]
        } else {
            &[
                Section::Discover,
                Section::Featured,
                Section::Daily,
                Section::Recent,
                Section::Drive,
                Section::Following,
                Section::Saved,
            ]
        };
        for &section in choices {
            header = header.child(button(
                section.title(),
                self.section == Some(section),
                Action::Load(section),
                cx,
            ));
        }
        header = header.child(div().flex_1());
        if let Some((_, name)) = &self.account {
            header =
                header
                    .child(name.clone())
                    .child(button("退出登录", false, Action::Logout, cx));
        } else {
            header = header.child(button("扫码登录", true, Action::Login, cx));
        }
        let mut view = column().flex_1().gap_3().child(header);
        if let Some(image) = &self.qr {
            return view
                .child(img(image.clone()).size(px(200.)))
                .child(self.message.clone())
                .child(button("取消", false, Action::Logout, cx));
        }
        if page != Page::Stats {
            view = view.child(
                row()
                    .child(button(
                        if self.query.is_empty() {
                            "输入关键词 · Ctrl F".into()
                        } else {
                            self.query.clone()
                        },
                        false,
                        Action::Edit(input::Kind::Cloud),
                        cx,
                    ))
                    .children(
                        [
                            Section::Search,
                            Section::FindArtists,
                            Section::FindAlbums,
                            Section::FindLists,
                        ]
                        .into_iter()
                        .map(|v| button(v.title(), self.section == Some(v), Action::Load(v), cx)),
                    ),
            );
        }
        if self.account.is_some() && page == Page::Netease {
            view = view.child(self.management(cx));
        } else if !self.notice.is_empty() {
            view = view.child(self.notice.clone());
        }
        self.results(view.child(self.nav(page, cx)), None, cx)
    }
    fn results(&self, view: Div, indices: Option<Vec<usize>>, cx: &mut Context<Player>) -> Div {
        view.child(
            uniform_list(
                ("cloud-tracks", self.request as usize),
                indices.as_ref().map_or(self.rows.len(), Vec::len),
                cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                    let width = f32::from(win.viewport_size().width);
                    let s = p.shell.as_mut().unwrap();
                    let cloud = &mut s.cloud;
                    let detail = indices.is_some();
                    let active = p
                        .audio
                        .as_ref()
                        .and_then(|a| a.queue.current())
                        .map(|t| t.url.as_str());
                    range
                        .filter_map(|n| {
                            let i = indices.as_ref().map_or(n, |v| v[n]);
                            let item = cloud.rows.get(i)?;
                            let cover = cloud.detail.art(item.cover.as_deref(), 44., cx);
                            if let Some(target) = item.target {
                                return Some(
                                    row()
                                        .map(|r| menu::netease(r, target, cx))
                                        .w_full()
                                        .h(px(56.))
                                        .px_2()
                                        .rounded_lg()
                                        .hover(|d| d.bg(rgba(0x9999aa20)))
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |p, _, _, cx| {
                                                p.act(Action::Load(target), cx)
                                            }),
                                        )
                                        .child(cover)
                                        .child(div().flex_1().truncate().child(item.name.clone()))
                                        .child(item.artist.clone())
                                        .child(target.title())
                                        .child(symbol(41, 18.)),
                                );
                            }
                            if let Some(b) = &s.batch {
                                let checked = b.urls.contains(&format!("netease:{}", item.id));
                                return Some(
                                    row()
                                        .w_full()
                                        .h(px(56.))
                                        .cursor_pointer()
                                        .when(checked, |r| r.bg(rgba(0x8670ec40)))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |p, _, _, cx| {
                                                p.act(Action::Batch(batch::Op::Toggle(i)), cx);
                                            }),
                                        )
                                        .child(if checked { "☑" } else { "☐" })
                                        .child(cover)
                                        .child(div().flex_1().truncate().child(item.name.clone()))
                                        .child(div().flex_1().truncate().child(item.artist.clone()))
                                        .child(time(item.ms)),
                                );
                            }
                            let playing =
                                active.is_some_and(|url| url == format!("netease:{}", item.id));
                            let index = if detail {
                                i
                            } else {
                                cloud.rows[..i]
                                    .iter()
                                    .filter(|r| r.target.is_none())
                                    .count()
                            };
                            Some(
                                row()
                                    .w_full()
                                    .h(px(56.))
                                    .rounded_lg()
                                    .px_2()
                                    .hover(|d| d.bg(rgba(0x9999aa20)))
                                    .when(playing, |d| d.bg(rgba(0x9677ff28)))
                                    .map(|r| menu::track(r, i, Some(index), cx))
                                    .child(div().w(px(28.)).text_center().opacity(0.65).child(
                                        format!(
                                            "{}",
                                            if s.page == Page::Stats { i + 1 } else { n + 1 }
                                        ),
                                    ))
                                    .child(cover)
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |p, _, _, cx| {
                                                    p.act(Action::PlayCloud(index), cx)
                                                }),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(item.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .opacity(0.65)
                                                    .truncate()
                                                    .child(item.artist.clone()),
                                            ),
                                    )
                                    .when(width > 980., |d| {
                                        d.child(
                                            div()
                                                .flex_1()
                                                .truncate()
                                                .opacity(0.7)
                                                .child(item.album.clone()),
                                        )
                                    })
                                    .when_some(
                                        item.artist_id.filter(|v| *v > 0 && width > 1080.),
                                        |d, id| {
                                            d.child(button(
                                                "歌手",
                                                false,
                                                Action::Load(Section::Artist(id)),
                                                cx,
                                            ))
                                        },
                                    )
                                    .when_some(
                                        item.album_id.filter(|v| *v > 0 && width > 1080.),
                                        |d, id| {
                                            d.child(button(
                                                "专辑",
                                                false,
                                                Action::Load(Section::Album(id)),
                                                cx,
                                            ))
                                        },
                                    )
                                    .child(
                                        item.count.map(|n| format!("{n} 次")).unwrap_or_default(),
                                    )
                                    .child(time(item.ms))
                                    .when_some(cloud.liked.as_ref(), |d, ids| {
                                        let liked = ids.contains(&item.id);
                                        d.child(button(
                                            if cloud.changing.contains(&item.id) {
                                                "…"
                                            } else if liked {
                                                "♥"
                                            } else {
                                                "♡"
                                            },
                                            liked,
                                            Action::CloudLike(item.id),
                                            cx,
                                        ))
                                    })
                                    .child(icon_button(14, playing, Action::PlayCloud(index), cx))
                                    .child(button(
                                        "评论",
                                        false,
                                        Action::Thread(comments::Op::Song(item.id)),
                                        cx,
                                    ))
                                    .child(
                                        if cloud.account.is_some()
                                            && !matches!(
                                                cloud.section,
                                                Some(Section::Week | Section::All)
                                            )
                                        {
                                            button(
                                                "•••",
                                                false,
                                                Action::Manage(Change::Pick(item.id)),
                                                cx,
                                            )
                                        } else {
                                            button("打开", false, Action::OpenSong(item.id), cx)
                                        },
                                    ),
                            )
                        })
                        .collect()
                }),
            )
            .w_full()
            .flex_1(),
        )
    }
    pub(super) fn fixture(&mut self) {
        self.rows=parse(&serde_json::json!({"songs":[{"id":42,"name":"One","dt":180000},{"id":43,"name":"Two","dt":180000}]}),"/songs").unwrap();
    }
    pub(super) fn verify(&mut self) {
        self.verify_browse();
        self.verify_management();
        let v = serde_json::json!({"weekData":[{"playCount":9,"song":{"id":42,"name":"Morning","ar":[{"name":"Native"}],"dt":15000}}],"allData":[{"playCount":23,"song":{"id":42,"name":"Morning"}}],"data":{"list":[{"data":{"id":42,"name":"Morning"}}]}});
        self.rows = parse(&v, "/weekData").unwrap();
        assert_eq!(self.rows[0].count, Some(9));
        assert_eq!(parse(&v, "/allData").unwrap()[0].count, Some(23));
        assert_eq!(parse(&v, "/data/list").unwrap()[0].id, 42);
        assert!(qr("offline-test").is_ok());
        self.logout();
        assert!(self.rows.is_empty());
        saved::check();
        println!("PASS offline NetEase week=9 all=23 recent=42 QR generation + session reset");
    }
}
