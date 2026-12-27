use super::Action;
pub(super) mod creator;
mod login;
pub(super) mod music;
mod youtube;
use super::*;
use neri_model::TrackSource;
use neri_platform::api::{
    bilibili::client::{BiliClient, BiliFavoriteVideo},
    youtube::client::{SearchCursor, YouTubeClient, YtStreamType},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Provider {
    #[default]
    Music,
    Video,
    Youtube,
    YoutubeVideo,
    Artist,
    Album,
    Featured,
    Community,
    Detail(bool),
    Hot,
    Folder,
    Collection(u64, u64),
    Series(u64, u64),
    Later,
    Uploader(u64),
}
impl Provider {
    pub(super) fn youtube(self) -> bool {
        matches!(
            self,
            Self::Youtube
                | Self::YoutubeVideo
                | Self::Artist
                | Self::Album
                | Self::Featured
                | Self::Community
                | Self::Detail(_)
        )
    }
    pub(super) fn keyword(self) -> bool {
        !matches!(
            self,
            Self::Hot
                | Self::Folder
                | Self::Later
                | Self::Uploader(_)
                | Self::Detail(_)
                | Self::Collection(..)
                | Self::Series(..)
        )
    }
}
#[derive(Default)]
pub(super) struct Explore {
    library_detail: bool,
    login: login::Session,
    pub(super) provider: Provider,
    pub(super) query: String,
    pub(super) rows: Vec<TrackInfo>,
    next: Option<Continuation>,
    serial: u64,
    message: String,
    mids: Vec<u64>,
    previous: Option<Box<Explore>>,
    links: Vec<youtube::Link>,
    heading: String,
    profile: creator::Profile,
    saved: Option<String>,
}
#[derive(Clone)]
enum Continuation {
    Bili(u32),
    Youtube(SearchCursor),
}
type Results = (Vec<(TrackInfo, u64)>, Option<Continuation>, &'static str);

async fn video_cid(t: &TrackInfo, api: &BiliClient) -> Option<u64> {
    if let Some(cid) = t
        .album
        .strip_prefix("Bilibili|")
        .and_then(|v| v.parse().ok())
        .filter(|cid| *cid > 0)
    {
        return Some(cid);
    }
    Some(api.get_video_info(&t.id).await.ok()?.cid)
}
pub(super) async fn sponsor_segments(
    t: &TrackInfo,
) -> Option<Vec<neri_platform::api::bilibili::sponsorblock::BiliSponsorBlockSegment>> {
    use neri_platform::api::bilibili::sponsorblock::{
        BiliSponsorBlockClient, BiliSponsorBlockTarget,
    };
    let cid = video_cid(t, &login::api(None).ok()?).await?;
    let http = routing::transport("sponsorblock", 3, |b| b).ok()?;
    Some(
        BiliSponsorBlockClient::new(http)
            .load_auto_skip_segments(&BiliSponsorBlockTarget {
                bvid: t.id.clone(),
                cid,
                duration_ms: t.duration_ms,
            })
            .await,
    )
}
fn video(v: BiliFavoriteVideo, album: &str) -> (TrackInfo, u64) {
    (
        track(
            TrackSource::Bilibili,
            v.bvid,
            v.title,
            v.uploader,
            album.into(),
            v.duration_sec.saturating_mul(1000),
            Some(v.cover),
        ),
        v.uploader_mid,
    )
}
fn uploads(body: &serde_json::Value, mid: u64, page: u32) -> Result<Results, String> {
    let items = body["data"]["list"]["vlist"]
        .as_array()
        .ok_or("无法读取 UP 主投稿")?;
    let total = body["data"]["page"]["count"].as_u64().unwrap_or_default();
    let more = !items.is_empty() && u64::from(page) * 30 < total;
    let rows = items
        .iter()
        .filter_map(|v| {
            let id = v["bvid"].as_str().filter(|id| !id.is_empty())?;
            let cover = v["pic"].as_str().map(|s| {
                if s.starts_with("//") {
                    format!("https:{s}")
                } else {
                    s.into()
                }
            });
            let ms = neri_platform::api::youtube::duration::parse_duration_text_to_ms(
                v["length"].as_str().unwrap_or_default(),
            );
            Some((
                track(
                    TrackSource::Bilibili,
                    id.into(),
                    v["title"].as_str()?.into(),
                    v["author"].as_str().unwrap_or_default().into(),
                    "UP 主投稿".into(),
                    ms,
                    cover,
                ),
                mid,
            ))
        })
        .collect();
    Ok((rows, more.then(|| Continuation::Bili(page + 1)), ""))
}
fn folder_id(q: &str) -> Option<u64> {
    let id = reqwest::Url::parse(q)
        .ok()
        .and_then(|url| {
            url.query_pairs()
                .find(|(key, _)| key == "fid")
                .map(|(_, id)| id.into_owned())
        })
        .unwrap_or_else(|| q.into());
    id.trim_start_matches("ml").parse().ok().filter(|n| *n > 0)
}

pub(super) fn track(
    source: TrackSource,
    id: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    cover_url: Option<String>,
) -> TrackInfo {
    let provider = if source == TrackSource::Bilibili {
        "bilibili"
    } else {
        "youtube"
    };
    TrackInfo {
        url: format!("{provider}:{id}"),
        source,
        id,
        title,
        artist,
        album,
        duration_ms,
        cover_url,
        added_at: 0,
        sync_payload: None,
        playlist_key: None,
    }
}
pub(super) fn client() -> Result<neri_platform::api::transport::FallbackHttp, String> {
    routing::transport("youtube", 22, |b| b)
}
async fn fetch(
    p: Provider,
    q: &str,
    cursor: Option<Continuation>,
    jar: Option<login::Cookies>,
) -> Result<Results, String> {
    let http = client()?;
    let bili = login::api(jar)?;
    match p {
        Provider::Later => {
            let list = bili
                .get_watch_later()
                .await
                .map_err(|_| "稍后再看加载失败")?;
            Ok((
                list.videos
                    .into_iter()
                    .map(|v| video(v, "稍后再看"))
                    .collect(),
                None,
                "",
            ))
        }
        Provider::Hot => {
            let list = bili
                .get_music_hot_rank_videos()
                .await
                .map_err(|_| "音乐热榜加载失败")?;
            Ok((
                list.into_iter().map(|v| video(v, "音乐热榜")).collect(),
                None,
                "",
            ))
        }
        Provider::Folder => {
            let id = folder_id(q).ok_or("请输入公开收藏夹 ID 或含 fid 的链接")?;
            let list = bili
                .get_favorite_folder_contents(id, None)
                .await
                .map_err(|_| "无法读取公开收藏夹")?;
            let title = list.info["title"].as_str().unwrap_or("公开收藏夹");
            let warning = if list.missing_pages > 0 || list.capped {
                "仅显示已加载的部分内容"
            } else {
                ""
            };
            Ok((
                list.videos.into_iter().map(|v| video(v, title)).collect(),
                None,
                warning,
            ))
        }
        Provider::Collection(mid, id) | Provider::Series(mid, id) => {
            let page = if let Some(Continuation::Bili(n)) = cursor {
                n
            } else {
                1
            };
            let data = bili
                .get_uploader_collection(
                    mid,
                    id,
                    if matches!(p, Provider::Series(..)) {
                        "series"
                    } else {
                        "collection"
                    },
                    page,
                )
                .await
                .map_err(|_| "合集加载失败")?;
            login::archives(&data, mid, page)
        }
        Provider::Uploader(mid) => {
            let n = if let Some(Continuation::Bili(n)) = cursor {
                n
            } else {
                1
            };
            let body = bili
                .get_uploader_videos(mid, n)
                .await
                .map_err(|_| "UP 主投稿请求失败")?;
            uploads(&body, mid, n)
        }
        Provider::Music | Provider::Video => {
            let n = if let Some(Continuation::Bili(n)) = cursor {
                n
            } else {
                1
            };
            let api = bili;
            let page = if p == Provider::Music {
                api.search_music_videos(q, n).await
            } else {
                api.search_videos(q, n).await
            }
            .map_err(|_| "哔哩哔哩搜索失败")?;
            let next = page.has_more().then(|| Continuation::Bili(page.page + 1));
            Ok((
                page.items
                    .into_iter()
                    .map(|r| {
                        (
                            track(
                                TrackSource::Bilibili,
                                r.bvid,
                                r.title,
                                r.author,
                                "哔哩哔哩".into(),
                                r.duration_sec.saturating_mul(1000),
                                r.cover_url,
                            ),
                            r.mid,
                        )
                    })
                    .collect(),
                next,
                "",
            ))
        }
        Provider::Detail(artist) => {
            youtube::detail(YouTubeClient::with_transport(http), q, artist).await
        }
        Provider::Artist | Provider::Album | Provider::Featured | Provider::Community => {
            Err("请选择搜索结果".into())
        }
        Provider::Youtube | Provider::YoutubeVideo => {
            let token = if let Some(Continuation::Youtube(ref c)) = cursor {
                Some(c)
            } else {
                None
            };
            let page = YouTubeClient::with_transport(http)
                .search_tracks_page(q, p == Provider::YoutubeVideo, token)
                .await
                .map_err(|_| "YouTube Music 搜索失败")?;
            Ok((
                page.items
                    .into_iter()
                    .map(|r| {
                        (
                            track(
                                TrackSource::Youtube,
                                r.video_id,
                                r.title,
                                r.artist,
                                r.album,
                                r.duration_ms,
                                r.thumbnail_url,
                            ),
                            0,
                        )
                    })
                    .collect(),
                page.next.map(Continuation::Youtube),
                "",
            ))
        }
    }
}
pub(super) async fn mod_tracks(
    p: Provider,
    q: &str,
    jar: Option<login::Cookies>,
) -> Result<Vec<TrackInfo>, String> {
    let mut items = vec![];
    let mut token = None;
    for _ in 0..100 {
        let (page, next, warning) = fetch(p, q, token, jar.clone()).await?;
        if !warning.is_empty() {
            return Err("平台未返回完整列表".into());
        }
        items.extend(page.into_iter().map(|v| v.0));
        if next.is_none() || matches!(p, Provider::Youtube | Provider::Music) {
            return Ok(items);
        }
        token = next;
    }
    Err("合集分页过多".into())
}
pub(super) async fn mod_video(id: &str, jar: Option<login::Cookies>) -> Result<TrackInfo, String> {
    let api = login::api(jar)?;
    let v = if let Ok(aid) = id.parse() {
        api.get_video_info_by_avid(aid).await
    } else {
        api.get_video_info(id).await
    }
    .map_err(|_| "视频不可用")?;
    Ok(track(
        TrackSource::Bilibili,
        v.bvid,
        v.title,
        v.owner,
        String::new(),
        v.duration * 1000,
        Some(v.cover),
    ))
}
pub(super) async fn resolve(
    t: &TrackInfo,
    jar: Option<login::Cookies>,
    youtube: Option<neri_platform::auth::state::YouTubeAuth>,
    level: usize,
    yt_source: &str,
) -> Result<(String, String), String> {
    let score = |aac: bool, rate: u64| match level {
        1 => (u64::MAX - rate.abs_diff(128000), aac as u64),
        2 => (u64::MAX - rate, aac as u64),
        _ => (aac as u64, rate),
    };
    match t.source {
        TrackSource::Bilibili => {
            let api = login::api(jar)?;
            let cid = video_cid(t, &api).await.ok_or("无法读取视频信息")?;
            let audio = api
                .get_audio_url(&t.id, cid)
                .await
                .map_err(|_| "无法读取视频音轨")?
                .into_iter()
                .filter(|a| !a.url.is_empty())
                .max_by_key(|a| score(a.codecs.starts_with("mp4a"), a.bandwidth as u64))
                .ok_or("没有可播放的音轨")?;
            Ok((audio.url, "https://www.bilibili.com/".into()))
        }
        TrackSource::Youtube => {
            let audio = neri_platform::api::youtube::playback::resolve_audio_streams_with_source(
                &t.id,
                youtube.as_ref(),
                None,
                false,
                false,
                yt_source,
                None,
            )
            .await
            .map_err(|_| "YouTube Music 请求失败")?
            .into_iter()
            .filter(|a| a.stream_type == YtStreamType::Direct && !a.url.is_empty())
            .max_by_key(|a| score(a.mime_type.contains("mp4"), a.bitrate as u64))
            .ok_or("没有可播放的直连音轨")?;
            Ok((audio.url, "https://music.youtube.com/".into()))
        }
        _ => Err("暂不支持此来源".into()),
    }
}
impl Explore {
    pub(super) fn has_links(&self) -> bool {
        !self.links.is_empty()
    }
    pub(super) fn uploader(&self, i: usize) -> Option<u64> {
        self.mids
            .get(i)
            .copied()
            .filter(|mid| *mid != 0 && self.provider != Provider::Uploader(*mid))
    }
    pub(super) fn back(&mut self) {
        if let Some(prev) = self.previous.take() {
            let serial = self.serial + 1;
            let login = std::mem::take(&mut self.login);
            *self = *prev;
            self.login = login;
            self.serial = serial;
        }
    }
    fn accept(&mut self, serial: u64, result: Result<Results, String>) {
        if serial != self.serial {
            return;
        }
        match result {
            Ok((tracks, next, warning)) => {
                let mut known = self
                    .rows
                    .iter()
                    .map(|t| t.url.clone())
                    .collect::<HashSet<_>>();
                for (t, mid) in tracks {
                    if !t.id.is_empty() && known.insert(t.url.clone()) {
                        self.rows.push(t);
                        self.mids.push(mid);
                    }
                }
                self.next = next;
                self.message = if self.rows.is_empty() {
                    "没有匹配的内容".into()
                } else {
                    warning.into()
                };
            }
            Err(e) => self.message = e,
        }
    }
    pub(super) fn search(&mut self, p: Provider, q: String, more: bool, cx: &mut Context<Player>) {
        if !more
            && (matches!(p, Provider::Uploader(_) | Provider::Detail(_))
                || matches!(self.provider, Provider::Uploader(_))
                    && matches!(p, Provider::Collection(..) | Provider::Series(..)))
        {
            let mut prev = std::mem::take(self);
            prev.profile.cancel_pending();
            self.login = std::mem::take(&mut prev.login);
            self.serial = prev.serial;
            self.previous = Some(Box::new(prev));
        } else if !more {
            self.previous = None;
            self.profile = Default::default();
            self.saved = None;
            self.library_detail = false;
        }
        if !more || q != self.query || p != self.provider {
            self.rows.clear();
            self.links.clear();
            self.heading.clear();
            self.mids.clear();
            self.next = None;
        }
        self.provider = p;
        self.query = q.clone();
        self.serial += 1;
        if q.is_empty()
            && !matches!(
                p,
                Provider::Hot
                    | Provider::Later
                    | Provider::Uploader(_)
                    | Provider::Collection(..)
                    | Provider::Series(..)
            )
        {
            self.message.clear();
            return;
        }
        let serial = self.serial;
        if let Provider::Uploader(mid) = p
            && !more
        {
            self.load_profile(mid, cx);
        }
        let cursor = self.next.clone();
        self.message = "搜索中…".into();
        if p == Provider::Detail(true) {
            return self.load_sections(None, cx);
        }
        if matches!(
            p,
            Provider::Artist | Provider::Album | Provider::Featured | Provider::Community
        ) {
            return self.find_links(cx);
        }
        let jar = self.cookies();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| "网络初始化失败")?;
                    rt.block_on(fetch(p, &q, cursor, jar))
                })
                .await;
            let _ = this.update(cx, |player, cx| {
                player
                    .shell
                    .as_mut()
                    .unwrap()
                    .explore
                    .accept(serial, result);
                player.refresh();
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn show_history(&self) -> bool {
        self.query.is_empty() && self.provider.keyword()
    }
    pub(super) fn toolbar(&self, cx: &mut Context<Player>) -> Div {
        use super::Action::*;
        if self.library_detail {
            return row()
                .child(button("返回音乐库", false, Go(Page::YoutubeLibrary), cx))
                .child(div().flex_1().truncate().child(self.heading.clone()))
                .child(self.message.clone())
                .when(!self.rows.is_empty(), |v| {
                    v.child(button("播放全部", true, Play(0), cx))
                });
        }
        let mut bar = row()
            .gap_2()
            .flex_wrap()
            .when(self.previous.is_some(), |r| {
                r.child(button("返回", false, ExploreBack, cx))
            });
        let choices: &[_] = if self.provider.youtube() {
            &[
                (Provider::Youtube, "歌曲"),
                (Provider::YoutubeVideo, "视频"),
                (Provider::Artist, "歌手"),
                (Provider::Album, "专辑"),
                (Provider::Featured, "精选歌单"),
                (Provider::Community, "社区歌单"),
            ]
        } else {
            &[
                (Provider::Music, "音乐"),
                (Provider::Video, "视频"),
                (Provider::Hot, "音乐热榜"),
                (Provider::Folder, "打开收藏夹 ID / 链接"),
            ]
        };
        for &(p, label) in choices {
            bar = bar.child(button(label, self.provider == p, SearchVideo(p, false), cx));
        }
        if self.next.is_some() {
            bar = bar.child(button(
                "加载更多",
                false,
                SearchVideo(self.provider, true),
                cx,
            ));
        }
        column()
            .gap_2()
            .flex_none()
            .child(bar)
            .when(!self.provider.youtube(), |d| d.child(self.login.view(cx)))
            .when(!self.message.is_empty() || !self.heading.is_empty(), |d| {
                d.child(
                    div()
                        .truncate()
                        .child(format!("{} {}", self.heading, self.message)),
                )
            })
    }
}
impl Shell {
    pub(super) fn remember(&mut self, t: TrackInfo) {
        if let Some(old) = self.tracks.iter_mut().find(|item| item.url == t.url) {
            *old = t.clone()
        } else {
            self.tracks.push(t.clone())
        }
        self.state.remote.retain(|item| item.url != t.url);
        self.state.remote.push(t);
    }
}
impl Player {
    pub(super) fn verify_explore(&mut self, cx: &mut Context<Self>) {
        youtube::verify();
        login::verify();
        let make = |s| {
            track(
                s,
                "42".into(),
                "test".into(),
                "artist".into(),
                String::new(),
                15000,
                None,
            )
        };
        let e = &mut self.shell.as_mut().unwrap().explore;
        e.serial = 2;
        assert_eq!(
            folder_id("https://space.bilibili.com/42/favlist?fid=ml99"),
            Some(99)
        );
        let page=uploads(&serde_json::json!({"data":{"page":{"count":31},"list":{"vlist":[{"bvid":"BV1demo","title":"Demo","length":"1:02:03","pic":"//cover/a"},{"bvid":""}]}}}),77,1).unwrap();
        assert_eq!(page.0.len(), 1);
        assert_eq!(page.0[0].0.duration_ms, 3723000);
        assert!(matches!(page.1, Some(Continuation::Bili(2))));
        e.accept(1, Ok((vec![(make(TrackSource::Youtube), 0)], None, "")));
        assert!(e.rows.is_empty());
        e.accept(
            2,
            Ok((
                vec![
                    (make(TrackSource::Bilibili), 77),
                    (make(TrackSource::Youtube), 0),
                    (make(TrackSource::Youtube), 0),
                ],
                None,
                "",
            )),
        );
        assert_eq!(e.uploader(0), Some(77));
        assert_eq!(e.mids.len(), 2);
        eprintln!(
            "PASS Bili public folder ID, uploader duration, pagination and deduped artist links"
        );
        self.act(Action::Go(Page::Explore), cx);
        assert_eq!(self.item(0).unwrap().url, "bilibili:42");
        assert_eq!(self.item(1).unwrap().url, "youtube:42");
        assert!(self.item(2).is_none());
        self.act(Action::Like(1), cx);
        self.act(Action::Go(Page::YoutubeLibrary), cx);
        self.act(Action::Music(music::Op::Local(true)), cx);
        assert_eq!(self.item(0).unwrap().url, "youtube:42");
        self.act(Action::Music(music::Op::Local(false)), cx);
        assert!(self.item(1).is_none());
        self.act(Action::Go(Page::BiliLibrary), cx);
        assert!(self.item(0).is_none());
        println!("PASS platform library isolates YouTube favorites from Bili folders");
        self.act(Action::Go(Page::Favorites), cx);
        assert_eq!(self.item(0).unwrap().url, "youtube:42");
        self.act(Action::Like(0), cx);
        self.act(Action::Go(Page::Library), cx);
        eprintln!(
            "PASS Bilibili / YouTube search stale responses, stable IDs, deduplication, favorites"
        );
    }
}
