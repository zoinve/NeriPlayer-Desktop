use super::*;
use neri_platform::api::netease::client::NeteaseClient;
use serde_json::Value;
use std::sync::Arc;
mod browse;
include!("accounts/netease.rs");
mod detail;
pub(super) mod heartbeat;
mod hearts;
mod library_view;
mod manage;
mod picker;
pub(super) use picker::Picker;
mod saved;
mod search;
pub(super) use manage::Change;
pub(super) use search::SearchPreview;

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
    #[cfg(all(windows, debug_assertions))]
    library_preview: bool,
    jar: Option<Arc<reqwest::cookie::Jar>>,
    pub(super) session: Option<Arc<NeteaseClient>>,
    account: Option<(u64, String)>,
    lists: Vec<manage::Playlist>,
    library_art: detail::Detail,
    pending: Option<Change>,
    dialog: Option<library_view::Dialog>,
    pub(super) saved_filter: Option<input::Field>,
    writing: bool,
    pub(super) notice: String,
    liked: Option<HashSet<u64>>,
    hearts: hearts::Sync,
    qr: Option<Arc<RenderImage>>,
    pub(super) epoch: u64,
    request: u64,
    loading_since: Option<std::time::Instant>,
    load_failed: bool,
    message: String,
    section: Option<Section>,
    rows: Vec<Entry>,
    detail: detail::Detail,
    pub(super) origin: Option<Page>,
    back: Vec<(Section, String, u32)>,
    offset: u32,
    search_next: Option<u32>,
    search_scroll: UniformListScrollHandle,
    search_preview: Option<SearchPreview>,
    preview_appended_visible: bool,
    searched: String,
    tag: usize,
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
    #[cfg(all(windows, debug_assertions))]
    pub(super) fn preview_library(&mut self) {
        self.logout();
        self.library_preview = true;
        self.account = Some((7, "预览".into()));
        self.lists = manage::parse_lists(
            &serde_json::json!({"playlist":[
                {"id":1,"name":"我喜欢的音乐","userId":7,"specialType":5,"trackCount":36},
                {"id":2,"name":"午后咖啡","userId":7,"specialType":0,"trackCount":21},
                {"id":3,"name":"公路旅行","userId":8,"subscribed":true,"trackCount":58}
            ]}),
            7,
        )
        .unwrap();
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
                                c.set_playlists(lists, cx);
                                c.liked = liked;
                                c.request_hearts();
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
        if matches!(section, Section::Playlist(id) if self.is_heart_list(id)) {
            self.request_hearts();
        }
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
        self.search_preview = None;
        self.start_page(section, offset, cx);
    }
    fn start_page(&mut self, section: Section, offset: u32, cx: &mut Context<Player>) {
        self.pending = None;
        self.notice.clear();
        self.offset = offset;
        self.search_next = None;
        self.search_scroll = UniformListScrollHandle::new();
        self.preview_appended_visible = false;
        self.request += 1;
        self.rows.clear();
        self.section = Some(section);
        self.loading_since = None;
        self.load_failed = false;
        self.detail = Default::default();
        #[cfg(all(windows, debug_assertions))]
        if self.library_preview && self.search_preview.is_none() {
            let (target, name) = match section {
                Section::Following => (Section::Artist(4), "测试歌手"),
                Section::Saved => (Section::Album(5), "海边车站"),
                _ => return,
            };
            self.rows.push(Entry {
                id: 4,
                target: Some(target),
                name: name.into(),
                artist: "测试歌手".into(),
                count: Some(32),
                ..Default::default()
            });
            return;
        }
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
        self.fetch_page(section, offset, cx);
    }
    fn fetch_page(&mut self, section: Section, offset: u32, cx: &mut Context<Player>) {
        let (epoch, request) = (self.epoch, self.request);
        let uid = self.account.as_ref().map_or(0, |a| a.0);
        let discovery = section.is_search() && self.searched.trim().is_empty();
        let query = if discovery {
            search::TAGS[self.tag].to_owned()
        } else {
            self.searched.clone()
        };
        self.message = "正在加载…".into();
        self.load_failed = false;
        self.loading_since = Some(std::time::Instant::now());
        let api = self.session.clone();
        let preview = self.search_preview;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(preview) = preview {
                        return preview
                            .rows(offset)
                            .map(|rows| (rows, detail::Detail::default()));
                    }
                    let client = match api {
                        Some(api) => api,
                        None => session()?,
                    };
                    let mut detail = detail::Detail::default();
                    let rt = runtime()?;
                    if discovery {
                        rt.block_on(browse::fetch_page(&client, Section::Featured, &query, 0))
                    } else {
                        rt.block_on(fetch(&client, uid, section, query, offset, &mut detail))
                    }
                    .map(|rows| (rows, detail))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let c = &mut p.shell.as_mut().unwrap().cloud;
                if section.is_search() && !discovery {
                    if c.finish_search_page(epoch, request, section, offset, result.map(|v| v.0)) {
                        cx.notify();
                    }
                    return;
                }
                if (c.epoch, c.request) != (epoch, request) {
                    return;
                }
                c.loading_since = None;
                c.load_failed = result.is_err();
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
    pub(super) fn sidebar(&mut self, cx: &mut Context<Player>) -> Div {
        column()
            .flex_none()
            .when(self.signed_in(), |d| {
                d.child(
                    row()
                        .px_2()
                        .justify_between()
                        .child(div().text_size(px(12.)).opacity(0.7).child("网易云音乐"))
                        .child(menu::playlist(
                            vec![
                                (21, "新建歌单", Action::Edit(input::Kind::OnlineList(None))),
                                (38, "刷新歌单", Action::Manage(Change::Refresh)),
                            ],
                            cx,
                        )),
                )
            })
            .children(self.lists.iter().map(|list| {
                let section = Section::Playlist(list.id);
                row()
                    .h(px(42.))
                    .px_2()
                    .gap_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .when(self.section == Some(section), |d| d.bg(rgba(0x9988dd25)))
                    .hover(|d| d.bg(rgba(0x9999aa22)))
                    .child(self.library_art.playlist_art(&list.cover, 30., cx))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(13.))
                            .child(list.name.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Action::Load(section), cx)),
                    )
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
        if self.account.is_some()
            && page == Page::Netease
            && (self.pending.is_some() || self.writing)
        {
            view = view.child(self.management(cx));
        } else if !self.notice.is_empty() {
            view = view.child(self.notice.clone());
        }
        let view = view.when(!self.searching(), |d| d.child(self.nav(page, cx)));
        self.results(view, None, None, None, cx)
    }
    fn result_list(&self, locate: Option<(usize, u32)>, list: UniformList) -> AnyElement {
        if self.searching() {
            return column()
                .min_w_0()
                .min_h_0()
                .flex_1()
                .overflow_hidden()
                .child(list.track_scroll(&self.search_scroll))
                .into_any_element();
        }
        locate::Tracks::new(
            100 + self.request as usize,
            locate.map(|t| t.0),
            locate.map_or(0, |t| t.1),
            list,
        )
        .into_any_element()
    }
    fn results(
        &self,
        view: Div,
        indices: Option<Vec<usize>>,
        inner: Option<f32>,
        locate: Option<(usize, u32)>,
        cx: &mut Context<Player>,
    ) -> Div {
        let sentinel = indices.is_none() && self.searching() && self.search_next.is_some();
        let count = indices.as_ref().map_or(self.rows.len(), Vec::len);
        view.child(self.result_list(
            locate,
            uniform_list(
                ("cloud-tracks", self.request as usize),
                count + usize::from(sentinel),
                cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                    let viewport = f32::from(win.viewport_size().width);
                    let s = p.shell.as_mut().unwrap();
                    let width = viewport
                        - if s.state.collapsed || viewport < 900. {
                            68.
                        } else {
                            s.state.sidebar_width as f32
                        };
                    let width = inner.unwrap_or(width - 2. * (width * 0.026).clamp(18., 36.));
                    let accent = s.state.accent();
                    let cloud = &mut s.cloud;
                    let search = cloud.searching();
                    let detail = indices.is_some();
                    if cloud.search_preview == Some(SearchPreview::Scroll)
                        && count > browse::LIMIT as usize
                        && range.start > 0
                        && range.contains(&(browse::LIMIT as usize))
                    {
                        cloud.preview_appended_visible = true;
                    }
                    if sentinel && s.page == Page::Netease && cloud.near_search_end(range.end) {
                        cloud.continue_search(cx);
                        win.request_animation_frame();
                    }
                    let active = p
                        .audio
                        .as_ref()
                        .and_then(|a| a.queue.current())
                        .map(|t| t.url.as_str());
                    range
                        .filter_map(|n| {
                            if sentinel && n == count {
                                return Some(cloud.search_footer(accent, cx));
                            }
                            let i = indices.as_ref().map_or(n, |v| v[n]);
                            let item = cloud.rows.get(i)?;
                            let url = item
                                .cover
                                .as_deref()
                                .filter(|v| !v.is_empty())
                                .or_else(|| {
                                    matches!(cloud.section, Some(Section::Album(_)))
                                        .then_some(cloud.detail.cover.as_str())
                                })
                                .map(str::to_owned);
                            if let Some(target) = item.target {
                                let artist = matches!(target, Section::Artist(_));
                                let icon = match target {
                                    Section::Artist(_) => 86,
                                    Section::Album(_) => 85,
                                    _ => 6,
                                };
                                let cover = cloud.detail.shaped_art(
                                    url.as_deref(),
                                    44.,
                                    artist,
                                    false,
                                    icon,
                                    cx,
                                );
                                let mut meta = song_row::artist(&item.artist).to_owned();
                                if let Some(n) = item.count.filter(|n| *n > 0) {
                                    if !meta.is_empty() {
                                        meta.push_str(" · ");
                                    }
                                    meta.push_str(&format!("{n} 首歌曲"));
                                }
                                return Some(
                                    div().h(px(if search { search::ROW_STRIDE as f32 } else { 64. })).child(song_row::SongRow {
                                        key: i,
                                        active: false,
                                        accent,
                                        more: None,
                                        body: row()
                                            .map(|r| menu::netease(r, target, cx))
                                            .w_full()
                                            .h(px(64.))
                                            .gap(px(12.))
                                            .px(px(14.))
                                            .rounded(px(16.))
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |p, _, _, cx| {
                                                    p.act(Action::Load(target), cx)
                                                }),
                                            )
                                            .child(cover)
                                            .child(
                                                column()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .text_size(px(14.))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .truncate()
                                                            .child(item.name.clone()),
                                                    )
                                                    .when(!meta.is_empty(), |d| {
                                                        d.child(
                                                            div()
                                                                .text_size(px(12.))
                                                                .opacity(0.67)
                                                                .truncate()
                                                                .child(meta),
                                                        )
                                                    }),
                                            )
                                            .child(symbol(41, 20.).flex_none().opacity(0.35)),
                                    }),
                                );
                            }
                            let cover = cloud.detail.art(url.as_deref(), 44., cx);
                            let picking = s.batch.is_some();
                            let checked = s
                                .batch
                                .as_ref()
                                .is_some_and(|b| b.urls.contains(&format!("netease:{}", item.id)));
                            let playing =
                                active.is_some_and(|url| url == format!("netease:{}", item.id));
                            let index = if detail || search {
                                i
                            } else {
                                cloud.rows[..i]
                                    .iter()
                                    .filter(|r| r.target.is_none())
                                    .count()
                            };
                            let body = row().when(!picking, |r| menu::track(r, i, Some(index), cx));
                            let play = row();
                            #[cfg(all(windows, debug_assertions))]
                            let play = live::control(play, Action::PlayCloud(index));
                            let link = |d: Div, target: Option<Section>| {
                                d.when_some(target.filter(|_| !picking), |d, target| {
                                    d.cursor_pointer().hover(|d| d.underline()).on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| {
                                            cx.stop_propagation();
                                            p.act(Action::Load(target), cx)
                                        }),
                                    )
                                })
                            };
                            let artist_name = song_row::artist(&item.artist);
                            let album_name = song_row::album(&item.album);
                            let artist = link(
                                div().min_w_0().truncate().child(artist_name.to_owned()),
                                item.artist_id.filter(|id| *id > 0).map(Section::Artist),
                            );
                            let album = link(
                                div().truncate().child(album_name.to_owned()),
                                item.album_id
                                    .filter(|id| *id > 0 && !album_name.is_empty())
                                    .map(Section::Album),
                            );
                            let index_view = if search && !picking {
                                div()
                            } else if picking {
                                batch::indicator(checked, accent)
                            } else if let Some(a) =
                                p.audio.as_ref().filter(|a| playing && a.engine.is_playing)
                            {
                                win.request_animation_frame();
                                recent::equalizer(a.raw as f32, accent)
                            } else {
                                div()
                                    .w(px(28.))
                                    .flex_none()
                                    .text_center()
                                    .text_size(px(13.))
                                    .opacity(0.65)
                                    .child(
                                        (if s.page == Page::Stats { i + 1 } else { n + 1 })
                                            .to_string(),
                                    )
                            };
                            let height = if search { 64. } else { 56. };
                            let split_album = !search && width >= 760.;
                            let body = body
                                .gap(px(12.))
                                .text_size(px(14.))
                                .w_full()
                                .h(px(height))
                                .rounded_lg()
                                .px(px(10.))
                                .when(search, |d| d.px(px(14.)).rounded(px(16.)))
                                .child(
                                    play.flex_1()
                                        .gap(px(12.))
                                        .min_w_0()
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                                                if picking {
                                                    p.act(Action::Batch(batch::Op::Toggle(i)), cx);
                                                    return;
                                                }
                                                if !p
                                                    .shell
                                                    .as_ref()
                                                    .unwrap()
                                                    .state
                                                    .prefs
                                                    .play_click(e.click_count)
                                                {
                                                    return;
                                                }
                                                p.act(Action::PlayCloud(index), cx)
                                            }),
                                        )
                                        .when(!search || picking, |d| d.child(index_view))
                                        .child(cover)
                                        .child(
                                            column()
                                                .flex_1()
                                                .min_w_0()
                                                .gap(px(2.))
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .when(playing, |d| {
                                                            d.text_color(rgb(accent))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                        })
                                                        .child(item.name.clone()),
                                                )
                                                .when(
                                                    !artist_name.is_empty()
                                                        || (!split_album && !album_name.is_empty()),
                                                    |d| {
                                                        d.child(
                                                            row()
                                                                .gap_1()
                                                                .min_w_0()
                                                                .text_size(px(12.))
                                                                .opacity(0.65)
                                                                .when(
                                                                    !artist_name.is_empty(),
                                                                    |d| d.child(artist),
                                                                )
                                                                .when(
                                                                    !split_album
                                                                        && !album_name.is_empty(),
                                                                    |d| {
                                                                        d.when(
                                                                            !artist_name.is_empty(),
                                                                            |d| d.child("·"),
                                                                        )
                                                                        .child(link(
                                                                            div().min_w_0().truncate().child(
                                                                                album_name
                                                                                    .to_owned(),
                                                                            ),
                                                                            item.album_id
                                                                                .filter(|id| {
                                                                                    *id > 0
                                                                                })
                                                                                .map(
                                                                                    Section::Album,
                                                                                ),
                                                                        ))
                                                                    },
                                                                ),
                                                        )
                                                    },
                                                ),
                                        )
                                        .when(split_album, |d| {
                                            d.child(
                                                album
                                                    .w(px((width * 0.24).clamp(140., 320.)))
                                                    .flex_none()
                                                    .text_size(px(13.))
                                                    .opacity(0.67),
                                            )
                                        })
                                        .when(
                                            matches!(
                                                cloud.section,
                                                Some(Section::Week | Section::All)
                                            ),
                                            |d| {
                                                d.child(
                                                    div()
                                                        .w(px(60.))
                                                        .flex_none()
                                                        .text_right()
                                                        .text_size(px(12.))
                                                        .opacity(0.7)
                                                        .child(item.count.map_or_else(
                                                            || "—".into(),
                                                            |count| format!("{count} 次"),
                                                        )),
                                                )
                                            },
                                        )
                                        .when(!search || item.ms > 0, |d| d.child(
                                            div()
                                                .w(px(44.))
                                                .flex_none()
                                                .text_right()
                                                .text_size(px(13.))
                                                .opacity(0.7)
                                                .when(search, |d| {
                                                    d.text_size(px(12.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                })
                                                .child(time(item.ms)),
                                        )),
                                )
                                .when_some(
                                    cloud.liked.as_ref().filter(|_| !picking && !search),
                                    |d, ids| {
                                        let liked = ids.contains(&item.id);
                                        d.child(song_row::heart(
                                            i,
                                            liked,
                                            s.state.light,
                                            Action::CloudLike(item.id),
                                            cx,
                                        ))
                                    },
                                );
                            let stride = if search { search::ROW_STRIDE as f32 } else { height };
                            Some(div().h(px(stride)).child(song_row::SongRow {
                                key: i,
                                body,
                                more: (!picking && !search).then(|| menu::more(i, Some(index), cx)),
                                active: if picking { checked } else { playing && !search },
                                accent,
                            }))
                        })
                        .collect()
                }),
            )
            .w_full()
            .flex_1(),
        ))
    }
    pub(super) fn fixture(&mut self) {
        self.rows=parse(&serde_json::json!({"songs":[{"id":42,"name":"One","dt":180000},{"id":43,"name":"Two","dt":180000}]}),"/songs").unwrap();
    }
    pub(super) fn verify(&mut self) {
        Self::verify_search_paging();
        self.verify_browse();
        self.verify_management();
        hearts::verify();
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
