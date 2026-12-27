use super::*;
use neri_platform::api::youtube::{
    client::{RequestLocale, YouTubeClient},
    duration,
};
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Catalog {
    pub(super) started: bool,
    pub(super) busy: bool,
    failed: bool,
    pub(super) dirty: bool,
    locale: Option<RequestLocale>,
    pending: VecDeque<(Option<usize>, String)>,
    seen: HashSet<(Option<usize>, String)>,
    rows: Vec<Row>,
    targets: Vec<(String, String, String, bool)>,
    order: Vec<usize>,
}
struct Row {
    keyed: bool,
    title: String,
    items: Vec<Item>,
}
struct Item {
    kind: &'static str,
    browse: String,
    title: String,
    cover: String,
    track: Option<TrackInfo>,
}
fn text(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str() {
        return s.trim().into();
    }
    array(&v["runs"])
        .iter()
        .filter_map(|r| r["text"].as_str())
        .collect::<String>()
        .trim()
        .into()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}
fn route(v: &Value) -> (&str, &str) {
    let b = &v["navigationEndpoint"]["browseEndpoint"];
    (
        string(&b["browseId"]),
        string(
            &b["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"],
        ),
    )
}
fn item(v: &Value, section: &str) -> Option<Item> {
    let r = v
        .get("musicResponsiveListItemRenderer")
        .or_else(|| v.get("musicTwoRowItemRenderer"))?;
    let cols = array(&r["flexColumns"]);
    fn column(c: &Value) -> &Value {
        &c["musicResponsiveListItemFlexColumnRenderer"]["text"]
    }
    let heading = cols.first().map(column).unwrap_or(&r["title"]);
    let title = text(heading);
    if title.is_empty() {
        return None;
    }
    let (id, page) = if route(r).0.is_empty() {
        array(&heading["runs"])
            .iter()
            .map(route)
            .find(|t| !t.0.is_empty())
            .unwrap_or_default()
    } else {
        route(r)
    };
    let video=["/navigationEndpoint/watchEndpoint/videoId","/playlistItemData/videoId","/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/videoId","/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId","/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"]
        .iter().filter_map(|path|r.pointer(path)).map(string).find(|s|!s.is_empty()).unwrap_or_default();
    let kind = if !id.is_empty()
        && (page.ends_with("_ARTIST")
            || page.ends_with("_USER_CHANNEL")
            || page.is_empty() && id.starts_with("UC"))
    {
        "artist"
    } else if !id.is_empty()
        && (page.ends_with("_ALBUM") || page.is_empty() && id.starts_with("MPRE"))
    {
        "album"
    } else if !id.is_empty() && page.ends_with("_PLAYLIST") {
        "playlist"
    } else if !video.is_empty() {
        "track"
    } else if page.is_empty() && id.starts_with("VL") {
        "playlist"
    } else {
        return None;
    };
    let thumb = r.get("thumbnailRenderer").unwrap_or(&r["thumbnail"]);
    let cover = array(&thumb["musicThumbnailRenderer"]["thumbnail"]["thumbnails"])
        .iter()
        .rev()
        .map(|v| string(&v["url"]))
        .find(|s| s.starts_with("https://"))
        .unwrap_or_default()
        .to_owned();
    let track = (!video.is_empty()).then(|| {
        let mut artists = vec![];
        let mut album = String::new();
        let mut credits = vec![];
        let mut ms = duration::extract_track_duration_ms(r);
        for meta in cols.iter().skip(1).map(column).chain([&r["subtitle"]]) {
            for run in array(&meta["runs"]) {
                let (key, ty) = route(run);
                let name = string(&run["text"]);
                if key.starts_with("UC") || ty.ends_with("_ARTIST") {
                    if !name.is_empty() && !artists.contains(&name) {
                        artists.push(name)
                    }
                } else if key.starts_with("MPRE") || ty.ends_with("_ALBUM") {
                    album = name.into()
                }
            }
            for part in text(meta).split(['•', '·', '|']).map(str::trim) {
                let lower = part.to_lowercase();
                if part.is_empty()
                    || matches!(
                        lower.as_str(),
                        "song" | "songs" | "歌曲" | "曲" | "video" | "videos" | "视频" | "mv"
                    )
                {
                    continue;
                }
                let duration = duration::parse_duration_text_to_ms(part);
                if duration > 0 {
                    if ms == 0 {
                        ms = duration
                    }
                    continue;
                }
                if part.chars().any(char::is_numeric)
                    && [
                        "播放",
                        "观看",
                        "view",
                        "listener",
                        "monthly",
                        "观众",
                        "订阅者",
                        "subscriber",
                        "wiedergaben",
                        "aufrufe",
                        "reproducciones",
                        "visualizaciones",
                        "visualizações",
                        "vues",
                        "écoutes",
                        "視聴",
                        "再生",
                        "조회",
                        "회 재생",
                    ]
                    .iter()
                    .any(|s| lower.contains(s))
                {
                    continue;
                }
                credits.push(part.to_owned())
            }
        }
        if album.is_empty() {
            album = credits
                .get(1)
                .filter(|_| artists.is_empty())
                .cloned()
                .unwrap_or_else(|| section.into())
        }
        let artist = if artists.is_empty() {
            credits
                .first()
                .cloned()
                .unwrap_or_else(|| "YouTube Music".into())
        } else {
            artists.join(" / ")
        };
        explore::track(
            neri_model::TrackSource::Youtube,
            video.into(),
            title.clone(),
            artist,
            album,
            ms,
            (!cover.is_empty()).then(|| cover.clone()),
        )
    });
    Some(Item {
        kind,
        browse: id.into(),
        title,
        cover,
        track,
    })
}
fn contents(v: &Value) -> &[Value] {
    array(
        v.get("contents")
            .or_else(|| v.get("items"))
            .unwrap_or(&v["continuationItems"]),
    )
}
fn next(v: &Value) -> Option<String> {
    array(&v["continuations"])
        .iter()
        .flat_map(|c| {
            [
                &c["nextContinuationData"]["continuation"],
                &c["reloadContinuationData"]["continuation"],
            ]
        })
        .chain(contents(v).iter().map(|i| {
            &i["continuationItemRenderer"]["continuationEndpoint"]["continuationCommand"]["token"]
        }))
        .map(string)
        .find(|s| !s.is_empty())
        .map(str::to_owned)
}
impl Catalog {
    fn enqueue(&mut self, index: Option<usize>, v: &Value) {
        if let Some(token) = next(v)
            && self.seen.insert((index, token.clone()))
        {
            if index.is_none() {
                self.pending.push_front((index, token))
            } else {
                self.pending.push_back((index, token))
            }
        }
    }
    fn append(&mut self, data: &Value) {
        let index = self.pending.pop_front().and_then(|t| t.0);
        let more = &data["continuationContents"];
        let appended = array(&data["onResponseReceivedActions"])
            .iter()
            .find_map(|a| a.get("appendContinuationItemsAction"));
        let identity = |it: &Item| (it.browse.clone(), it.track.as_ref().map(|t| t.id.clone()));
        let shelf_keys = [
            "gridContinuation",
            "musicPlaylistShelfContinuation",
            "musicShelfContinuation",
            "musicCarouselShelfContinuation",
        ];
        let list_paths = [
            "/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer",
            "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer",
            "/contents/sectionListRenderer",
            "/continuationContents/sectionListContinuation",
        ];
        if let Some(i) = index {
            if let Some(v) = shelf_keys.iter().find_map(|k| more.get(*k)).or(appended) {
                let row = &mut self.rows[i];
                let mut seen: HashSet<_> = row.items.iter().map(identity).collect();
                row.items.extend(
                    contents(v)
                        .iter()
                        .filter_map(|v| item(v, &row.title))
                        .filter(|it| seen.insert(identity(it))),
                );
                self.enqueue(Some(i), v)
            }
        } else if let Some(list) = list_paths.iter().find_map(|p| data.pointer(p)).or(appended) {
            for v in contents(list) {
                let Some(r) = v
                    .get("musicCarouselShelfRenderer")
                    .filter(|c| c["header"]["musicCarouselShelfBasicHeaderRenderer"].is_object())
                    .or_else(|| v.get("gridRenderer"))
                    .or_else(|| v.get("musicShelfRenderer"))
                else {
                    continue;
                };
                let title = text(
                    r.pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                        .or_else(|| r.pointer("/header/gridHeaderRenderer/title"))
                        .unwrap_or(&r["title"]),
                );
                let keyed = next(r).is_some();
                let mut seen: HashSet<_> = self
                    .rows
                    .iter()
                    .filter(|row| !keyed && !row.keyed && row.title == title)
                    .flat_map(|row| row.items.iter().map(identity))
                    .collect();
                let items: Vec<_> = contents(r)
                    .iter()
                    .filter_map(|v| item(v, &title))
                    .filter(|it| seen.insert(identity(it)))
                    .collect();
                if items.is_empty() && !keyed {
                    continue;
                }
                self.enqueue(Some(self.rows.len()), r);
                self.rows.push(Row {
                    title,
                    items,
                    keyed,
                });
            }
            self.enqueue(None, list)
        }
        self.dirty = true;
    }
}
fn card(targets: &mut Vec<(String, String, String, bool)>, it: &Item) -> List {
    let index = targets.len();
    targets.push((
        it.browse.clone(),
        it.title.clone(),
        it.cover.clone(),
        it.kind == "artist",
    ));
    List {
        title: it.title.clone(),
        cover: it.cover.clone(),
        action: Action::Home(Op::Youtube(index)),
    }
}
impl Browse {
    pub(in crate::shell::home) fn youtube_target(
        &self,
        i: usize,
    ) -> Option<(String, String, String, bool)> {
        self.yt.targets.get(i).cloned()
    }
    pub(in crate::shell::home) fn refilter(&mut self) {
        self.yt.dirty = true
    }
    pub(super) fn rebuild(&mut self, state: &State) {
        let yt = &mut self.yt;
        if !std::mem::take(&mut yt.dirty) {
            return;
        }
        yt.targets.clear();
        yt.order.clear();
        let mut rows = vec![];
        let mut seen = HashSet::new();
        let mut picks = Shelf {
            title: "更多推荐".into(),
            loaded: true,
            ..Default::default()
        };
        if state.shown("playlist") {
            for it in yt
                .rows
                .iter()
                .flat_map(|r| &r.items)
                .filter(|it| it.kind == "playlist" && seen.insert(&it.browse))
                .take(24)
            {
                picks.lists.push(card(&mut yt.targets, it))
            }
        }
        if picks.len() > 0 {
            rows.push((FEED, picks))
        }
        let mut guess = false;
        let mut daily = false;
        for (n, row) in yt.rows.iter().enumerate() {
            let title: String = row
                .title
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect();
            let matches = |words: &[&str]| words.iter().any(|s| title.contains(s));
            let count = row.items.iter().filter(|it| it.track.is_some()).count();
            let song = count > 0
                && (count == row.items.len()
                    || matches(&[
                        "再听一遍",
                        "老歌重温",
                        "翻唱与混音",
                        "每日发现",
                        "猜你喜欢",
                        "listenagain",
                        "oldies",
                        "coversandremixes",
                        "dailydiscover",
                    ]));
            let id =
                if song && !guess && matches(&["猜你喜欢", "guessyoulike", "recommendedforyou"])
                {
                    guess = true;
                    GUESS
                } else if song && !daily && matches(&["每日发现", "dailydiscover", "discoverdaily"])
                {
                    daily = true;
                    DAILY
                } else {
                    FEED + 1 + n
                };
            let mut s = Shelf {
                title: row.title.clone(),
                loaded: true,
                ..Default::default()
            };
            if song {
                if id >= FEED && !state.shown("track") {
                    continue;
                }
                s.songs = row.items.iter().filter_map(|it| it.track.clone()).collect();
            } else {
                s.lists = row
                    .items
                    .iter()
                    .filter(|it| it.kind != "track" && state.shown(it.kind))
                    .map(|it| card(&mut yt.targets, it))
                    .collect();
            }
            if s.len() > 0 {
                rows.push((id, s))
            }
        }
        let mut keep = HashSet::new();
        for (id, s) in rows {
            if id >= FEED {
                self.yt.order.push(id)
            }
            keep.insert(id);
            self.replace_library(id, s)
        }
        self.sections
            .retain(|id, _| *id < GUESS || keep.contains(id));
    }
    pub(in crate::shell::home) fn youtube_footer(
        &self,
        feed: Stateful<Div>,
        cx: &mut Context<Player>,
    ) -> Stateful<Div> {
        let yt = &self.yt;
        if yt.busy {
            return feed.child(row().justify_center().child("正在加载 YouTube Music…"));
        }
        if !yt.failed && yt.pending.is_empty() {
            return feed;
        }
        feed.child(row().justify_center().child(button(
            if yt.failed {
                "YouTube Music 加载失败，点击重试"
            } else {
                "加载更多推荐"
            },
            false,
            Action::Home(Op::MoreYoutube),
            cx,
        )))
    }
}
impl Shell {
    pub(in crate::shell) fn check_international(&self) {
        let b = &self.home.browse;
        assert!(self.state.international && !b.yt.failed && !b.yt.busy);
        let ids = self.ordered_shelves();
        assert!(!ids.contains(&FOLDERS) && !ids.contains(&RANK));
        let total: usize = b
            .sections
            .iter()
            .filter(|(id, _)| **id >= GUESS)
            .map(|(_, s)| s.len())
            .sum();
        assert!(
            total > 0,
            "rows={} pending={} dirty={}",
            b.yt.rows.len(),
            b.yt.pending.len(),
            b.yt.dirty
        );
        if std::env::var_os("NERI_HOME_ONLINE").is_none() {
            assert_eq!(b.sections[&GUESS].songs[0].artist, "Preview");
            assert_eq!(b.sections[&DAILY].songs[0].duration_ms, 183000);
            assert_eq!(b.sections[&FEED].len(), 1);
            assert_eq!(b.sections[&(FEED + 3)].len(), 2);
            assert!(b.yt.targets.iter().any(|t| t.3));
            assert!(!b.yt.targets.iter().any(|t| t.0.starts_with("MPRE")));
            assert_eq!(b.sections[&(FEED + 4)].len(), 2);
            assert!(b.yt.pending.is_empty());
            println!(
                "PASS spotlight, playlist dedup, album hidden, artist routing, shelf continuation dedup and cycle guard"
            )
        }
        println!(
            "PASS YouTube home shelves={} items={} continuations={} online={}",
            b.yt.rows.len(),
            total,
            b.yt.pending.len(),
            b.yt.locale.is_some()
        );
    }
    pub(in crate::shell::home) fn ordered_shelves(&self) -> Vec<usize> {
        let mut ids = self.state.feed_order(self.cloud.session.is_some());
        if let Some(i) = ids.iter().position(|&id| id == FEED) {
            ids.splice(i..=i, self.home.browse.yt.order.iter().copied());
        }
        ids
    }
    pub(in crate::shell::home) fn load_youtube_home(&mut self, cx: &mut Context<Player>) {
        let b = &mut self.home.browse;
        let yt = &mut b.yt;
        if !self.state.international || yt.busy || yt.started && !yt.failed && yt.pending.is_empty()
        {
            return;
        }
        yt.started = true;
        if self.smoke && std::env::var_os("NERI_HOME_ONLINE").is_none() {
            fixture(yt);
            return;
        }
        yt.busy = true;
        let generation = b.generation.clone();
        let auth = self.music.auth.clone();
        let locale = yt.locale.clone();
        let token = yt.pending.front().map(|p| p.1.clone());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let api = YouTubeClient::with_transport(explore::client().ok()?);
                    cloud::runtime()
                        .ok()?
                        .block_on(api.get_home_feed_page(
                            auth.as_ref(),
                            token.as_deref(),
                            locale.as_ref(),
                        ))
                        .ok()
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                let b = &mut s.home.browse;
                if !Arc::ptr_eq(&generation, &b.generation) {
                    return;
                }
                let yt = &mut b.yt;
                yt.busy = false;
                yt.failed = result.is_none();
                if let Some((data, locale, update)) = result {
                    if let Some(update) = update {
                        s.music.auth = Some(update.updated)
                    }
                    yt.locale = Some(locale);
                    yt.append(&data);
                    if s.smoke {
                        println!(
                            "YouTube response: shelves={} entries={} pending={}",
                            yt.rows.len(),
                            yt.rows.iter().map(|r| r.items.len()).sum::<usize>(),
                            yt.pending.len()
                        );
                    }
                    yt.failed = yt.rows.is_empty() && yt.pending.is_empty();
                }
                if yt.failed {
                    s.status = "无法加载 YouTube Music，请检查网络连接".into()
                }
                cx.notify()
            });
        })
        .detach();
    }
}
fn fixture(yt: &mut Catalog) {
    use serde_json::json;
    let song = |id: &str| json!({"musicTwoRowItemRenderer":{"title":{"simpleText":id},"subtitle":{"simpleText":"歌曲 • Preview • 123 views • 3:03"},"navigationEndpoint":{"watchEndpoint":{"videoId":id}}}});
    let card = |id: &str, title: &str| json!({"musicTwoRowItemRenderer":{"title":{"simpleText":title},"navigationEndpoint":{"browseEndpoint":{"browseId":id}}}});
    let row = |title: &str, items: Vec<Value>| json!({"musicShelfRenderer":{"title":{"simpleText":title},"contents":items}});
    let mut last = row("再听一遍", vec![song("Morning")]);
    last["musicShelfRenderer"]["continuations"] =
        json!([{"nextContinuationData":{"continuation":"more"}}]);
    yt.append(&json!({"contents":{"sectionListRenderer":{"contents":[
        row("Recommended for you",vec![song("Sunset"),song("Morning")]),
        row("每日发现",vec![song("Dawn"),song("Night")]),
        row("探索音乐",vec![card("VL1","精选歌单"),card("MPREb_2","专辑"),card("UC3","歌手")]),last
    ]}}}));
    yt.append(&json!({"continuationContents":{"musicShelfContinuation":{"contents":[song("Morning"),song("Evening")],"continuations":[{"nextContinuationData":{"continuation":"more"}}]}}}));
}
