mod accounts;
mod appearance;
mod batch;
mod chrome;
pub(crate) use chrome::ease;
mod cloud;
mod comments;
mod diagnostics;
pub(crate) mod routing;
pub(crate) use routing::http;
mod downloads;
mod editor;
mod explore;
mod history;
mod home;
mod hot;
pub(crate) mod import;
mod insights;
use import::replica;
#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(windows, path = "shell/win32.rs")]
#[cfg_attr(target_os = "linux", path = "shell/linux.rs")]
mod desktop;
mod dsp;
mod heartbeat;
mod input;
mod karaoke;
mod lan;
mod library;
mod locate;
mod matching;
mod media;
mod menu;
mod mods;
mod panels;
mod playback;
mod preferences;
mod queue;
mod recent;
mod resume;
mod select;
mod server;
mod settings;
mod sheet;
mod shortcuts;
pub(crate) mod song_row;
mod sound;
mod storage;
mod timing;
pub(crate) mod together;
use crate::{Player, audio::Audio};
use gpui::{prelude::*, *};
use neri_model::{RepeatMode, TrackInfo};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::PathBuf, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Netease,
    Explore,
    Server,
    Together,
    Downloads,
    Stats,
    Library,
    BiliLibrary,
    Collections,
    YoutubeLibrary,
    Lists,
    Favorites,
    Recent,
    Hot,
    WeekHot,
    MonthHot,
    Queue,
    Settings,
    Debug,
    ModPage,
    ModCollection,
}
impl Page {
    fn symbol(self) -> u8 {
        match self {
            Self::Home => 0,
            Self::Netease => 1,
            Self::Explore => 2,
            Self::Server => 3,
            Self::Together => 36,
            Self::Downloads => 4,
            Self::Library => 5,
            Self::BiliLibrary | Self::Collections => 6,
            Self::YoutubeLibrary => 14,
            Self::Lists => 6,
            Self::Favorites => 7,
            Self::Recent => 8,
            Self::Hot | Self::WeekHot | Self::MonthHot => 49,
            Self::Stats => 9,
            Self::Queue => 10,
            Self::Settings => 11,
            Self::Debug => 39,
            Self::ModPage | Self::ModCollection => 52,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Home => "首页",
            Self::Together => "一起听",
            Self::Netease => "网易云音乐",
            Self::Explore => "探索",
            Self::Server => "音乐服务器",
            Self::Downloads => "下载管理",
            Self::Stats => "播放统计",
            Self::Library => "音乐库",
            Self::BiliLibrary | Self::Collections => "哔哩哔哩",
            Self::YoutubeLibrary => "YouTube Music",
            Self::Lists => "本地歌单",
            Self::Favorites => "我喜欢的音乐",
            Self::Recent => "最近播放",
            Self::Hot => "热点",
            Self::WeekHot => "本周热点",
            Self::MonthHot => "本月热点",
            Self::Queue => "播放队列",
            Self::Settings => "设置",
            Self::Debug => "调试",
            Self::ModPage => "模组页面",
            Self::ModCollection => "集合详情",
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    sidebar_width: u16,
    local_sort: u8,
    local_descending: bool,
    collapsed: bool,
    folded: bool,
    pub(crate) prefs: preferences::Options,
    system: diagnostics::Options,
    edits: editor::Edits,
    roots: Vec<PathBuf>,
    download_dir: Option<PathBuf>,
    downloaded: Vec<PathBuf>,
    download_origins: std::collections::HashMap<PathBuf, downloads::Origin>,
    download_parallelism: usize,
    favorites: HashSet<String>,
    favorite_order: Vec<String>,
    shared_hearts: std::collections::HashMap<u64, HashSet<u64>>,
    recent: Vec<String>,
    listening: hot::Ledger,
    #[serde(default)]
    journal: mods::Journal,
    home_hidden: Vec<String>,
    international: bool,
    home_order: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    layout_open: HashSet<&'static str>,
    #[serde(skip)]
    layout_probe: bool,
    remember_search: bool,
    search_history: Vec<String>,
    saved_playlists: Vec<explore::creator::Snapshot>,
    followed_creators: Vec<explore::creator::Follow>,
    played_at: std::collections::BTreeMap<String, i64>,
    remote: Vec<TrackInfo>,
    sync_history: bool,
    replica: replica::Profile,
    remember: bool,
    shortcuts: bool,
    bindings: shortcuts::Bindings,
    volume: u8,
    light: bool,
    appearance: appearance::Preferences,
    pub blur: bool,
    pub translation: bool,
    pub roman: bool,
    pub words: bool,
    pub lyric_size: i16,
    pub lyric_center: bool,
    pub lyric_spacing: i16,
    desktop: panels::Style,
    pub offset: i32,
    timing: timing::Timing,
    lyric_files: std::collections::BTreeMap<String, PathBuf>,
    lists: Vec<(String, Vec<String>)>,
    speed: u16,
    bands: [i32; 5],
    sound: sound::Preferences,
    karaoke: karaoke::Options,
    pub dynamic: bool,
    pub player_ui: crate::controls::Visibility,
}
impl Default for State {
    fn default() -> Self {
        Self {
            sidebar_width: 228,
            local_sort: 0,
            local_descending: false,
            collapsed: false,
            folded: false,
            roots: vec![],
            edits: Default::default(),
            download_dir: None,
            downloaded: vec![],
            download_origins: Default::default(),
            download_parallelism: 2,
            favorites: HashSet::new(),
            favorite_order: Vec::new(),
            shared_hearts: Default::default(),
            recent: vec![],
            listening: Default::default(),
            journal: Default::default(),
            home_hidden: vec![],
            international: false,
            home_order: Default::default(),
            layout_open: Default::default(),
            layout_probe: false,
            remember_search: true,
            search_history: vec![],
            saved_playlists: vec![],
            followed_creators: vec![],
            played_at: Default::default(),
            remote: vec![],
            sync_history: false,
            replica: Default::default(),
            remember: false,
            shortcuts: true,
            bindings: Default::default(),
            volume: 15,
            light: false,
            appearance: Default::default(),
            blur: true,
            translation: true,
            roman: true,
            words: true,
            lyric_size: 40,
            prefs: Default::default(),
            lyric_center: false,
            lyric_spacing: 85,
            desktop: Default::default(),
            offset: 0,
            timing: Default::default(),
            lyric_files: Default::default(),
            lists: vec![],
            speed: 100,
            bands: [0; 5],
            sound: Default::default(),
            karaoke: Default::default(),
            dynamic: true,
            system: Default::default(),
            player_ui: Default::default(),
        }
    }
}
#[cfg(all(windows, debug_assertions))]
pub(crate) mod live;
fn state_file() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(dir) = std::env::var_os("NERI_WIN_TEST_DIR").map(PathBuf::from)
        && dir.is_absolute()
    {
        return Some(dir.join("client.json"));
    }
    #[cfg(all(windows, debug_assertions))]
    if let Some(run) = live::RUN.get() {
        return Some(run.dir.join("client.json"));
    }
    Some(
        dirs::config_dir()?
            .join("NeriPlayer-native")
            .join("client.json"),
    )
}
pub struct Shell {
    resizing_sidebar: bool,
    select: Option<select::Menu>,
    motion: chrome::Motion,
    menu: Option<menu::Popup>,
    settings: settings::Panel,
    diagnostics: diagnostics::Monitor,
    mods: mods::Panel,
    recorder: shortcuts::Recorder,
    sheet: sheet::Sheet,
    queue_panel: queue::Panel,
    shuffle_probe: Option<std::rc::Rc<heartbeat::Probe>>,
    editor: editor::Draft,
    home: home::Feed,
    panels: panels::Panels,
    devices: sound::Devices,
    models: karaoke::Models,
    resume: resume::Session,
    pub expanded: bool,
    pub state: State,
    page: Page,
    tracks: Vec<TrackInfo>,
    modified: std::collections::HashMap<String, std::time::SystemTime>,
    folders: std::collections::HashMap<PathBuf, Option<usize>>,
    visible: Vec<usize>,
    loading: bool,
    rescan: bool,
    scan_fixture: Option<(tempfile::TempDir, usize)>,
    scan_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    scan_progress: std::sync::Arc<std::sync::Mutex<String>>,
    scan_started: std::time::Instant,
    skipped_files: (usize, Vec<neri_library::library::scanner::ScanSkipped>),
    show_skipped: bool,
    status: String,
    current: Option<String>,
    pub focus: FocusHandle,
    smoke: bool,
    #[cfg(any(windows, target_os = "linux"))]
    desktop: desktop::Integration,
    cloud: cloud::Cloud,
    comments: comments::Discussion,
    player_comments: comments::Discussion,
    explore: explore::Explore,
    music: explore::music::Library,
    server: server::Server,
    room: together::Room,
    lan: lan::Session,
    downloads: downloads::Jobs,
    import: import::Preview,
    transfer: replica::Transfer,
    history: history::History,
    insights: insights::Analysis,
    meter: hot::Meter,
    recent_back: Page,
    detail_back: Page,
    files: downloads::Files,
    media: Option<media::Desktop>,
    field: input::Field,
    selected: Option<usize>,
    catalog: library::Catalog,
    tags: Option<library::tags::Dialog>,
    playlist_covers: std::collections::HashMap<String, String>,
    picker: Option<cloud::Picker>,
    picker_notice: Option<(std::time::Instant, String)>,
    adding: Option<Vec<String>>,
    batch: Option<batch::Selection>,
    sleep: Option<std::time::Instant>,
    unmute: u8,
    generation: u64,
    outgoing: Option<Audio>,
    matches: matching::Matches,
    resolving: bool,
}
impl Shell {
    pub fn new(
        paths: Vec<PathBuf>,
        smoke: bool,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Self {
        let focus = cx.focus_handle();
        win.focus(&focus, cx);
        let mut state = if smoke {
            State::default()
        } else {
            state_file()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        };
        state.volume = state.volume.min(100);
        state.prefs.initialize();
        if state.prefs.cover_blur {
            state.dynamic = false;
        }
        state.prefs.apply_content(state.international);
        if !smoke {
            state.prefs.configure_cache()
        }
        let mut diagnostics = diagnostics::Monitor::new(&state.system, smoke);
        if state.system.auto_update && !smoke {
            diagnostics.updates(cx)
        }
        diagnostics.level = state.prefs.log_level;
        state.appearance.init(state.light, win, cx);
        state.speed = state.speed.clamp(50, 200);
        cx.spawn(async move |this, cx| {
            let mut interval = 100;
            let mut last = std::time::Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(interval))
                    .await;
                if this
                    .update(cx, |p, cx| {
                        let Some(s) = p.shell.as_ref() else { return };
                        let reduced = s.expanded
                            && s.reduced_refresh()
                            && p.audio.as_ref().is_some_and(|a| a.engine.is_playing);
                        interval = if s.lan.active() {
                            8
                        } else if reduced {
                            33
                        } else if s.state.prefs.lightweight && !s.expanded {
                            250
                        } else {
                            100
                        };
                        if reduced && interval == 33 {
                            cx.notify();
                        }
                        if interval < 100 && last.elapsed() < Duration::from_millis(95) {
                            if interval == 8 {
                                p.poll_lan();
                            }
                            return;
                        }
                        last = std::time::Instant::now();
                        #[cfg(all(windows, debug_assertions))]
                        if live::RUN.get().is_some()
                            && !p.audio.as_ref().is_some_and(|a| a.engine.is_playing)
                        {
                            // Keep the regression clock advancing while the real client is idle.
                            cx.notify();
                            return;
                        }
                        if s.smoke {
                            cx.notify();
                            return;
                        }
                        if s.sync_due() {
                            p.sync_action(replica::Op::Run, cx);
                            return;
                        }
                        if s.sleep.is_none()
                            && !s.lan.active()
                            && !(s.page == Page::Together && s.lan.tab)
                            && !p
                                .audio
                                .as_ref()
                                .is_some_and(|a| a.engine.is_playing || a.ended || a.stall_pending)
                        {
                            p.mod_requests(cx);
                            return;
                        }
                        if let Some(a) = &mut p.audio {
                            a.tick();
                        }
                        p.update_client(p.start.elapsed().as_secs_f32(), cx);
                        if !p.shell.as_ref().unwrap().expanded || (reduced && interval == 8) {
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut shell = Self {
            resizing_sidebar: false,
            select: None,
            motion: Default::default(),
            menu: None,
            settings: Default::default(),
            diagnostics,
            mods: Default::default(),
            recorder: Default::default(),
            sheet: Default::default(),
            queue_panel: Default::default(),
            shuffle_probe: None,
            editor: Default::default(),
            home: Default::default(),
            #[cfg(any(windows, target_os = "linux"))]
            desktop: desktop::Integration::start(
                win,
                cx,
                state.shortcuts && (!smoke || std::env::var_os("NERI_KEYS_CAPTURE").is_some()),
                state.bindings.triggers(),
                state.appearance.icon_index(),
            ),
            panels: Default::default(),
            resume: resume::Session::load(smoke),
            expanded: false,
            devices: Default::default(),
            models: karaoke::Models::load(smoke),
            state,
            page: Page::Home,
            tracks: vec![],
            modified: Default::default(),
            folders: Default::default(),
            visible: vec![],
            loading: false,
            rescan: false,
            scan_fixture: None,
            scan_cancel: Default::default(),
            scan_progress: Default::default(),
            scan_started: std::time::Instant::now(),
            skipped_files: Default::default(),
            show_skipped: false,
            status: String::new(),
            focus,
            current: None,
            smoke,
            cloud: cloud::Cloud::default(),
            comments: Default::default(),
            player_comments: Default::default(),
            explore: Default::default(),
            music: Default::default(),
            server: Default::default(),
            room: Default::default(),
            lan: Default::default(),
            downloads: Default::default(),
            import: Default::default(),
            transfer: Default::default(),
            history: Default::default(),
            insights: Default::default(),
            meter: Default::default(),
            recent_back: Page::Home,
            detail_back: Page::Home,
            files: Default::default(),
            media: media::Desktop::connect(win, cx),
            field: Default::default(),
            selected: None,
            catalog: Default::default(),
            tags: None,
            playlist_covers: Default::default(),
            picker: None,
            picker_notice: None,
            adding: None,
            batch: None,
            sleep: None,
            unmute: 50,
            generation: 0,
            outgoing: None,
            matches: Default::default(),
            resolving: false,
        };
        if !paths.is_empty() {
            shell.page = Page::Library;
        } else if !smoke {
            shell.page = shell.state.prefs.start_page();
        }
        shell.tracks.clone_from(&shell.state.remote);
        #[cfg(all(windows, debug_assertions))]
        if let Some(run) = live::RUN.get() {
            shell.cloud.live_session(run.api.clone(), run.uid);
            shell.state.volume = 2;
        }
        #[cfg(all(windows, debug_assertions))]
        if !smoke
            && std::env::var_os("NERI_WIN_TEST_DIR").is_some()
            && std::env::var_os("NERI_LIBRARY_PREVIEW").is_some()
        {
            shell.cloud.preview_library();
        }
        if shell.state.remember && !smoke && !shell.cloud.signed_in() {
            shell.cloud.restore(cx);
        }
        if let Some([base, nick]) = &shell.state.system.room {
            shell.room.fields[0] = base.clone();
            shell.room.fields[1] = nick.clone();
        }
        if !smoke
            && state_file().is_some_and(|p| p.with_file_name("mods").join("index.json").exists())
        {
            shell.mods.start(false, cx)
        }
        shell.scan(paths, cx);
        shell
    }
    pub(crate) fn player_liked(&self, audio: &Audio) -> bool {
        audio
            .queue
            .current()
            .is_some_and(|t| self.state.liked_url(&t.url))
    }
    pub(crate) fn player_muted(&self) -> bool {
        self.state.volume == 0
    }
    fn save(&mut self) {
        self.cloud.observe_hearts(&self.state.favorites);
        let path = if self.smoke {
            let Some(dir) = std::env::var_os("NERI_DRAG_TEST") else {
                return;
            };
            PathBuf::from(dir).join("drag-fixture.json")
        } else {
            let Some(path) = state_file() else { return };
            path
        };
        let result = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(path.parent().unwrap())?;
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(&self.state)?)?;
            std::fs::rename(tmp, path)
        })();
        if let Err(e) = result {
            self.status = format!("保存失败：{e}");
        }
    }
}
#[derive(Clone, Copy)]
enum Action {
    ToggleQueue,
    CollapseNav,
    FoldLists,
    Batch(batch::Op),
    Thread(comments::Op),
    Migrate(bool),
    Backup(Option<bool>),
    ConfigBackup(bool),
    Replicate(replica::Op),
    Lyrics(matching::Op),
    M3u(bool),
    Catalog(library::Op),
    Sound(sound::Change),
    Vocal(karaoke::Op),
    #[cfg(any(windows, target_os = "linux"))]
    Shortcuts(bool),
    Bind(shortcuts::Op),
    Panel(bool),
    DesktopStyle(panels::Edit),
    Restore,
    Download(usize),
    CancelDownload(usize),
    RetryDownload(usize),
    CancelAllDownloads,
    Files(downloads::Op),
    DownloadDir,
    Server(server::Command),
    Room(together::Op),
    Lan(lan::Op),
    SearchVideo(explore::Provider, bool),
    BiliLogin,
    BiliFolder(u64),
    ExploreBack,
    Creator(explore::creator::Op),
    ExploreOpen(usize),
    Music(explore::music::Op),
    Login,
    Remember,
    Logout,
    Load(cloud::Section),
    Home(home::Op),
    Browse(i8),
    OpenSong(u64),
    PlayCloud(usize),
    PlaylistBack,
    PlaylistShuffle,
    SaveCloudList(cloud::Section),
    SyncFavorites,
    RecentAll,
    SearchBack,
    VideoTab(explore::Provider),
    NeteaseTab,
    ExploreTag(usize),
    ClearCloudSearch,
    ClearSearchHistory,
    SearchHistory(usize),
    CloudLike(u64),
    Manage(cloud::Change),
    ClosePicker,
    AskClearRecent,
    DismissClearRecent,
    PickLocal(usize),
    HistorySync,
    Go(Page),
    Import(bool),
    Scan,
    CancelScan,
    ToggleSkipped,
    Tags(library::tags::Op),
    Play(usize),
    Like(usize),
    Toggle,
    Next(bool),
    Expand,
    Volume(i16),
    Shuffle,
    CycleShuffle,
    Repeat,
    Look(appearance::Change),
    FadeLook(appearance::Change),
    Blur,
    Translation,
    Roman,
    Words,
    LyricSize(i16),
    LyricSpacing(i16),
    LyricCenter,
    Offset(i32),
    Timing(bool, i32),
    Dynamic,
    Preferences(settings::Tab),
    System(diagnostics::Op),
    Preference(preferences::Edit),
    Dsp(dsp::Edit),
    Mod(mods::Op),
    More,
    Subpage(sheet::View),
    Editor(editor::Op),
    StreamLevel(usize),
    DefaultLevel(usize, usize),
    ShareCurrent,
    CurrentComments,
    PlayerElement(settings::Element),
    Speed(i16),
    Band(usize, i32),
    Timer(u64),
    Mute,
    CurrentLike,
    Edit(input::Kind),
    Submit,
    Select(usize),
    Add(Option<usize>),
    Remove(usize),
    Enqueue(usize),
    Up(usize),
    Cancel,
}

fn time(ms: u64) -> String {
    format!("{}:{:02}", ms / 60000, ms / 1000 % 60)
}
fn row() -> Div {
    div().flex().items_center().gap_3()
}
fn column() -> Div {
    div().flex().flex_col()
}
// Keep the non-client hit regions separate so Windows owns dragging, Snap and system commands.
pub(crate) fn caption(win: &Window, player: bool, light: bool) -> Div {
    let ink = if light { 0x1d1d1f } else { 0xf2f2f5 };
    let mut controls = row().gap(px(2.)).pr(px(6.)).pl(px(4.)).h_full();
    for (area, glyph) in [
        (WindowControlArea::Min, "\u{e921}"),
        (
            WindowControlArea::Max,
            if win.is_maximized() {
                "\u{e923}"
            } else {
                "\u{e922}"
            },
        ),
        (WindowControlArea::Close, "\u{e8bb}"),
    ] {
        let close = matches!(area, WindowControlArea::Close);
        controls = controls.child(
            div()
                .w(px(40.))
                .h(px(28.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(11.))
                .text_color(rgb(ink))
                .hover(move |d| {
                    if close {
                        d.bg(rgb(0xe81123)).text_color(rgb(0xffffff))
                    } else {
                        d.bg(rgba(ink << 8 | 0x1f))
                    }
                })
                .window_control_area(area)
                .child(glyph),
        );
    }
    row()
        .absolute()
        .left_0()
        .right_0()
        .top_0()
        .h(px(36.))
        .gap_0()
        .child(
            div()
                .flex_1()
                .h_full()
                .when(!player, |d| d.mr(px(80.)))
                .window_control_area(WindowControlArea::Drag),
        )
        .child(controls)
}
fn symbol(index: u8, size: f32) -> Div {
    div()
        .flex_none()
        .font_family("Material Symbols Rounded")
        .text_size(px(size))
        .line_height(px(size))
        .child(char::from_u32(0xe000 + index as u32).unwrap().to_string())
}
fn icon_button(index: u8, active: bool, action: Action, cx: &mut Context<Player>) -> Div {
    let main = matches!(action, Action::Toggle);
    let size = if main { 46. } else { 36. };
    let d = div();
    #[cfg(all(windows, debug_assertions))]
    let d = live::control(d, action);
    d.flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .size(px(size))
        .cursor_pointer()
        .when(active, |d| d.text_color(rgb(0xa88fff)))
        .when(main, |d| d.mx(px(6.)))
        .hover(|d| d.bg(rgba(0x9888db32)))
        .child(symbol(
            index,
            if main {
                25.
            } else if matches!(action, Action::Next(_)) {
                27.
            } else {
                20.
            },
        ))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, _, cx| p.act(action, cx)),
        )
}
fn button(
    label: impl Into<SharedString>,
    active: bool,
    action: Action,
    cx: &Context<Player>,
) -> Div {
    let (accent, ink) = appearance::button_colors(cx);
    let d = div();
    #[cfg(all(windows, debug_assertions))]
    let d = live::control(d, action);
    d.px_3()
        .h(px(34.))
        .flex()
        .items_center()
        .text_size(px(13.))
        .rounded_full()
        .cursor_pointer()
        .when(active, |d| {
            d.bg(rgb(accent))
                .text_color(rgb(ink))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .hover(move |d| {
            if active {
                d.bg(rgb(appearance::mix(accent, ink, 0.12)))
            } else {
                d.bg(rgba(accent << 8 | 0x24))
            }
        })
        .child(preferences::tr(label))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, _, cx| p.act(action, cx)),
        )
}
impl Player {
    fn refresh(&mut self) {
        let s = self.shell.as_mut().unwrap();
        s.home.invalidate_library();
        for t in &mut s.tracks {
            s.state.edits.apply(t);
        }
        if (s.page == Page::Lists && s.selected.is_none()) || s.picker.is_some() {
            s.index_playlist_covers()
        }
        s.visible = match s.page {
            Page::Lists => s
                .selected
                .and_then(|n| s.state.lists.get(n))
                .map(|(_, urls)| {
                    urls.iter()
                        .filter_map(|u| s.tracks.iter().position(|t| &t.url == u))
                        .collect()
                })
                .unwrap_or_default(),
            Page::Home if s.home.full.is_some() => s.home.full.as_ref().unwrap().indices(&s.field),
            Page::Home => s
                .state
                .recent
                .iter()
                .filter_map(|u| s.tracks.iter().position(|t| &t.url == u))
                .chain(
                    s.tracks
                        .iter()
                        .enumerate()
                        .filter_map(|(i, t)| (!s.state.recent.contains(&t.url)).then_some(i)),
                )
                .take(12)
                .collect(),
            Page::Queue => (0..self.audio.as_ref().map_or(0, |a| a.queue.tracks.len())).collect(),
            Page::Favorites => s.favorite_indices(),
            Page::Recent => s.recent_indices(),
            Page::Hot => vec![],
            Page::WeekHot | Page::MonthHot => s.hot_indices(s.page),
            Page::Explore => (0..s.explore.rows.len()).collect(),
            Page::BiliLibrary | Page::Collections => vec![],
            Page::YoutubeLibrary if !s.music.local => vec![],
            Page::YoutubeLibrary => s
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    (t.source == neri_model::TrackSource::Youtube
                        && s.state.favorites.contains(&t.url))
                    .then_some(i)
                })
                .collect(),
            Page::Server => (0..s.server.rows.len()).collect(),
            Page::Downloads => s.download_indices(),
            Page::ModPage
            | Page::ModCollection
            | Page::Debug
            | Page::Settings
            | Page::Together
            | Page::Netease
            | Page::Stats => vec![],
            Page::Library => s
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| (t.source == neri_model::TrackSource::Local).then_some(i))
                .collect(),
        };
        if s.page == Page::Library {
            s.catalog
                .filter(&s.tracks, &mut s.visible, &s.state, &s.modified);
        }
        if s.page == Page::Library && s.catalog.grid() {
            let query = if s.field.kind == Some(input::Kind::Local) {
                s.field.value.trim().to_lowercase()
            } else {
                String::new()
            };
            s.catalog.build_groups(&s.tracks, &s.visible, &query);
            s.visible.clear();
        } else if matches!(
            s.field.kind,
            Some(input::Kind::Local | input::Kind::RecentFilter)
        ) {
            let query = s.field.value.trim().to_lowercase();
            let words = query.replace('\\', "/");
            s.visible.retain(|&i| {
                let t = &s.tracks[i];
                if s.page == Page::Library {
                    let text = format!("{} {} {} {}", t.title, t.artist, t.album, t.url)
                        .to_lowercase()
                        .replace('\\', "/");
                    return words.split_whitespace().all(|word| text.contains(word));
                }
                [&t.title, &t.artist, &t.album]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&query))
            });
        }
        self.reconcile_batch();
    }
    fn item(&self, i: usize) -> Option<&TrackInfo> {
        let s = self.shell.as_ref()?;
        let index = *s.visible.get(i)?;
        if s.page == Page::Home
            && let Some(full) = &s.home.full
        {
            full.tracks().get(index)
        } else if s.page == Page::Queue {
            self.audio.as_ref()?.queue.tracks.get(index)
        } else if s.page == Page::Explore {
            s.explore.rows.get(index)
        } else if s.page == Page::Server {
            s.server.rows.get(index)
        } else {
            s.tracks.get(index)
        }
    }
    pub(crate) fn profile_start(&mut self, cx: &mut Context<Self>) {
        let s = self.shell.as_ref().unwrap();
        if s.loading || s.tracks.is_empty() {
            return;
        }
        self.act(Action::Go(Page::Library), cx);
        self.act(Action::Play(0), cx);
        self.act(Action::Expand, cx);
    }
    pub(crate) fn player_comments_layer(
        &self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.shell.as_ref()?.player_comments.overlay(win, cx)
    }
    pub(crate) fn queue_layer(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.shell
            .as_mut()?
            .queue_overlay(self.audio.as_ref(), win, cx)
    }
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        use self::Action::*;
        let s = self.shell.as_mut().unwrap();
        if !matches!(action, Bind(_)) && s.recorder.target.is_some() {
            s.recorder = Default::default();
        }
        if let Some(menu) = &mut s.menu {
            menu.close();
        }
        if let Like(i) | Add(Some(i)) = action {
            if matches!(s.page, Page::Explore | Page::Server | Page::Queue)
                || (s.page == Page::Home && s.home.full.is_some())
            {
                if let Some(t) = self.item(i).cloned() {
                    if t.source != neri_model::TrackSource::Local {
                        self.shell.as_mut().unwrap().remember(t);
                    }
                }
            }
        }
        let s = self.shell.as_mut().unwrap();
        if matches!(
            action,
            Go(_)
                | Select(_)
                | Load(_)
                | SearchVideo(_, _)
                | Server(_)
                | Catalog(_)
                | Browse(_)
                | Manage(_)
                | Login
                | Logout
                | ExploreBack
                | ExploreOpen(_)
                | BiliFolder(_)
                | Edit(_)
        ) && !matches!(action, Edit(input::Kind::PlaylistFilter))
            && !(s.page == Page::Downloads && matches!(action, Edit(input::Kind::RecentFilter)))
        {
            s.batch = None;
        }
        if !matches!(action, Catalog(_)) {
            s.catalog.pending = None;
        }
        match action {
            AskClearRecent => s.catalog.pending = Some(library::Op::ClearRecent),
            DismissClearRecent => {}
            CollapseNav => {
                s.state.collapsed = !s.state.collapsed;
                s.save();
            }
            FoldLists => {
                s.state.folded = !s.state.folded;
                s.save();
            }
            Lan(op) => self.lan_action(op),
            Room(_) if s.lan.active() => s.status = "请先退出局域网房间".into(),
            Room(op) => self.room_action(op, cx),
            Batch(op) => self.batch_action(op, cx),
            Vocal(op) => self.vocal_action(op, cx),
            Migrate(apply) => s.import_data(apply, cx),
            Backup(format) => s.backup(format, cx),
            ConfigBackup(export) => s.config_backup(export, cx),
            Replicate(op) => self.sync_action(op, cx),
            Lyrics(op) => self.choose_lyrics(op, cx),
            M3u(export) => s.m3u(export, cx),
            Catalog(library::Op::PlayArtist(i)) => {
                let tracks = s
                    .catalog
                    .artist_tracks(i)
                    .iter()
                    .map(|&n| s.tracks[n].clone())
                    .collect();
                self.play_set(tracks, 0, false, cx);
            }
            Catalog(op) => {
                s.catalog_op(op, cx);
                self.refresh();
            }
            Download(i) => {
                if let Some(t) = self.item(i).cloned() {
                    self.queue_downloads(vec![t], cx);
                }
            }
            CancelDownload(i) => s.downloads.cancel(i),
            RetryDownload(i) => self.retry_download(i, cx),
            CancelAllDownloads => s.downloads.cancel_all(),
            Files(op) => self.file_action(op, cx),
            DownloadDir => {
                if s.downloads.busy() {
                    return;
                }
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("选择下载目录".into()),
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = dialog.await {
                        let _ = this.update(cx, |p, cx| {
                            let s = p.shell.as_mut().unwrap();
                            if let Some(path) = paths.first().filter(|_| !s.downloads.busy()) {
                                s.state.download_dir = Some(path.clone());
                                s.save();
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }
            Server(cmd) => {
                s.server.command(cmd, cx);
                self.refresh();
            }
            Music(op) => self.music_action(op, cx),
            ExploreOpen(i) => {
                s.explore.open_link(i, cx);
                self.refresh();
            }
            BiliLogin => {
                if s.explore.reset_login(cx) {
                    s.cancel_open();
                    self.refresh();
                }
            }
            BiliFolder(id) => {
                s.page = Page::Explore;
                s.field = Default::default();
                s.explore
                    .search(explore::Provider::Folder, id.to_string(), false, cx);
                self.refresh();
            }
            Creator(op) => self.creator_action(op, cx),
            ExploreBack => {
                s.field = Default::default();
                s.explore.back();
                self.refresh();
            }
            SearchVideo(provider, more) => {
                if matches!(
                    s.page,
                    Page::BiliLibrary | Page::Collections | Page::YoutubeLibrary
                ) {
                    s.page = Page::Explore;
                    s.explore.query.clear();
                }
                let q = if !more && s.field.kind == Some(input::Kind::Explore) {
                    s.field.value.trim().to_string()
                } else {
                    s.explore.query.clone()
                };
                if !more {
                    if provider.keyword() {
                        s.record_search(q.clone());
                    }
                    s.field = Default::default();
                }
                s.explore.search(provider, q, more, cx);
                self.refresh();
            }
            Remember => {
                if s.state.remember {
                    if s.cloud.forget() {
                        s.state.remember = false;
                    }
                } else {
                    s.state.remember = true;
                    if !s.smoke {
                        s.cloud.persist();
                    }
                }
                s.save();
            }
            Home(op) => self.home_action(op, cx),
            Login | Logout => {
                s.home.reset();
                s.field = Default::default();
                s.cancel_open();
                s.history = Default::default();
                if self
                    .audio
                    .as_ref()
                    .and_then(|a| a.queue.current())
                    .is_some_and(|t| t.source == neri_model::TrackSource::Netease)
                {
                    self.audio = None;
                    s.resume.clear();
                    s.player_comments.close();
                    s.expanded = false;
                }
                if matches!(action, Login) {
                    s.cloud.login(cx)
                } else {
                    s.cloud.logout();
                    if s.state.remember && !s.smoke && s.cloud.forget() {
                        s.state.remember = false;
                        s.save();
                    }
                }
                self.refresh();
            }
            HistorySync => {
                s.state.sync_history = !s.state.sync_history;
                s.history = Default::default();
                s.save();
            }
            Thread(comments::Op::Track(i)) => {
                if let Some(t) = self.item(i).cloned() {
                    self.shell.as_mut().unwrap().discussion_track(t, cx);
                }
            }
            Thread(op) => s.discussion(op, cx),
            CloudLike(id) => {
                s.toggle_cloud_heart(id);
                self.refresh();
            }
            ExploreTag(i) => s.cloud.select_tag(i, cx),
            NeteaseTab => {
                s.cloud.query = if s.field.kind == Some(input::Kind::Explore) {
                    s.field.value.trim().into()
                } else {
                    s.explore.query.clone()
                };
                s.field = Default::default();
                self.act(Load(cloud::Section::Search), cx);
            }
            VideoTab(provider) => {
                let query = if matches!(
                    s.field.kind,
                    Some(input::Kind::Cloud | input::Kind::Explore)
                ) {
                    s.field.value.trim().to_owned()
                } else if s.page == Page::Explore {
                    s.explore.query.clone()
                } else {
                    s.cloud.query.clone()
                };
                s.field = Default::default();
                s.page = Page::Explore;
                s.explore.query = query;
                self.act(SearchVideo(provider, false), cx);
            }
            SearchBack => {
                if s.page == Page::Explore && s.explore.from_library() {
                    return self.act(Go(Page::YoutubeLibrary), cx);
                }
                if s.page == Page::Explore {
                    match s.explore.provider {
                        explore::Provider::Collection(..) => {
                            return self.act(Go(Page::Collections), cx);
                        }
                        explore::Provider::Folder | explore::Provider::Later => {
                            return self.act(Go(Page::BiliLibrary), cx);
                        }
                        _ => {}
                    }
                }
                s.cloud.close_playlist();
                self.act(Go(Page::Home), cx);
            }
            ClearCloudSearch => {
                if s.page == Page::Explore {
                    let provider = if s.explore.provider.youtube() {
                        explore::Provider::Youtube
                    } else {
                        explore::Provider::Music
                    };
                    s.field = Default::default();
                    s.explore.query.clear();
                    self.act(SearchVideo(provider, false), cx);
                    return self.act(Edit(input::Kind::Explore), cx);
                }
                s.cloud.query.clear();
                s.field = Default::default();
                self.act(Load(cloud::Section::Search), cx);
                self.act(Edit(input::Kind::Cloud), cx);
            }
            ClearSearchHistory => {
                s.state.search_history.clear();
                s.save();
            }
            SearchHistory(i) => {
                if let Some(q) = s.state.search_history.get(i) {
                    if s.page == Page::Explore {
                        let provider = s.explore.provider;
                        s.explore.query = q.clone();
                        s.field = Default::default();
                        return self.act(SearchVideo(provider, false), cx);
                    }
                    s.cloud.query = q.clone();
                    s.field = Default::default();
                    self.act(Load(cloud::Section::Search), cx);
                }
            }
            PlaylistBack => {
                s.field = Default::default();
                s.batch = None;
                if let Some(origin) = s.cloud.detail_origin() {
                    s.cloud.close_playlist();
                    self.act(Go(origin), cx);
                } else {
                    s.cloud.navigate(0, cx)
                }
            }
            RecentAll => {
                let (tracks, _) = s.recent_queue(None);
                self.play_set(tracks, 0, false, cx);
            }
            SyncFavorites => {
                if s.cloud.signed_in() {
                    s.cloud.request_hearts();
                } else {
                    s.show_notice("请先登录网易云音乐".into(), cx);
                }
            }
            SaveCloudList(section) => s.toggle_saved_cloud(section),
            PlaylistShuffle => {
                let tracks = if s.page == Page::Home
                    && let Some(full) = &s.home.full
                {
                    full.tracks().to_vec()
                } else if s.page == Page::Recent {
                    s.recent_queue(None).0
                } else if s.page == Page::Explore {
                    s.explore.rows.clone()
                } else if matches!(s.page, Page::Lists | Page::Favorites | Page::Library) {
                    s.visible.iter().map(|&i| s.tracks[i].clone()).collect()
                } else {
                    s.cloud.tracks()
                };
                if !tracks.is_empty() {
                    let start = (uuid::Uuid::new_v4().as_u128() % tracks.len() as u128) as usize;
                    let mut q = neri_playback::queue::PlayQueue::new();
                    q.set_tracks(tracks, start);
                    q.toggle_shuffle();
                    self.open_at(q, false, 0, cx);
                }
            }
            ClosePicker => s.dismiss_picker(),
            PickLocal(i) => {
                if s.picker_current(self.audio.as_ref()) {
                    s.pick_local(i, cx);
                    self.refresh();
                }
            }
            Manage(op @ cloud::Change::Collect(_, id, epoch)) => {
                if s.picker_matches(id, epoch, self.audio.as_ref()) {
                    let songs = s.picker_songs();
                    if songs.first() == Some(&id) {
                        let opened = s.picker.as_ref().unwrap().opened;
                        s.cloud
                            .manage_targets(op, String::new(), Some((opened, songs)), cx);
                    }
                }
            }
            Manage(op) => s.cloud.manage(op, String::new(), cx),
            PlayCloud(i) => {
                let tracks = s.cloud.tracks();
                #[cfg(all(windows, debug_assertions))]
                if let Some(run) = live::RUN.get()
                    && let Some(next) = &run.next
                {
                    assert_eq!(tracks[i].id, run.id.to_string());
                    return self.play_set(vec![tracks[i].clone(), next.clone()], 0, false, cx);
                }
                self.play_set(tracks, i, false, cx);
            }
            OpenSong(id) => cx.open_url(&format!("https://music.163.com/#/song?id={id}")),
            Browse(delta) => s.cloud.navigate(delta, cx),
            Load(section) => {
                if s.page != Page::Netease
                    && matches!(
                        section,
                        cloud::Section::Playlist(_)
                            | cloud::Section::Artist(_)
                            | cloud::Section::ArtistAlbums(_)
                            | cloud::Section::Album(_)
                    )
                {
                    s.cloud.close_playlist();
                    s.cloud.origin = Some(s.page);
                }
                s.comments.close();
                if section.is_search() && s.field.kind == Some(input::Kind::Cloud) {
                    s.cloud.query = s.field.value.trim().to_owned();
                }
                if section.is_search() && !s.cloud.query.is_empty() {
                    s.cloud.origin = None;
                    s.record_search(s.cloud.query.clone());
                }
                s.field = Default::default();
                s.adding = None;
                s.page = if matches!(section, cloud::Section::Week | cloud::Section::All) {
                    if s.page != Page::Stats {
                        s.detail_back = s.page;
                    }
                    Page::Stats
                } else {
                    Page::Netease
                };
                s.cloud.load(section, cx);
                self.refresh();
            }
            Sound(change) => self.change_sound(change, cx),
            More => s.sheet.toggle(),
            Subpage(view) => s.sheet.navigate(view),
            Editor(op) => self.edit_current(op, cx),
            StreamLevel(i) => self.switch_level(i, cx),
            DefaultLevel(platform, i) => {
                if let Some(source) = sound::sources().get(platform)
                    && !s.resolving
                    && i < s.state.sound.levels(source).len()
                {
                    if self
                        .audio
                        .as_ref()
                        .and_then(|a| a.queue.current())
                        .is_some_and(|t| &t.source == source)
                    {
                        self.switch_level(i, cx)
                    } else {
                        s.state.sound.commit_level(source, i);
                        s.save()
                    }
                }
            }
            ShareCurrent => {
                if let Some(t) = self.audio.as_ref().and_then(|a| a.queue.current()) {
                    let url = match t.url.split_once(':') {
                        Some(("netease", id)) => format!("https://music.163.com/song?id={id}"),
                        Some(("youtube", id)) => format!("https://music.youtube.com/watch?v={id}"),
                        Some(("bilibili", id)) => format!(
                            "https://www.bilibili.com/video/{}",
                            id.split(':').next().unwrap_or_default()
                        ),
                        _ => String::new(),
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        format!("{} - {} {url}", t.title, t.artist).trim().into(),
                    ));
                    s.sheet.copied = true;
                }
            }
            CurrentComments => {
                if s.expanded
                    && let Some(t) = self.audio.as_ref().and_then(|a| a.queue.current()).cloned()
                {
                    if s.sheet.open {
                        s.sheet.toggle();
                    }
                    s.discussion_track(t, cx);
                }
            }
            System(op) => self.system_action(op, cx),
            Preference(op) => self.edit_preference(op, cx),
            Dsp(op) => self.edit_dsp(op, cx),
            Mod(op) => self.mod_action(op, cx),
            Preferences(tab) => {
                if tab == settings::Tab::Mods {
                    s.mods.start(s.smoke, cx)
                }
                s.settings.select(tab);
                if s.page != Page::Settings || s.expanded {
                    self.act(Go(Page::Settings), cx);
                } else {
                    s.field = Default::default();
                }
            }
            PlayerElement(element) => {
                let ui = &mut s.state.player_ui;
                match element {
                    settings::Element::Info(i) => ui.info[i] = !ui.info[i],
                    settings::Element::Disc(disc) => ui.disc = disc,
                    settings::Element::Badge => ui.badge = !ui.badge,
                    settings::Element::Title => ui.title = !ui.title,
                    settings::Element::Dock => ui.dock = !ui.dock,
                }
                s.save();
            }
            ToggleQueue => {
                if s.lan.active() && !s.queue_panel.is_open() {
                    return self.act(Go(Page::Together), cx);
                }
                s.select = None;
                s.recorder = Default::default();
                s.queue_panel.toggle();
            }
            Go(page) => {
                s.queue_panel.close();
                s.player_comments.close();
                s.files.pending.clear();
                if page == Page::Favorites {
                    s.cloud.request_hearts();
                }
                if page == Page::Home && s.page == Page::Home {
                    s.home.full = None;
                }
                let page = if page == Page::Queue && s.lan.active() {
                    Page::Together
                } else {
                    page
                };
                if !matches!(page, Page::ModPage | Page::ModCollection) {
                    s.mods.leave()
                }
                if page == Page::Debug && !s.state.system.developer {
                    return;
                }
                if page != s.page {
                    s.diagnostics.record(format!("页面 · {}", page.name()))
                }
                if matches!(page, Page::Hot | Page::WeekHot | Page::MonthHot) {
                    s.flush_meter(false, false)
                }
                if matches!(page, Page::Stats | Page::Downloads) && page != s.page {
                    s.detail_back = s.page;
                }
                if page == Page::Recent && s.page != Page::Recent {
                    s.recent_back = s.page;
                }
                s.reset_lists();
                if page == Page::Lists {
                    s.selected = None;
                }
                s.comments.close();
                if page == Page::Settings {
                    s.devices.refresh(cx);
                }
                s.expanded = false;
                s.field = Default::default();
                s.adding = None;
                if page == Page::Stats {
                    s.cloud.load(cloud::Section::Week, cx);
                }
                if page == Page::Netease {
                    s.cloud.close_playlist()
                }
                if page == Page::Server && !s.smoke && !s.server.loaded {
                    s.server.command(server::Command::Profiles, cx);
                }
                s.page = page;
                self.refresh();
            }
            Import(dir) if !s.loading => {
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: !dir,
                    directories: dir,
                    multiple: true,
                    prompt: Some("添加到音乐库".into()),
                });
                cx.spawn(async move |this, cx| {
                    let response = dialog.await;
                    let _ = this.update(cx, |p, cx| {
                        let s = p.shell.as_mut().unwrap();
                        match response {
                            Ok(Ok(Some(paths))) => s.scan(paths, cx),
                            Ok(Ok(None)) => {}
                            _ => s.status = "无法打开文件选择器".into(),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Import(_) => {}
            Scan => s.scan(vec![], cx),
            Tags(op) => s.tag_action(op, cx),
            ToggleSkipped => s.show_skipped = !s.show_skipped,
            CancelScan => s
                .scan_cancel
                .store(true, std::sync::atomic::Ordering::Relaxed),
            Play(i) if s.page == Page::Recent && i < s.visible.len() => {
                let (tracks, index) = s.recent_queue(Some(s.visible[i]));
                self.play_set(tracks, index, false, cx);
            }
            Play(i) if i < s.visible.len() => {
                if s.page == Page::Home
                    && let Some(full) = &s.home.full
                {
                    let (tracks, index) = (full.tracks().to_vec(), s.visible[i]);
                    self.play_set(tracks, index, false, cx);
                    return;
                }
                let tracks = if s.page == Page::Queue {
                    self.audio.as_ref().unwrap().queue.tracks.clone()
                } else if s.page == Page::Explore {
                    s.explore.rows.clone()
                } else if s.page == Page::Server {
                    s.server.rows.clone()
                } else {
                    s.visible.iter().map(|&n| s.tracks[n].clone()).collect()
                };
                self.play_set(tracks, i, false, cx);
            }
            Play(_) => {}
            Dynamic | Speed(_) | Band(..) | Timer(_) | Mute | CurrentLike | Edit(_) | Submit
            | Select(_) | Add(_) | Remove(_) | Enqueue(_) | Up(_) | Cancel => {
                self.library_action(action, cx)
            }
            Like(i) => {
                if let Some(url) = self.item(i).map(|t| t.url.clone()) {
                    let s = self.shell.as_mut().unwrap();
                    s.toggle_heart(url);
                    self.refresh();
                }
            }
            Volume(delta) => {
                s.state.volume = (s.state.volume as i16 + delta).clamp(0, 100) as u8;
                if let Some(a) = &mut self.audio {
                    a.engine.set_volume(s.state.volume as f32 / 100.);
                }
                s.save();
            }
            Look(change) => s.change_look(change, cx),
            FadeLook(change) => s.fade_look(change, cx),
            Blur => {
                s.state.blur = !s.state.blur;
                s.save();
            }
            Translation
            | Roman
            | Words
            | Offset(_)
            | Timing(_, _)
            | LyricSize(_)
            | LyricSpacing(_)
            | LyricCenter => {
                match action {
                    LyricSize(d) => {
                        s.state.lyric_size = if d == 0 {
                            40
                        } else {
                            s.state.lyric_size.saturating_add(d).clamp(24, 56)
                        };
                    }
                    LyricSpacing(d) => {
                        s.state.lyric_spacing = if d == 0 {
                            85
                        } else {
                            s.state.lyric_spacing.saturating_add(d).clamp(60, 140)
                        };
                    }
                    LyricCenter => s.state.lyric_center = !s.state.lyric_center,
                    Translation => s.state.translation = !s.state.translation,
                    Roman => s.state.roman = !s.state.roman,
                    Words => s.state.words = !s.state.words,
                    Timing(track, d) => {
                        if let Some(a) = &self.audio {
                            s.state.timing.adjust(a, track, d)
                        }
                    }
                    Offset(d) => {
                        s.state.offset = if d == 0 {
                            0
                        } else {
                            s.state.offset.saturating_add(d).clamp(-30000, 30000)
                        }
                    }
                    _ => unreachable!(),
                }
                s.save();
            }
            #[cfg(any(windows, target_os = "linux"))]
            Shortcuts(on) => {
                s.state.shortcuts = on;
                s.desktop.configure(on, s.state.bindings.triggers(), true);
                s.save();
            }
            Bind(op) => s.binding(op),
            Panel(lyrics) => s.panels.toggle(lyrics, cx),
            DesktopStyle(edit) => {
                s.state.desktop.edit(edit);
                s.save();
            }
            Restore => self.restore(cx),
            Expand => {
                if s.expanded {
                    s.player_comments.close();
                }
                s.expanded = self.audio.is_some() && !s.expanded;
            }
            Toggle if s.lan.active() => self.lan_action(lan::Op::Toggle),
            Repeat | Shuffle | CycleShuffle if s.lan.active() => {
                self.lan_action(lan::Op::Mode(matches!(action, Shuffle | CycleShuffle)))
            }
            CycleShuffle => self.cycle_shuffle(cx),
            Toggle if s.resolving => s.cancel_open(),
            Toggle if self.audio.as_ref().is_some_and(|a| a.stalled.is_some()) => {
                self.recover_stream(true, cx)
            }
            Toggle if self.audio.is_none() && s.resume.available() => self.restore(cx),
            Toggle if self.audio.is_none() && matches!(s.page, Page::Netease | Page::Stats) => {
                self.act(PlayCloud(0), cx)
            }
            Toggle if self.audio.is_none() => self.act(Play(0), cx),
            Toggle
                if s.state.prefs.fade || self.audio.as_ref().is_some_and(|a| a.fade.is_some()) =>
            {
                let a = self.audio.as_ref().unwrap();
                if a.engine.ended_transition().is_some() {
                    self.audio.as_mut().unwrap().toggle()
                } else {
                    let pause = a
                        .fade
                        .as_ref()
                        .map_or(a.engine.is_playing, |(_, pause)| !pause);
                    let ms = s.state.prefs.durations[pause as usize];
                    self.fade_playback(pause, ms, cx);
                }
            }
            Next(forward) => self.step_queue(forward, cx),
            _ => {
                if let Some(a) = &mut self.audio {
                    match action {
                        Toggle => a.toggle(),
                        Repeat => {
                            a.queue.cycle_repeat();
                        }
                        Shuffle => {
                            a.queue.stop_heartbeat();
                            a.queue.toggle_shuffle()
                        }
                        _ => {}
                    }
                }
            }
        }
        cx.notify();
    }
    pub(crate) fn toggle_client(&mut self, cx: &mut Context<Self>) {
        self.act(Action::Toggle, cx)
    }
    pub fn update_client(&mut self, t: f32, cx: &mut Context<Self>) {
        if let (Some(s), Some(a)) = (&mut self.shell, &mut self.audio)
            && !s.smoke
            && a.queue
                .heartbeat
                .as_ref()
                .is_some_and(|h| h.epoch != s.cloud.epoch)
        {
            a.queue.stop_heartbeat();
            s.resume.changed();
            self.refresh();
        }
        self.sync_hearts(cx);
        self.analyze_current(cx);
        self.poll_lan();
        self.mod_requests(cx);
        self.checkpoint(false);
        if let Some(a) = &mut self.audio {
            let s = self.shell.as_mut().unwrap();
            if !s.lan.guest() {
                s.observe(a);
                s.measure_listen(a);
            }
            if std::mem::take(&mut a.stall_pending) {
                if !s.resolving && !s.lan.active() {
                    self.recover_stream(false, cx);
                }
            } else if std::mem::take(&mut a.ended) {
                s.finish_listen(true);
                s.flush_meter(true, true);
                if s.lan.active() {
                    s.lan.finished();
                } else if !s.resolving {
                    self.step_queue(true, cx)
                }
            }
        }
        let s = self.shell.as_mut().unwrap();
        s.panels.publish(self.audio.as_ref(), &s.state, cx);
        if let Some(desktop) = &mut s.media {
            desktop.publish(self.audio.as_ref(), s.state.volume);
        }
        if s.sleep.is_some_and(|d| std::time::Instant::now() >= d) {
            if let Some(a) = &mut self.audio {
                if a.stalled.is_some() && s.resolving {
                    s.cancel_open();
                }
                a.engine.pause();
            }
            s.sleep = None;
            s.status = "定时播放已结束".into();
        }
        let url = self
            .audio
            .as_ref()
            .and_then(|a| a.queue.current())
            .map(|t| &t.url);
        if !s.lan.guest() && url != s.current.as_ref() {
            s.current = url.cloned();
            if let Some(url) = url {
                if let Some(track) = self
                    .audio
                    .as_ref()
                    .and_then(|a| a.queue.current())
                    .filter(|t| t.source != neri_model::TrackSource::Local)
                {
                    s.remember(track.clone());
                }
                s.state.recent.retain(|u| u != url);
                s.state.recent.insert(0, url.clone());
                s.state.recent.truncate(200);
                s.state.played_at.insert(
                    url.clone(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64,
                );
                s.state.played_at.retain(|k, _| s.state.recent.contains(k));
                s.state.remote.retain(|t| {
                    s.state.recent.contains(&t.url)
                        || s.state.listening.contains(&t.url)
                        || s.state.favorites.contains(&t.url)
                        || s.state.lists.iter().any(|(_, list)| list.contains(&t.url))
                });
                s.save();
                if matches!(s.page, Page::Recent | Page::Home) {
                    self.refresh();
                }
            }
        }
        let s = self.shell.as_ref().unwrap();
        #[cfg(all(windows, debug_assertions))]
        if live::RUN.get().is_some() {
            return self.live_step(t, cx);
        }
        if s.smoke && self.phase == 66 && s.loading && s.scan_started.elapsed().as_millis() >= 240 {
            assert!(!s.scan_progress.lock().unwrap().is_empty());
            gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
            self.act(Action::CancelScan, cx);
            self.phase = 67;
            return;
        }
        if !s.smoke || s.loading {
            return;
        }
        if let Ok(role) = std::env::var("NERI_LAN_ROLE") {
            return self.verify_lan(&role, cx);
        }
        use self::Action::*;
        match self.phase {
            0 if std::env::var_os("NERI_STALL_PORT").is_some() => {
                let mut tracks = s.tracks[..2].to_vec();
                tracks[0].source = neri_model::TrackSource::Netease;
                tracks[0].id = "1234".into();
                tracks[0].url = "netease:1234".into();
                tracks[0].duration_ms = 120000;
                self.play_set(tracks, 0, false, cx);
                self.phase = 110;
            }
            110 if !s.resolving => {
                let a = self.audio.as_ref().expect("test stream failed to load");
                assert_eq!(a.queue.current_index, Some(0));
                assert!(a.engine.is_playing, "{}", s.status);
                if a.recovered
                    .is_some_and(|at| at.elapsed() >= Duration::from_millis(500))
                {
                    assert!(a.engine.position_ms() > 2000);
                    assert_eq!(a.queue.tracks.len(), 2);
                    println!(
                        "PASS renewed stream after premature EOF, same queue, resumed at {} ms",
                        a.engine.position_ms()
                    );
                    cx.quit();
                }
            }
            0 => {
                assert!(s.visible.len() >= 2);
                s.verify_config();
                self.shell.as_mut().unwrap().cloud.verify();
                comments::verify();
                self.verify_explore(cx);
                server::verify();
                if std::env::var_os("NERI_TEST_PORT").is_some() {
                    downloads::verify();
                    together::verify();
                    import::verify(&self.shell.as_ref().unwrap().tracks);
                }
                crate::artwork::verify();
                self.verify_library(cx);
                self.act(Like(1), cx);
                self.act(Go(Page::Favorites), cx);
                assert_eq!(self.shell.as_ref().unwrap().visible.len(), 1);
                self.act(Go(Page::Library), cx);
                self.act(Play(0), cx);
                self.verify_sound(cx);
                self.phase = 1;
            }
            1 if self.audio.as_ref().is_some_and(|a| a.raw > 0.45) => {
                self.act(Next(true), cx);
                self.act(Volume(-5), cx);
                self.act(Go(Page::Queue), cx);
                assert_eq!(self.audio.as_ref().unwrap().queue.current_index, Some(1));
                self.verify_queue(cx);
                self.verify_batch(cx);
                self.verify_vocal(cx);
                let mut lines = neri_library::lyrics::parser::parse_auto(
                    "[0,3000](0,500,0)测试(900,2100,0)窗口",
                );
                lines[0].translation = Some("Test window".into());
                lines[0].roman = Some("ce shi chuang kou".into());
                panels::verify_highlight(&lines[0]);
                self.audio.as_mut().unwrap().lyrics = crate::local::Lyrics::from_lines(lines);
                matching::verify();
                timing::verify(self.audio.as_ref().unwrap());
                self.act(Panel(true), cx);
                self.act(Panel(false), cx);
                self.act(Expand, cx);
                self.phase = 2;
            }
            2 if self.audio.as_ref().is_some_and(|a| {
                a.raw > 0.7 && !a.lyrics.hits.is_empty() && a.lyrics.cursor(0, 100).is_some()
            }) =>
            {
                let lyrics = &self.audio.as_ref().unwrap().lyrics;
                let cursor = |ms| lyrics.cursor(0, ms).unwrap().0;
                assert!(
                    cursor(100) < cursor(500)
                        && cursor(500) == cursor(850)
                        && cursor(850) < cursor(1400)
                );
                assert_eq!(lyrics.hits[0].1, 0);
                let poses = gpui_renderer_wgpu::NERI_ROWS.lock().unwrap();
                assert!(poses[0][8] > poses[0][9] && poses[0][15] == 0.435);
                drop(poses);
                self.shell.as_ref().unwrap().panels.verify(cx);
                self.act(Panel(true), cx);
                self.act(Panel(false), cx);
                println!(
                    "PASS YRC timed mask, inter-word gap, separate translation and romanization, seek target"
                );
                self.act(Expand, cx);
                self.act(Go(Page::Recent), cx);
                assert_eq!(self.shell.as_ref().unwrap().visible.len(), 2);
                #[cfg(all(windows, debug_assertions))]
                if std::env::var_os("NERI_PICKER_PREVIEW").is_some() {
                    self.phase = 57;
                    cx.spawn(async move |this, cx| {
                        let (data, uid) = cx
                            .background_executor()
                            .spawn(async { live::picker_lists() })
                            .await;
                        let _ = this.update(cx, |p, cx| {
                            p.shell.as_mut().unwrap().preview_picker(data, uid, cx);
                            p.phase = 58;
                            cx.notify();
                        });
                    })
                    .detach();
                    return;
                }
                for (key, mode) in [
                    ("NERI_SEMPTY_CAPTURE", cloud::SearchPreview::Empty),
                    ("NERI_SERROR_CAPTURE", cloud::SearchPreview::NetworkError),
                    ("NERI_SSCROLL_CAPTURE", cloud::SearchPreview::Scroll),
                    ("NERI_EXPLOREMOTION_CAPTURE", cloud::SearchPreview::Motion),
                ] {
                    if std::env::var_os(key).is_some() {
                        self.shell.as_mut().unwrap().preview_search(mode, cx);
                        self.phase = 89;
                        return;
                    }
                }
                if std::env::var_os("NERI_SCANWATCH_CAPTURE").is_some() {
                    self.act(Go(Page::Library), cx);
                    let tmp = tempfile::tempdir().unwrap();
                    let album = tmp.path().join("album");
                    std::fs::create_dir_all(album.join("nested")).unwrap();
                    let s = self.shell.as_mut().unwrap();
                    // The discovery probe also injects a remote song outside the scan roots.
                    let local = s
                        .tracks
                        .iter()
                        .filter(|t| t.source == neri_model::TrackSource::Local)
                        .count();
                    assert_eq!(local, 2);
                    s.scan_fixture = Some((tmp, local));
                    s.scan(vec![album], cx);
                    self.phase = 63;
                    return;
                }
                if std::env::var_os("NERI_EXPLORE_CAPTURE").is_some() {
                    self.act(Load(cloud::Section::Search), cx);
                    self.act(ExploreTag(1), cx);
                    self.act(ExploreTag(0), cx);
                    self.phase = 13;
                    return;
                }
                if let Some(kind) = [
                    ("NERI_ARTISTS_CAPTURE", cloud::Section::FindArtists),
                    ("NERI_TRACKS_CAPTURE", cloud::Section::Search),
                ]
                .into_iter()
                .find_map(|(key, kind)| std::env::var_os(key).map(|_| kind))
                {
                    self.shell.as_mut().unwrap().cloud.query = "海边".into();
                    self.act(Load(kind), cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_PLAYLIST_PREVIEW").is_some() {
                    self.act(Go(Page::Netease), cx);
                    let image = self
                        .shell
                        .as_ref()
                        .unwrap()
                        .tracks
                        .iter()
                        .filter(|t| t.source == neri_model::TrackSource::Local)
                        .find_map(|t| crate::artwork::local(t.cover_url.as_deref()))
                        .map(|c| c.image);
                    self.shell.as_mut().unwrap().cloud.preview_playlist(image);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_UP_CAPTURE").is_some() {
                    self.act(Go(Page::Explore), cx);
                    self.verify_creator_tabs(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_CREATOR_CAPTURE").is_some() {
                    self.act(Go(Page::Explore), cx);
                    self.shell.as_mut().unwrap().explore.query = "周杰伦".into();
                    self.act(SearchVideo(explore::Provider::Artist, false), cx);
                    self.phase = 25;
                    return;
                }
                if std::env::var_os("NERI_MUSICIAN_CAPTURE").is_some() {
                    self.act(Load(cloud::Section::Artist(6452)), cx);
                    self.phase = 21;
                    return;
                }
                if std::env::var_os("NERI_LOCAL_DETAIL_CAPTURE").is_some() {
                    self.verify_playlists(cx);
                    self.act(Select(1), cx);
                    self.act(Edit(input::Kind::PlaylistFilter), cx);
                    let s = self.shell.as_mut().unwrap();
                    s.field.value = s.tracks[s.visible[1]].title.clone();
                    assert!(s.local_matches().unwrap().contains(&1));
                    s.field.value = "__missing_track__".into();
                    assert!(s.local_matches().unwrap().is_empty());
                    self.act(Cancel, cx);
                    self.act(Play(1), cx);
                    let q = &self.audio.as_ref().unwrap().queue;
                    assert_eq!(q.current_index, Some(1));
                    assert_eq!(q.tracks.len(), self.shell.as_ref().unwrap().visible.len());
                    println!(
                        "PASS local detail filter, clear and play second track in original queue"
                    );
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_ROUTE_CAPTURE").is_some() {
                    self.verify_route(cx);
                    self.phase = 13;
                    return;
                }
                if let Ok(port) = std::env::var("NERI_SYNC_CAPTURE") {
                    self.verify_sync_ui(port.parse().unwrap(), cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_MOD_CAPTURE").is_some() {
                    self.act(Preferences(settings::Tab::Mods), cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_DEBUG_CAPTURE").is_some() {
                    self.verify_system(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_LOOK_CAPTURE").is_some() {
                    self.verify_appearance(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_KEYS_CAPTURE").is_some() {
                    self.verify_keys(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_LAYOUT_CAPTURE").is_some() {
                    self.verify_layout(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_HOT_CAPTURE").is_some()
                    || std::env::var_os("NERI_LEVEL_CAPTURE").is_some()
                {
                    self.verify_hot(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_PLAYERCOMMENTS_CAPTURE").is_some()
                    || std::env::var_os("NERI_TRACKFLOW_CAPTURE").is_some()
                    || std::env::var_os("NERI_MIXER_CAPTURE").is_some()
                {
                    self.act(Go(Page::Library), cx);
                    if std::env::var_os("NERI_TRACKFLOW_CAPTURE").is_some() {
                        self.act(Play(0), cx);
                    }
                    self.act(Expand, cx);
                    self.phase = 94;
                    return;
                }
                if std::env::var_os("NERI_SHUFFLEMOTION_CAPTURE").is_some() {
                    self.act(Go(Page::Library), cx);
                    self.shell.as_mut().unwrap().shuffle_probe = Some(Default::default());
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_QUEUEPANEL_CAPTURE").is_some()
                    || std::env::var_os("NERI_HEARTBEAT_CAPTURE").is_some()
                {
                    self.act(Go(Page::Library), cx);
                    self.act(ToggleQueue, cx);
                    assert!(self.shell.as_ref().unwrap().queue_panel.is_open());
                    self.verify_queue_panel(cx);
                    self.phase = 93;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(460))
                            .await;
                        let _ = this.update(cx, |p, cx| {
                            let s = p.shell.as_ref().unwrap();
                            assert!(s.page == Page::Library && s.queue_panel.is_open());
                            println!("PASS queue opens above library without changing route");
                            if std::env::var_os("NERI_HEARTBEAT_CAPTURE").is_some() {
                                p.verify_heartbeat();
                            }
                            p.phase = 13;
                            cx.notify();
                        });
                    })
                    .detach();
                    return;
                }
                if std::env::var_os("NERI_FINDSETTING_CAPTURE").is_some() {
                    self.act(Preferences(settings::Tab::General), cx);
                    self.phase = 90;
                    return;
                }
                for (tab, _, _, _) in settings::TABS {
                    let key = format!("NERI_TAB{tab:?}_CAPTURE").to_ascii_uppercase();
                    if std::env::var_os(key).is_some() {
                        println!("PASS opening settings tab {tab:?}");
                        self.act(Preferences(tab), cx);
                        if tab == settings::Tab::Effects {
                            self.verify_effects(cx);
                        }
                        if tab == settings::Tab::Mods {
                            self.phase = 96;
                            return;
                        }
                        if tab == settings::Tab::Keys {
                            self.verify_keys(cx);
                        }
                        if tab == settings::Tab::Storage {
                            storage::verify_relocation().unwrap();
                            for (mb, expected) in
                                [(1, 256), (1800, 1792), (600000, 524288), (4096, 4096)]
                            {
                                self.act(Preference(preferences::Edit::Limit(mb)), cx);
                                assert_eq!(
                                    self.shell.as_ref().unwrap().state.prefs.limit,
                                    expected
                                );
                            }
                            println!(
                                "PASS cache limit minimum, rounding, maximum and 4 GB selection"
                            );
                        }
                        if tab == settings::Tab::About {
                            for expanded in [true, false, true] {
                                self.act(System(diagnostics::Op::Tap), cx);
                                assert_eq!(
                                    self.shell.as_ref().unwrap().diagnostics.expanded,
                                    expanded
                                );
                            }
                            println!("PASS about build details open, close and reopen");
                        }
                        self.phase = 13;
                        return;
                    }
                }
                if std::env::var_os("NERI_COVERSETTINGS_CAPTURE").is_some() {
                    self.act(Preferences(settings::Tab::Player), cx);
                    if !self.shell.as_ref().unwrap().state.prefs.cover_blur {
                        self.act(Preference(preferences::Edit::CoverBlur), cx);
                    }
                    self.act(Dynamic, cx);
                    assert!(!self.shell.as_ref().unwrap().state.prefs.cover_blur);
                    self.act(Preference(preferences::Edit::CoverBlur), cx);
                    self.act(
                        Look(appearance::Change::Value(
                            appearance::Range::CoverRadius,
                            42,
                        )),
                        cx,
                    );
                    self.act(
                        Look(appearance::Change::Value(appearance::Range::CoverDim, 38)),
                        cx,
                    );
                    let state = &self.shell.as_ref().unwrap().state;
                    assert!(state.prefs.cover_blur && !state.dynamic);
                    assert_eq!((state.prefs.cover_radius, state.prefs.cover_dim), (42, 40));
                    println!("PASS mutually exclusive backgrounds, 126px blur and 40% dim");
                    settings::COVER_MOTION.with(|p| p.set(Some((-1., false, false))));
                    self.phase = 60;
                    return;
                }
                if std::env::var_os("NERI_SETTINGS_CAPTURE").is_some()
                    && std::env::var_os("NERI_INTL_CAPTURE").is_none()
                {
                    self.act(Preferences(settings::Tab::Lyrics), cx);
                    self.phase = 33;
                    return;
                }
                if std::env::var_os("NERI_STATS_CAPTURE").is_some() {
                    self.act(Go(Page::Stats), cx);
                    self.shell.as_mut().unwrap().cloud.verify_stats();
                    self.phase = 13;
                    return;
                }
                if self.start_row_motion_capture(cx) {
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_DOWNLOAD_CAPTURE").is_some() {
                    self.verify_download_view(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_RECENT_CAPTURE").is_some() {
                    self.verify_recent(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_INTL_CAPTURE").is_some() {
                    self.act(Preferences(settings::Tab::Home), cx);
                    self.act(Home(home::Op::International), cx);
                    self.act(Home(home::Op::Expand("feed")), cx);
                    self.act(Home(home::Op::Move("international", 2, 1)), cx);
                    self.act(Home(home::Op::Move("feed", 2, 1)), cx);
                    self.phase = 53;
                    return;
                }
                if std::env::var_os("NERI_MEDIA_CAPTURE").is_some() {
                    let online = std::env::var_os("NERI_HOME_ONLINE").is_some();
                    self.shell.as_mut().unwrap().verify_home_media(online);
                    self.act(Go(Page::Home), cx);
                    if !online {
                        self.act(Home(home::Op::Song(17, 1)), cx);
                        assert_eq!(self.audio.as_ref().unwrap().queue.current_index, Some(1));
                        println!("PASS local shelf queue playback");
                    }
                    self.phase = if online { 51 } else { 10 };
                    return;
                }
                if std::env::var_os("NERI_HOME_CAPTURE").is_some() {
                    self.act(Go(Page::Home), cx);
                    self.phase = 10;
                    return;
                }
                // Let the recent page mount before issuing a second navigation.
                self.phase = 56;
            }
            56 if s.page == Page::Recent && s.sheet.progress == 0. && s.motion.settled() => {
                println!("PASS recent mounted after player collapse");
                self.shell.as_mut().unwrap().motion.navigate(Page::Library);
                self.phase = 15;
                cx.notify();
            }
            15 if s.page == Page::Library && s.motion.settled() => {
                println!("PASS sidebar recent -> library, exit and entry settled");
                self.act(Catalog(library::Op::Artists(true)), cx);
                let s = self.shell.as_ref().unwrap();
                let count = s.catalog.artist_count();
                assert!(count > 0);
                let songs = s.catalog.artist_tracks(0).to_owned();
                self.act(Catalog(library::Op::OpenArtist(0)), cx);
                assert_eq!(self.shell.as_ref().unwrap().visible, songs);
                self.act(Catalog(library::Op::All), cx);
                self.act(Edit(input::Kind::Local), cx);
                self.shell.as_mut().unwrap().field.value = "nonexistent-artist-998".into();
                self.refresh();
                assert_eq!(self.shell.as_ref().unwrap().catalog.artist_count(), 0);
                self.act(Cancel, cx);
                self.act(Catalog(library::Op::ArtistSort(0)), cx);
                assert_eq!(self.shell.as_ref().unwrap().catalog.artist_count(), count);
                println!(
                    "PASS local artist grid -> filtered tracks -> back, empty search, clear and count sort"
                );
                if std::env::var_os("NERI_ARTIST_CAPTURE").is_none() {
                    self.act(Catalog(library::Op::Artists(false)), cx);
                }
                if std::env::var_os("NERI_LIST_CAPTURE").is_some() {
                    self.verify_playlists(cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_YT_LIBRARY_CAPTURE").is_some() {
                    self.act(Go(Page::YoutubeLibrary), cx);
                    self.act(Music(explore::music::Op::Sync), cx);
                    self.phase = 17;
                    return;
                }
                if std::env::var_os("NERI_BILI_LIBRARY_CAPTURE").is_some() {
                    self.shell.as_mut().unwrap().explore.library_fixture();
                    self.act(Go(Page::Collections), cx);
                    self.phase = 13;
                    return;
                }
                if std::env::var_os("NERI_VIDEO_CAPTURE").is_some() {
                    self.act(VideoTab(explore::Provider::Music), cx);
                    self.act(Edit(input::Kind::Explore), cx);
                    self.shell.as_mut().unwrap().field.value = " 周杰伦 ".into();
                    self.act(VideoTab(explore::Provider::Youtube), cx);
                    self.phase = 14;
                    return;
                }
                self.phase = 13;
            }
            25 if s.explore.has_links() => {
                self.act(ExploreOpen(0), cx);
                self.phase = 26;
            }
            26 if !s.explore.rows.is_empty() && s.motion.settled() && s.cloud.covers_ready() => {
                use explore::creator::Op;
                assert!(s.explore.detail_page());
                let urls = s
                    .explore
                    .rows
                    .iter()
                    .map(|t| t.url.clone())
                    .collect::<Vec<_>>();
                self.act(Edit(input::Kind::PlaylistFilter), cx);
                let s = self.shell.as_mut().unwrap();
                s.field.value = s.explore.rows[0].title.clone();
                assert!(s.local_matches().unwrap().contains(&0));
                self.act(Cancel, cx);
                self.act(Creator(Op::Save), cx);
                let s = self.shell.as_mut().unwrap();
                let disk: State =
                    serde_json::from_slice(&serde_json::to_vec(&s.state).unwrap()).unwrap();
                assert_eq!(disk.saved_playlists.len(), 1);
                s.state.saved_playlists = disk.saved_playlists;
                println!(
                    "PASS YouTube artist detail, filter and snapshot serialization: {} tracks",
                    urls.len()
                );
                self.verify_follow(cx);
                self.verify_sections(cx);
                if std::env::var_os("NERI_SECTION_CAPTURE").is_some() {
                    self.phase = 28;
                    return;
                }
                if std::env::var_os("NERI_CREATOR_MORE").is_some() {
                    self.act(Creator(Op::More), cx);
                    self.phase = 27;
                    return;
                }
                if std::env::var_os("NERI_SAVED_CAPTURE").is_some() {
                    self.act(ExploreBack, cx);
                    assert!(self.shell.as_ref().unwrap().explore.has_links());
                    self.act(Go(Page::Favorites), cx);
                    self.act(Creator(Op::Open(0)), cx);
                    let s = self.shell.as_ref().unwrap();
                    assert_eq!(
                        s.explore
                            .rows
                            .iter()
                            .map(|t| t.url.clone())
                            .collect::<Vec<_>>(),
                        urls
                    );
                    println!(
                        "PASS back to artist search -> favorites -> offline snapshot preserved order"
                    );
                }
                self.phase = 13;
            }
            28 if s.motion.settled() && s.cloud.covers_ready() => {
                self.phase = 13;
            }
            27 if s.explore.rows.len() > s.state.saved_playlists[0].len() => {
                let ids = s
                    .explore
                    .rows
                    .iter()
                    .map(|t| &t.url)
                    .collect::<HashSet<_>>();
                assert_eq!(ids.len(), s.explore.rows.len());
                println!("PASS YouTube expanded section: {} unique tracks", ids.len());
                self.phase = 13;
            }
            17 if s.music.auth.is_some() && s.motion.settled() && s.cloud.covers_ready() => {
                s.music.verify_cards();
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 18;
            }
            18 if gpui_renderer_wgpu::FRAME.get().is_some() => {
                self.act(Music(explore::music::Op::Open(1)), cx);
                self.phase = 19;
            }
            19 if s.explore.rows.len() == 2 => {
                assert_eq!(self.item(1).unwrap().url, "youtube:track2");
                self.act(Play(1), cx);
                self.phase = 20;
            }
            20 if !s.resolving
                && self
                    .audio
                    .as_ref()
                    .is_some_and(|a| a.raw > 0.4 && a.peak > 0.) =>
            {
                let a = self.audio.as_ref().unwrap();
                assert!(a.streaming());
                assert_eq!(a.queue.current().unwrap().url, "youtube:track2");
                self.act(SearchBack, cx);
                assert!(self.shell.as_ref().unwrap().page == Page::YoutubeLibrary);
                self.act(Music(explore::music::Op::Disconnect), cx);
                assert!(self.shell.as_ref().unwrap().music.auth.is_none());
                println!(
                    "PASS YouTube library detail -> second track loopback PCM -> back -> disconnect"
                );
                self.phase = 3;
            }
            14 if !s.explore.rows.is_empty() && s.motion.settled() && s.cloud.covers_ready() => {
                assert!(s.explore.provider.youtube());
                assert_eq!(s.explore.query, "周杰伦");
                assert_eq!(s.state.search_history[0], "周杰伦");
                println!(
                    "PASS Bili draft -> YouTube Music: {} songs",
                    s.explore.rows.len()
                );
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            90 if s.motion.settled() && s.settings.settled() => {
                self.act(Edit(input::Kind::Settings), cx);
                self.shell.as_mut().unwrap().field.value = "位深".into();
                self.phase = 91;
                cx.notify();
            }
            91 if s.settings.search_ready() => {
                self.act(Submit, cx);
                let s = self.shell.as_ref().unwrap();
                assert_eq!(s.settings.tab, settings::Tab::Player);
                assert!(s.field.value.is_empty());
                self.phase = 92;
            }
            92 if s.settings.settled() && s.settings.search_visible() => {
                println!(
                    "PASS settings search cleared, bit depth scrolled into view and highlighted"
                );
                self.phase = 13;
            }
            33 if s.motion.settled() => {
                assert!(settings::results("歌词 字号").next().unwrap().0 == settings::Tab::Lyrics);
                assert!(settings::results("webDAV").next().unwrap().0 == settings::Tab::Backup);
                assert!(settings::results("*no-result*").next().is_none());
                self.act(Edit(input::Kind::Settings), cx);
                self.shell.as_mut().unwrap().field.value = "黑胶".into();
                self.act(Submit, cx);
                assert!(self.shell.as_ref().unwrap().settings.tab == settings::Tab::Player);
                println!("PASS settings multi-term, case folding, no results and enter to player");
                for part in [
                    settings::Element::Info(3),
                    settings::Element::Dock,
                    settings::Element::Badge,
                    settings::Element::Title,
                ] {
                    self.act(PlayerElement(part), cx);
                }
                let saved: State = serde_json::from_slice(
                    &serde_json::to_vec(&self.shell.as_ref().unwrap().state).unwrap(),
                )
                .unwrap();
                assert!(!saved.player_ui.dock && !saved.player_ui.title && !saved.player_ui.badge);
                let info = saved.player_ui.description(self.audio.as_ref().unwrap());
                assert!(info.contains("kHz"), "missing decoder sample rate: {info}");
                println!("PASS decoder audio info and persisted sample rate: {info}");
                self.act(Expand, cx);
                self.expanded_controls(100. - 72., 391.5, 1100., 100., 0., 1.5, cx);
                assert!(self.shell.as_ref().unwrap().expanded);
                self.act(PlayerElement(settings::Element::Dock), cx);
                self.expanded_controls(100. + 72., 391.5, 1100., 100., 0., 1.5, cx);
                assert!(
                    self.shell.as_ref().unwrap().settings.tab == settings::Tab::Audio
                        && !self.shell.as_ref().unwrap().expanded
                );
                println!(
                    "PASS playback visibility roundtrip, hidden dock ignores clicks, visible tune opens audio"
                );
                self.act(Preferences(settings::Tab::Player), cx);
                self.phase = 34;
            }
            114 if self.audio.as_ref().is_some_and(|a| a.raw > 0.28) => {
                let a = self.audio.as_ref().unwrap();
                assert!(a.cover.is_some() && a.cover_request.is_some());
                self.act(Next(false), cx);
                self.act(Next(true), cx);
                self.phase = 113;
            }
            113 if self.audio.as_ref().is_some_and(|a| a.raw > 0.32) => {
                let a = self.audio.as_ref().unwrap();
                assert!(a.cover.is_some() && a.cover_request.is_some());
                println!("PASS delayed cover retained image and palette while waiting");
                self.phase = 111;
            }
            111 if self.controls.flow.finished(true) => {
                println!(
                    "PASS next cover and metadata crossfade: {} intermediate frames",
                    self.controls.flow.samples
                );
                self.act(Next(false), cx);
                self.phase = 112;
            }
            112 if self.controls.flow.finished(false) => {
                println!(
                    "PASS previous cover and metadata crossfade: {} intermediate frames",
                    self.controls.flow.samples
                );
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            94 if s.sheet.progress == 1. && !s.cover_flying() => {
                if std::env::var_os("NERI_TRACKFLOW_CAPTURE").is_some() {
                    let a = self.audio.as_mut().unwrap();
                    assert!(a.cover.is_some());
                    a.queue.list.tracks[1].cover_url =
                        Some("https://fixture.music.126.net/delayed.png".into());
                    self.act(Next(true), cx);
                    self.phase = 114;
                    return;
                }
                if std::env::var_os("NERI_MIXER_CAPTURE").is_some() {
                    self.act(More, cx);
                    self.act(Subpage(sheet::View::Karaoke), cx);
                    self.act(Vocal(karaoke::Op::Level(true, 95)), cx);
                    self.act(Vocal(karaoke::Op::Level(false, 65)), cx);
                    self.phase = 44;
                    return;
                }
                self.shell.as_mut().unwrap().player_comments.preview();
                self.phase = 95;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(550))
                        .await;
                    let _ = this.update(cx, |p, cx| {
                        let s = p.shell.as_ref().unwrap();
                        assert!(
                            s.expanded
                                && s.page == Page::Library
                                && s.player_comments.open()
                                && !s.comments.open()
                        );
                        println!(
                            "PASS player comments overlay preserves expanded player and library"
                        );
                        gpui_renderer_wgpu::CAPTURE
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        p.phase = 3;
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
            34 if s.settings.settled() => {
                if s.sheet.progress > 0. {
                    return;
                }
                if std::env::var_os("NERI_PLAYER_CAPTURE").is_some() {
                    self.act(PlayerElement(settings::Element::Disc(true)), cx);
                    self.act(Expand, cx);
                    self.phase = 35;
                } else {
                    if std::env::var_os("NERI_PREF_SEARCH").is_some() {
                        self.act(Edit(input::Kind::Settings), cx);
                        self.shell.as_mut().unwrap().field =
                            input::Field::new(input::Kind::Settings, "歌词".into());
                    }
                    self.phase = 13;
                }
            }
            35 if s.sheet.progress > 0.32 && s.sheet.progress < 1. && s.sheet.flying() => {
                println!(
                    "PASS independent cover in flight at {:.2}",
                    s.sheet.progress
                );
                if std::env::var_os("NERI_FLIGHT_CAPTURE").is_some() {
                    gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                self.phase = 41;
            }
            41 if s.sheet.progress == 1. => {
                assert!(s.expanded);
                assert!(gpui_renderer_wgpu::DISC.lock().unwrap().is_some());
                self.expanded_controls(1053., 87., 1100., 100., 0., 1.5, cx);
                assert!(self.shell.as_ref().unwrap().sheet.open);
                self.act(Offset(100), cx);
                self.act(LyricSize(2), cx);
                let s = self.shell.as_ref().unwrap();
                assert_eq!(s.state.offset, 100);
                assert_eq!(s.state.lyric_size, 42);
                self.phase = 36;
            }
            36 if s.sheet.settled() => {
                assert!(s.sheet.open && s.expanded);
                println!("PASS slide in, disc, more hit target and live lyric offset/size");
                self.act(Subpage(sheet::View::Timing), cx);
                self.act(Timing(true, 100), cx);
                self.phase = 42;
            }
            42 if s.sheet.settled() => {
                assert!(s.sheet.view == sheet::View::Timing);
                let a = self.audio.as_ref().unwrap();
                assert_eq!(s.state.timing.song(a), s.state.timing.base(a) + 100);
                self.act(Timing(true, 0), cx);
                self.act(Subpage(sheet::View::Typography), cx);
                self.act(LyricSpacing(5), cx);
                self.phase = 43;
            }
            43 if s.sheet.settled() => {
                assert_eq!(s.state.lyric_spacing, 90);
                self.act(LyricSpacing(0), cx);
                self.act(Subpage(sheet::View::Karaoke), cx);
                self.act(Vocal(karaoke::Op::Level(true, 95)), cx);
                self.act(Vocal(karaoke::Op::Level(false, 65)), cx);
                self.phase = 44;
            }
            44 if s.sheet.settled() => {
                assert_eq!(s.state.karaoke.vocals, 95);
                assert_eq!(s.state.karaoke.backing, 65);
                if std::env::var_os("NERI_MIXER_CAPTURE").is_some() {
                    assert!(s.expanded && s.sheet.open && s.sheet.view == sheet::View::Karaoke);
                    println!("PASS expanded karaoke mixer at 95/65");
                    gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.phase = 3;
                    cx.notify();
                    return;
                }
                self.act(Vocal(karaoke::Op::Mix(100, 100)), cx);
                self.act(Subpage(sheet::View::Detail), cx);
                self.phase = 45;
            }
            45 if s.sheet.settled() => {
                assert!(s.sheet.view == sheet::View::Detail);
                self.act(Subpage(sheet::View::Effects), cx);
                self.act(Band(3, 100), cx);
                self.phase = 46;
            }
            46 if s.sheet.settled() => {
                assert!(s.sheet.open && s.expanded && s.sheet.view == sheet::View::Effects);
                assert_eq!(s.state.bands[3], 100);
                println!("PASS timing, typography, vocal mix, source detail and live EQ subpages");
                if std::env::var_os("NERI_EDITOR_CAPTURE").is_some() {
                    self.verify_editor(cx);
                    self.phase = 47;
                    return;
                }
                if std::env::var_os("NERI_FLIGHT_CAPTURE").is_none() {
                    gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                self.phase = 37;
            }
            47 if s.sheet.settled() => {
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 37;
            }
            37 if gpui_renderer_wgpu::FRAME.get().is_some() => {
                self.act(Band(3, -100), cx);
                self.act(Subpage(sheet::View::Main), cx);
                self.act(More, cx);
                self.act(Expand, cx);
                self.phase = 38;
            }
            38 if s.sheet.progress > 0. && s.sheet.progress < 1. => {
                assert!(s.sheet.flying());
                self.act(Expand, cx);
                self.phase = 39;
            }
            39 if s.sheet.progress == 1. => {
                assert!(s.expanded && !s.sheet.open);
                self.act(Expand, cx);
                self.phase = 40;
            }
            40 if s.sheet.progress == 0. => {
                assert!(!s.expanded);
                println!("PASS slide out, reverse mid-flight, reopen and collapse");
                self.phase = 3;
            }
            50 if s.layout_dropped() && s.settings.layout.reset_open => {
                if std::env::var_os("NERI_HOME_CAPTURE").is_some() {
                    self.act(Go(Page::Home), cx);
                    self.phase = 10;
                } else {
                    self.phase = 13;
                }
            }
            #[cfg(all(windows, debug_assertions))]
            58 => {
                if s.picker_ready() {
                    self.shell.as_mut().unwrap().open_preview_picker();
                    self.phase = 59;
                }
                cx.notify();
            }
            #[cfg(all(windows, debug_assertions))]
            59 => {
                if s.picker
                    .as_ref()
                    .is_some_and(|p| p.opened.elapsed().as_millis() >= 350)
                    && s.picker_ready()
                {
                    self.phase = 13;
                }
                cx.notify();
            }
            89 if s.search_preview_ready(cx) => {
                println!("PASS NetEase search preview");
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            63 => {
                let (tmp, count) = s.scan_fixture.as_ref().unwrap();
                assert_eq!(s.tracks.len(), *count);
                std::fs::write(
                    tmp.path().join("album/nested/new.aac"),
                    include_bytes!(
                        "../../../src-tauri/crates/neri-playback/src/fixtures/hls-silence.aac"
                    ),
                )
                .unwrap();
                self.phase = 64;
            }
            64 if s.tracks.len() == s.scan_fixture.as_ref().unwrap().1 + 1 => {
                assert!(
                    s.tracks
                        .iter()
                        .any(|t| std::path::Path::new(&t.url).ends_with("nested/new.aac"))
                );
                println!("PASS nested audio appeared automatically without a manual scan");
                let bulk = s.scan_fixture.as_ref().unwrap().0.path().join("bulk");
                self.phase = 65;
                cx.spawn(async move |this, cx| {
                    let bulk = cx.background_executor().spawn(async move {
                        std::fs::create_dir(&bulk).unwrap();
                        let silent = include_bytes!(
                            "../../../src-tauri/crates/neri-playback/src/fixtures/hls-silence.aac"
                        );
                        for i in 0..1200 {
                            std::fs::write(bulk.join(format!("{i}.aac")), silent).unwrap();
                        }
                        bulk
                    }).await;
                    let _ = this.update(cx, |p, cx| {
                        p.shell.as_mut().unwrap().scan(vec![bulk], cx);
                        p.phase = 66;
                    });
                })
                .detach();
            }
            66 => panic!("scan ended before cancellation"),
            67 => {
                let (tmp, count) = s.scan_fixture.as_ref().unwrap();
                assert_eq!(s.tracks.len(), *count + 1);
                assert_eq!(s.status, "已取消扫描");
                assert!(tmp.path().join("bulk/1199.aac").exists());
                println!("PASS active scan cancelled, previous library and fixture files retained");
                self.phase = 3;
                cx.notify();
            }
            60..=62 if s.motion.settled() && s.settings.settled() => {
                let (height, opened, closed) = settings::COVER_MOTION.with(|p| p.get().unwrap());
                if self.phase == 62 && height == 1. {
                    assert!(opened && closed);
                    println!(
                        "PASS cover settings reveal and collapse intermediate height and opacity"
                    );
                    self.phase = 13;
                } else if (self.phase == 60 && height == 1.) || (self.phase == 61 && height == 0.) {
                    self.act(Preference(preferences::Edit::CoverBlur), cx);
                    self.phase += 1;
                }
                cx.notify();
            }
            96 if s.mods.management_ready() => {
                self.verify_mod_settings(cx);
                self.phase = 13;
                cx.notify();
            }
            13 if s.motion.settled()
                && !s.expanded
                && s.sheet.progress == 0.
                && (s.page != Page::Settings || s.settings.settled()) =>
            {
                if !s.row_motion_ready()
                    || s.shuffle_probe.as_ref().is_some_and(|p| !p.ready())
                    || !s.queue_panel.heartbeat_ready()
                    || (std::env::var_os("NERI_TABMODS_CAPTURE").is_some()
                        && !s.mods.management_ready())
                {
                    cx.notify();
                    return;
                }
                if [
                    "NERI_EXPLORE_CAPTURE",
                    "NERI_ARTISTS_CAPTURE",
                    "NERI_TRACKS_CAPTURE",
                ]
                .iter()
                .any(|key| std::env::var_os(key).is_some())
                    && !s.cloud.discovery_ready()
                {
                    cx.notify();
                    return;
                }
                if std::env::var_os("NERI_SYNC_CAPTURE").is_some() && !s.sync_ready() {
                    cx.notify();
                    return;
                }
                if std::env::var_os("NERI_MOD_CAPTURE").is_some() && !self.mod_ready(cx) {
                    cx.notify();
                    return;
                }
                if std::env::var_os("NERI_DEBUG_CAPTURE").is_some() && !self.system_ready(cx) {
                    cx.notify();
                    return;
                }
                if std::env::var_os("NERI_LOOK_CAPTURE").is_some()
                    && !self.shell.as_mut().unwrap().appearance_ready()
                {
                    cx.notify();
                    return;
                }
                let s = self.shell.as_ref().unwrap();
                if std::env::var_os("NERI_KEYS_CAPTURE").is_some() && !s.keys_verified() {
                    self.shell.as_mut().unwrap().recorder.probe = true;
                    cx.notify();
                    return;
                }
                if std::env::var_os("NERI_LAYOUT_CAPTURE").is_some() && !s.layout_dropped() {
                    self.phase = 50;
                    self.shell.as_mut().unwrap().state.layout_probe = true;
                    cx.notify();
                    return;
                }
                if s.page == Page::Explore && std::env::var_os("NERI_MENU_CAPTURE").is_some() {
                    self.phase = 32;
                    return;
                }
                if s.page == Page::Lists && std::env::var_os("NERI_MENU_CAPTURE").is_some() {
                    self.phase = 31;
                    return;
                }
                if s.page == Page::Lists && std::env::var_os("NERI_DRAG_TEST").is_some() {
                    self.phase = 16;
                    return;
                }
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            32 if gpui_renderer_wgpu::FRAME.get().is_some() && s.menu.is_none() => {
                assert!(s.explore.other_tab());
                println!("PASS collection menu Escape preserves creator tab");
                self.phase = 3;
            }
            31 if gpui_renderer_wgpu::FRAME.get().is_some() && s.menu.is_none() => {
                let q = &self.audio.as_ref().unwrap().queue;
                assert_eq!(q.current_index, Some(1));
                assert_eq!(q.tracks.len(), s.visible.len() + 1);
                assert_eq!(q.tracks[2].url, s.tracks[s.visible[0]].url);
                println!(
                    "PASS right click -> play next, current index retained and insertion verified"
                );
                self.phase = 3;
            }
            16 if !cx.has_active_drag() && gpui_renderer_wgpu::FRAME.get().is_some() => {
                let dir = std::env::var_os("NERI_DRAG_TEST").unwrap();
                let saved: State = serde_json::from_slice(
                    &std::fs::read(PathBuf::from(dir).join("drag-fixture.json")).unwrap(),
                )
                .unwrap();
                assert_eq!(saved.lists, s.state.lists);
                assert_eq!(
                    saved.lists.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(),
                    ["清晨漫步", "深夜电台", "公路旅行"]
                );
                println!("PASS pointer drop 0 -> 2 and client state disk reload");
                self.phase = 3;
            }
            53 if s.motion.settled()
                && s.settings.settled()
                && !s.expanded
                && s.sheet.progress == 0. =>
            {
                self.shell.as_mut().unwrap().state.layout_probe = true;
                self.phase = 54;
            }
            54 if s.state.home_hidden.iter().any(|k| k == "album") => {
                assert!(!s.state.home_order.contains_key("feed"));
                assert_eq!(s.state.home_order["international"][1], "feed");
                self.shell.as_mut().unwrap().state.layout_probe = false;
                if std::env::var_os("NERI_SETTINGS_CAPTURE").is_some() {
                    self.phase = 13
                } else {
                    self.act(Go(Page::Home), cx);
                    self.phase = if std::env::var_os("NERI_INTL_MORE").is_some() {
                        55
                    } else {
                        10
                    }
                }
            }
            55 if s.home.ready() => {
                s.check_international();
                self.act(Home(home::Op::MoreYoutube), cx);
                self.phase = 10;
            }
            51 if s.home.ready() => {
                self.shell.as_mut().unwrap().verify_rank(false);
                self.phase = 52;
            }
            52 if s.original_loaded() && s.home.ready() => {
                self.shell.as_mut().unwrap().verify_rank(true);
                self.phase = 10;
            }
            10 if s.home.ready() && !s.expanded && s.sheet.progress == 0. && s.motion.settled() => {
                if let Ok(id) = std::env::var("NERI_FULL_CAPTURE") {
                    self.phase = 77;
                    self.act(Home(home::Op::Full(id.parse().unwrap())), cx);
                    return;
                }
                assert_eq!(s.page as u8, Page::Home as u8);
                if std::env::var_os("NERI_INTL_CAPTURE").is_some() {
                    s.check_international()
                }
                if std::env::var_os("NERI_SEARCH_CAPTURE").is_some() {
                    self.act(Edit(input::Kind::Cloud), cx);
                    self.shell.as_mut().unwrap().field.value = " 周杰伦 ".into();
                    self.act(Submit, cx);
                    self.phase = 12;
                    return;
                }
                if std::env::var_os("NERI_DETAIL_CAPTURE").is_some() {
                    self.act(Load(cloud::Section::Playlist(19723756)), cx);
                    self.phase = 11;
                    return;
                }
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            77 if s.home.full.as_ref().is_some_and(|f| f.check()) => {
                self.act(Edit(input::Kind::PlaylistFilter), cx);
                self.shell.as_mut().unwrap().field.value = "____not_a_real_song".into();
                self.refresh();
                assert!(self.shell.as_ref().unwrap().visible.is_empty());
                self.act(Cancel, cx);
                self.refresh();
                assert!(!self.shell.as_ref().unwrap().visible.is_empty());
                println!("PASS full list filter and restore");
                self.phase = 78;
            }
            78 => {
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            21 if s.motion.settled() && s.cloud.check_detail() => {
                if std::env::var_os("NERI_ALBUM_CAPTURE").is_some() {
                    self.act(Load(cloud::Section::ArtistAlbums(6452)), cx);
                    self.phase = 22;
                } else {
                    self.phase = 13;
                }
            }
            22 if s.motion.settled()
                && let Some(album) = s.cloud.test_album() =>
            {
                self.act(Load(album), cx);
                self.phase = 23;
            }
            23 if s.motion.settled() && s.cloud.check_detail() => {
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 24;
            }
            24 if gpui_renderer_wgpu::FRAME.get().is_some() => {
                self.act(PlaylistBack, cx);
                assert_eq!(self.shell.as_ref().unwrap().cloud.detail_key(), 204);
                println!("PASS album back to artist albums");
                self.phase = 3;
            }
            12 if s.cloud.search_loaded() && s.motion.settled() => {
                assert_eq!(s.cloud.query, "周杰伦");
                assert_eq!(s.state.search_history[0], "周杰伦");
                println!(
                    "PASS home search -> {} NetEase songs and trimmed history",
                    s.cloud.song_count()
                );
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            11 if s.motion.settled() && s.cloud.check_detail() => {
                assert!(s.cloud.detail_origin() == Some(Page::Home));
                self.act(Edit(input::Kind::PlaylistFilter), cx);
                assert!(
                    self.shell.as_ref().unwrap().field.kind == Some(input::Kind::PlaylistFilter)
                );
                self.act(Cancel, cx);
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 3;
            }
            3 => {
                if let Some((w, h, pixels)) = gpui_renderer_wgpu::FRAME.get() {
                    image::save_buffer("client.png", pixels, *w, *h, image::ColorType::Rgba8)
                        .unwrap();
                    println!(
                        "PASS scan={} favorites={} recent={} volume={} next/expand/collapse capture={w}x{h} time={t:.2}",
                        s.tracks.len(),
                        s.state.favorites.len(),
                        s.state.recent.len(),
                        s.state.volume
                    );
                    if std::env::var_os("NERI_TEST_PORT").is_some() {
                        assert!(!s.state.sync_history);
                        if s.page == Page::Explore {
                            let history = s.state.search_history.clone();
                            self.act(ClearCloudSearch, cx);
                            self.act(VideoTab(explore::Provider::Music), cx);
                            self.act(VideoTab(explore::Provider::Youtube), cx);
                            let s = self.shell.as_ref().unwrap();
                            assert!(
                                s.explore.provider.youtube()
                                    && s.explore.show_history()
                                    && s.visible.is_empty()
                            );
                            assert_eq!(s.state.search_history, history);
                            println!(
                                "PASS empty Bili -> YouTube tab switch clears stale rows and retains shared history"
                            );
                        }
                        let s = self.shell.as_ref().unwrap();
                        if s.cloud.searching() {
                            self.act(ClearCloudSearch, cx);
                            self.act(SearchHistory(0), cx);
                            assert_eq!(self.shell.as_ref().unwrap().state.search_history.len(), 1);
                            self.act(ClearSearchHistory, cx);
                            self.act(SearchBack, cx);
                            assert!(self.shell.as_ref().unwrap().state.search_history.is_empty());
                            println!(
                                "PASS search history replay, deduplication, clearing and back"
                            );
                        }
                        if self.shell.as_ref().unwrap().cloud.playlist() {
                            self.act(PlaylistBack, cx);
                            if std::env::var_os("NERI_MUSICIAN_CAPTURE").is_some() {
                                assert!(self.shell.as_ref().unwrap().page == Page::Recent);
                                println!("PASS artist back to recent after nested navigation");
                            } else {
                                assert!(self.shell.as_ref().unwrap().page == Page::Home);
                                println!("PASS playlist back to home");
                            }
                        }
                        if std::env::var_os("NERI_ROUTE_CAPTURE").is_some() {
                            for proxy in [true, false] {
                                self.act(System(diagnostics::Op::Endpoint(proxy, "")), cx);
                            }
                            assert!(routing::direct());
                            self.act(System(diagnostics::Op::Direct), cx);
                            let opts = &self.shell.as_ref().unwrap().state.system;
                            assert!(
                                opts.proxy.is_empty() && opts.doh.is_empty() && !routing::direct()
                            );
                            println!(
                                "PASS disabling custom routes restores bypass then system networking"
                            );
                        }
                        self.act(HistorySync, cx);
                        self.shell.as_mut().unwrap().cloud.fixture();
                        self.act(PlayCloud(0), cx);
                        self.act(Logout, cx);
                        self.shell.as_mut().unwrap().cloud.fixture();
                        self.act(PlayCloud(0), cx);
                        self.act(PlayCloud(1), cx);
                        self.phase = 4;
                    } else {
                        cx.quit();
                    }
                }
            }
            4 if !s.resolving => {
                let a = self.audio.as_ref().unwrap();
                assert!(a.streaming(), "{}", s.status);
                assert_eq!(a.queue.current().unwrap().id, "43");
                if a.raw > 1.35 && a.peak > 0. {
                    if std::env::var_os("NERI_QUALITY_TEST").is_some() {
                        self.act(Toggle, cx);
                        self.act(StreamLevel(4), cx);
                        self.phase = 48;
                        return;
                    }
                    self.act(Next(false), cx);
                    self.phase = 5;
                }
            }
            48 if !s.resolving => {
                assert_eq!(s.status, "测试音源不可用");
                assert_eq!(s.state.sound.quality(), "standard");
                assert!(!self.audio.as_ref().unwrap().engine.is_playing);
                self.act(StreamLevel(3), cx);
                self.phase = 49;
            }
            49 if !s.resolving && self.audio.as_ref().unwrap().engine.position_ms() > 1100 => {
                let a = self.audio.as_ref().unwrap();
                assert_eq!(s.state.sound.quality(), "lossless");
                assert_eq!(a.queue.current().unwrap().id, "43");
                assert!(!a.engine.is_playing);
                println!(
                    "PASS quality failure kept old decoder; switched while paused at {} ms",
                    a.engine.position_ms()
                );
                self.act(Toggle, cx);
                self.act(Next(false), cx);
                self.phase = 5;
            }
            5 if !s.resolving && self.audio.as_ref().unwrap().raw > 0.5 => {
                assert_eq!(
                    self.audio.as_ref().unwrap().queue.current().unwrap().id,
                    "42"
                );
                s.verify_history();
                self.act(Go(Page::Recent), cx);
                assert_eq!(self.item(0).unwrap().id, "42");
                assert_eq!(self.item(1).unwrap().id, "43");
                self.check_follow(cx);
                self.phase = 6;
            }
            6 if !s.resolving && self.audio.as_ref().unwrap().raw > 0.4 => {
                let a = self.audio.as_ref().unwrap();
                assert_eq!(a.queue.current().unwrap().id, "43");
                assert_eq!(a.queue.current_index, Some(1));
                assert!(a.streaming() && a.engine.is_playing);
                println!("PASS room follow opened remote queue 42 -> 43, HTTP PCM playing");
                self.room_action(together::Op::Leave, cx);
                self.act(Logout, cx);
                assert!(self.audio.is_none());
                println!(
                    "PASS native cloud queue 43 -> 42, HTTP PCM, superseded selection and logout"
                );
                cx.quit()
            }
            _ => {}
        }
    }
    pub fn client_view(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Div {
        use self::Action::*;
        if let Some(page) = self.shell.as_mut().unwrap().motion.destination() {
            self.act(Go(page), cx);
        }
        let (category, fade) = self.shell.as_mut().unwrap().category_frame(win);
        if let Some(action) = category {
            self.act(action, cx);
        }
        if self.shell.as_ref().unwrap().smoke {
            if let Some(a) = &mut self.audio {
                a.tick();
            }
        }
        let s = self.shell.as_mut().unwrap();
        let width = f32::from(win.viewport_size().width);
        if s.select.as_ref().is_some_and(select::Menu::finished) {
            s.select = None;
        }
        s.mods.foreground = win.is_window_active();
        s.state.resolve_look(self.audio.as_ref(), win, cx);
        let compact = width < 900. || s.state.collapsed;
        s.motion.resizing = s.resizing_sidebar;
        let frame = s
            .motion
            .frame(compact, s.state.sidebar_width as f32, s.state.volume, win);
        let captioned = cfg!(windows) && !win.is_fullscreen();
        let popup = menu::overlay(&mut s.menu, s.state.light, win, cx);
        let key = match s.page {
            Page::Netease if s.cloud.searching() => Page::Explore as u8,
            Page::Netease if s.cloud.playlist() => s.cloud.detail_key(),
            Page::Library if s.catalog.grid() => 201,
            Page::Library if s.catalog.artists => 203,
            Page::Lists if s.selected.is_some() => 202,
            Page::Explore if s.explore.detail_page() => s.explore.detail_motion(),
            _ => s.page as u8,
        };
        if category.is_some() {
            s.motion.category_switched(key);
        }
        let (alpha, offset) = s.motion.page(key, win);
        let (alpha, offset) = fade.map_or((alpha, offset), |a| (a, 0.));
        let sidebar = frame.sidebar;
        s.sheet.mini_left = sidebar + 16.;
        let available = width - frame.layout_sidebar;
        let settings_pad = if width <= 960. {
            24.
        } else {
            (width * 0.04).clamp(24., 64.)
        };
        let creator = s.page == Page::Explore && s.explore.detail_page() && !s.comments.open();
        let artist_detail =
            s.page == Page::Library && s.catalog.artists && !s.catalog.grid() && !s.comments.open();
        let list_detail = artist_detail
            || creator
            || ((s.page == Page::Favorites || (s.page == Page::Lists && s.selected.is_some()))
                && !s.comments.open());
        let list_header = if creator {
            Some(s.creator_header(available, win, cx))
        } else if list_detail {
            Some(s.local_header(available, cx))
        } else {
            None
        };
        let feed = if matches!(s.page, Page::ModPage | Page::ModCollection) {
            s.home.leave();
            Some(
                s.mods
                    .screen(s.focus.clone(), win.is_window_active() && !s.expanded, cx),
            )
        } else if s.page == Page::Debug {
            s.home.leave();
            Some(s.debug_view(self.start.elapsed(), win, cx))
        } else if matches!(s.page, Page::Hot | Page::WeekHot | Page::MonthHot) && !s.comments.open()
        {
            s.home.leave();
            Some(s.hot_view(available, cx))
        } else if s.page == Page::Stats && !s.comments.open() {
            s.home.leave();
            Some(s.stats_view(available, cx))
        } else if s.page == Page::Downloads && !s.comments.open() {
            s.home.leave();
            Some(s.download_view(available, win, cx))
        } else if s.page == Page::Recent && !s.comments.open() {
            s.home.leave();
            Some(s.recent_view(width, cx))
        } else if s.page == Page::Home && !s.comments.open() {
            Some(s.home_view(available, width, self.audio.is_none(), win, cx))
        } else if s.page == Page::Netease && s.cloud.searching() && !s.comments.open() {
            s.home.leave();
            Some(s.search_view(available, width, cx))
        } else if s.page == Page::Netease && s.cloud.playlist() && !s.comments.open() {
            s.home.leave();
            Some(s.detail_view(available, cx))
        } else {
            s.home.leave();
            None
        };
        let accent = s.state.accent();
        let surface = s
            .state
            .tinted(if s.state.light { 0xffffff } else { 0x17171a });
        let line = if s.state.light {
            0x1d1d2017
        } else {
            0xf1f1f517
        };
        let (bg, panel, fg, muted) = if s.state.light {
            (0xf4f4f7, 0xf9f9fb, 0x1d1d1f, 0x5e5e64)
        } else {
            (0x0e0e10, 0x1b1b1e, 0xf2f2f5, 0xadadb5)
        };
        let (bg, panel) = (s.state.tinted(bg), s.state.tinted(panel));
        let text = s.state.appearance.text_factor();
        let (mut links, settings) = s.navigation(&frame, key, [fg, muted, line], win, cx);
        if !compact {
            links = links.child(
                row()
                    .flex_none()
                    .h(px(26.))
                    .px_3()
                    .justify_between()
                    .text_size(px(11.))
                    .cursor_pointer()
                    .child("歌单")
                    .child(symbol(if s.state.folded { 35 } else { 31 }, 16.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| p.act(FoldLists, cx)),
                    ),
            );
            if !s.state.folded {
                links = links.child(s.cloud.sidebar(cx)).children(
                    s.state.lists.iter().enumerate().map(|(i, (name, _))| {
                        button(
                            name.clone(),
                            s.page == Page::Lists && s.selected == Some(i),
                            Select(i),
                            cx,
                        )
                        .flex_none()
                        .truncate()
                    }),
                );
            }
        }
        let nav = column()
            .flex_none()
            .w(px(sidebar))
            .h_full()
            .bg(rgb(panel))
            .text_color(rgb(muted))
            .border_r_1()
            .border_color(rgba(line))
            .px(px(10.))
            .pb(px(10.))
            .overflow_hidden()
            .child(
                row()
                    .flex_none()
                    .h(px(40.))
                    .gap_2()
                    .when(compact, |r| r.justify_center())
                    .when(!compact || captioned, |r| {
                        r.child(
                            img(appearance::logo(s.state.appearance.icon_index()))
                                .size(px(18.))
                                .rounded(px(4.)),
                        )
                        .when(!compact, |r| {
                            r.child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(rgb(fg))
                                    .font_weight(FontWeight::BOLD)
                                    .opacity(frame.label)
                                    .child("NeriPlayer"),
                            )
                        })
                    })
                    .when(!captioned, |r| {
                        r.child(icon_button(34, false, CollapseNav, cx))
                    }),
            )
            .child(links)
            .child(div().h(px(8.)))
            .child(settings)
            .when(captioned && width >= 900., |d| {
                d.child(
                    row()
                        .flex_none()
                        .mt(px(2.))
                        .h(px(if compact { 42. } else { 38. }))
                        .px_3()
                        .rounded(px(12.))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(line)).text_color(rgb(fg)))
                        .child(
                            div()
                                .w(px(20.))
                                .h(px(16.))
                                .rounded(px(3.))
                                .border_1()
                                .border_color(rgb(muted))
                                .flex()
                                .items_center()
                                .child(div().ml(px(5.)).w(px(1.)).h_full().bg(rgb(muted)))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_center()
                                        .text_size(px(13.))
                                        .child(if compact { "›" } else { "‹" }),
                                ),
                        )
                        .when(!compact, |d| {
                            d.child(
                                div()
                                    .text_size(px(13.5 * text))
                                    .opacity(frame.label)
                                    .child(preferences::tr("收起侧栏")),
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.act(CollapseNav, cx)),
                        ),
                )
            });
        let inset = (width * 0.032)
            .clamp(18., 44.)
            .max((available - 1480.) / 2.);
        let library = matches!(
            s.page,
            Page::Library
                | Page::Lists
                | Page::Netease
                | Page::Server
                | Page::BiliLibrary
                | Page::Collections
                | Page::YoutubeLibrary
        );
        let content = if let Some(feed) = feed {
            feed
        } else {
            let mut content = if let Some(header) = list_header {
                header
            } else if s.page == Page::Settings {
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .pt(px(28.))
                    .px(px(settings_pad))
            } else if s.page == Page::Explore && !s.comments.open() {
                s.search_view(available, width, cx)
            } else {
                column()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .px(px(inset))
                    .pt(px(if captioned { 18. } else { 22. }))
                    .pb(px(6.))
                    .gap_3()
                    .when(!captioned, |d| {
                        d.child(
                            row()
                                .flex_none()
                                .h(px(24.))
                                .justify_end()
                                .text_color(rgb(muted))
                                .child(icon_button(33, false, Panel(false), cx))
                                .child(icon_button(32, false, Panel(true), cx)),
                        )
                    })
                    .child(
                        row()
                            .flex_none()
                            .mb_2()
                            .child(
                                div()
                                    .text_size(px(
                                        ((available - inset * 2.) * 0.034).clamp(26., 36.)
                                    ))
                                    .font_weight(FontWeight::BOLD)
                                    .child(if library {
                                        Page::Library.name()
                                    } else {
                                        s.page.name()
                                    }),
                            )
                            .child(div().flex_1())
                            .when(matches!(s.page, Page::Home | Page::Settings), |d| {
                                d.child(button("添加文件", false, Import(false), cx))
                                    .child(button("添加文件夹", true, Import(true), cx))
                            }),
                    )
            };
            if library && !list_detail {
                let mut tabs = row()
                    .gap(px(2.))
                    .p(px(3.))
                    .rounded_full()
                    .bg(rgb(if s.state.light { 0xedecf2 } else { 0x26262c }));
                for page in [
                    Page::Netease,
                    Page::Library,
                    Page::BiliLibrary,
                    Page::YoutubeLibrary,
                    Page::Server,
                ] {
                    let selected = s.page == page
                        || (page == Page::Library && s.page == Page::Lists)
                        || (page == Page::BiliLibrary && s.page == Page::Collections);
                    tabs = tabs.child(library::LibraryTab {
                        search: None,
                        page,
                        selected,
                        surface,
                        fg,
                        muted,
                        accent,
                        player: cx.weak_entity(),
                    });
                }
                content = content.child(
                    row()
                        .id("library-tabs")
                        .overflow_x_scroll()
                        .flex_none()
                        .child(tabs.flex_none()),
                );
            }
            let show_scan = s.page == Page::Library
                || (s.page == Page::Settings && s.settings.tab == settings::Tab::Local);
            let scan_alpha =
                s.motion
                    .scan_banner
                    .sample(s.loading && show_scan, 200., [0.2, 0., 0., 1.], win);
            if scan_alpha > 0. && show_scan {
                content = content.child(s.scan_banner(scan_alpha, win, cx));
            } else if !s.status.is_empty() {
                content = content.child(
                    div()
                        .truncate()
                        .text_color(rgb(muted))
                        .child(s.status.clone()),
                );
            }
            if !list_detail
                && (s.page != Page::Explore || s.comments.open())
                && !(s.page == Page::Netease
                    && matches!(
                        s.field.kind,
                        None | Some(input::Kind::PlaylistFilter | input::Kind::OnlineList(_))
                    ))
            {
                let tools = s.tools(cx);
                if s.page == Page::Library && !s.catalog.artists {
                    content = content.child(
                        column()
                            .id("local-controls")
                            .flex_none()
                            .max_h(
                                (win.viewport_size().height
                                    - px(if s.batch.is_some() { 435. } else { 380. }))
                                .max(px(120.)),
                            )
                            .overflow_y_scroll()
                            .child(tools.flex_none()),
                    );
                } else {
                    content = content.child(tools);
                }
            }
            if s.page == Page::Favorites
                && (!s.state.saved_playlists.is_empty() || !s.state.followed_creators.is_empty())
                && !s.comments.open()
            {
                content = content.child(s.saved_bar(cx));
            }
            if self.audio.is_none() && matches!(s.page, Page::Home | Page::Queue) {
                if let Some(label) = s.resume.label() {
                    content = content.child(row().child(button(label, true, Restore, cx)));
                }
            }
            if s.page == Page::Server {
                content = content.child(s.server.toolbar(cx));
            }
            if s.page == Page::YoutubeLibrary {
                content = content.child(s.music.toolbar(cx));
            }
            if s.comments.open() {
                content = content.child(s.comments.view(cx));
            } else if s.page == Page::Netease && s.cloud.library_section() {
                content = content.child(s.cloud_library(available - inset * 2., cx));
            } else if matches!(s.page, Page::Stats | Page::Netease) {
                let count = s.cloud.song_count();
                if count > 0 {
                    content = content.child(s.batch_toolbar(count, cx));
                }
                content = content.child(s.cloud.view(s.page, cx));
            } else if s.page == Page::Together {
                content = content.child(
                    row()
                        .child(button("在线房间", !s.lan.tab, Lan(lan::Op::Tab(false)), cx))
                        .child(button("局域网", s.lan.tab, Lan(lan::Op::Tab(true)), cx)),
                );
                content = content.child(if s.lan.tab {
                    s.lan_view(self.audio.as_ref(), cx)
                } else {
                    s.room.view(cx)
                });
            } else if s.page == Page::Settings {
                use settings::Tab;
                let mut settings = column().gap_4().pb_4();
                if s.settings.tab == Tab::Accounts {
                    settings = settings.children(s.account_settings(win, cx));
                }
                settings = settings.children(s.preferences_view(cx));
                match s.settings.tab {
                    Tab::General | Tab::Appearance => {}
                    Tab::Mods => settings = settings.child(s.mods.manage(cx)),
                    Tab::Downloads => {
                        settings = settings.child(s.settings.search_group(
                            settings::SearchGroup::Downloads,
                            s.download_preferences(win, cx),
                        ))
                    }
                    Tab::Together => settings = s.system_view(cx),
                    Tab::Storage | Tab::Network | Tab::Performance | Tab::About => {
                        settings = settings.child(s.system_view(cx))
                    }
                    Tab::Keys => settings = settings.child(s.key_table(win, cx)),
                    Tab::Lyrics => {
                        settings = settings
                            .child(s.settings.search_group(
                                settings::SearchGroup::LyricAdjustments,
                                s.lyric_adjustments(cx),
                            ))
                            .when_some(self.audio.as_ref(), |d, a| {
                                d.child(s.state.timing_view(a, cx))
                            })
                            .when_some(self.audio.as_ref(), |d, a| {
                                d.child(s.settings.search_group(
                                    settings::SearchGroup::LyricTools,
                                    s.lyrics_view(a, cx),
                                ))
                            });
                    }
                    Tab::Desktop => {
                        settings = settings
                            .child(settings::labeled(
                                "桌面歌词",
                                s.panels.lyrics_visible(),
                                Panel(true),
                                cx,
                            ))
                            .child(s.state.desktop.view(cx))
                    }
                    Tab::Playback => {
                        settings = settings.child(
                            s.settings
                                .search_group(settings::SearchGroup::Playback, s.effects(cx)),
                        )
                    }
                    Tab::Audio => {
                        settings = column().gap_4().child(s.sound_view(cx)).child(settings)
                    }
                    Tab::Effects => settings = settings.child(s.dsp_view(cx)),
                    Tab::Quality => {
                        settings = column()
                            .gap_4()
                            .child(
                                div()
                                    .px_1()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .opacity(0.75)
                                    .child(preferences::tr("播放音质")),
                            )
                            .child(s.quality_view(cx))
                            .child(settings)
                    }
                    Tab::Vocal => settings = settings.child(s.vocal_view(self.audio.as_ref(), cx)),
                    Tab::Backup => {
                        settings = settings.child(s.sync_view(cx)).child(s.import.view(cx))
                    }
                    Tab::Player | Tab::Accounts | Tab::Home => {}
                    Tab::Local => {
                        let controls = if s.loading {
                            div()
                        } else {
                            row()
                                .gap_2()
                                .flex_wrap()
                                .max_w(px((available - settings_pad * 2. - 210.).clamp(112., 340.)))
                                .child(button("添加文件", false, Import(false), cx))
                                .child(button("添加文件夹", true, Import(true), cx))
                                .child(button("重新扫描", false, Scan, cx))
                        };
                        settings = settings
                            .child(s.system_card(
                                37,
                                "本地音乐来源",
                                format!("已添加 {} 个来源", s.state.roots.len()),
                                controls,
                            ))
                            .child(
                                uniform_list(
                                    "scan-roots",
                                    s.state.roots.len(),
                                    cx.processor(|p, range: std::ops::Range<usize>, _, cx| {
                                        let s = p.shell.as_ref().unwrap();
                                        range
                                            .filter_map(|i| {
                                                let p = s.state.roots.get(i)?;
                                                let location = storage::display_path(p);
                                                Some(
                                                    row()
                                                        .w_full()
                                                        .h(px(56.))
                                                        .gap_3()
                                                        .px_3()
                                                        .rounded_lg()
                                                        .hover(|d| d.bg(rgba(0x9494a51c)))
                                                        .child(
                                                            symbol(37, 18.)
                                                                .text_color(rgb(s.state.accent())),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .truncate()
                                                                .id(("local-source", i))
                                                                .child(location.clone())
                                                                .tooltip(move |_, cx| {
                                                                    cx.new(|_| {
                                                                        storage::PathHint(
                                                                            location.clone(),
                                                                        )
                                                                    })
                                                                    .into()
                                                                }),
                                                        )
                                                        .when(!s.loading, |d| {
                                                            d.child(s.confirm_button(
                                                                library::Op::Forget(i),
                                                                "移除来源",
                                                                cx,
                                                            ))
                                                        }),
                                                )
                                            })
                                            .collect::<Vec<_>>()
                                    }),
                                )
                                .h(px(56. * s.state.roots.len().min(6) as f32))
                                .flex_shrink_0(),
                            );
                    }
                }
                content = content.child(s.settings.view(
                    &s.state,
                    &s.field,
                    s.focus.clone(),
                    settings,
                    available - settings_pad * 2.,
                    win,
                    cx,
                ));
            } else if s.page == Page::YoutubeLibrary && !s.music.local {
                content = content.child(s.music.view(cx));
            } else if matches!(s.page, Page::BiliLibrary | Page::Collections) {
                content = content.child(s.explore.bili_library(s.page == Page::Collections, cx));
            } else if s.page == Page::Lists && s.selected.is_none() {
                content = content.child(s.playlist_view(cx));
            } else if s.page == Page::Library && s.catalog.grid() {
                content = if s.catalog.artist_count() == 0 {
                    content.child(
                        column()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .child(symbol(36, 40.))
                            .child("未找到歌手"),
                    )
                } else {
                    content.child(s.artist_view(available - inset * 2., cx))
                };
            } else if creator && s.explore.other_tab() {
                // Collection and series tabs replace the creator's track list.
            } else if s.page == Page::Explore && s.explore.show_history() {
                // Shared search header already contains history.
            } else if s.page == Page::Explore && s.explore.has_links() {
                content = content.child(s.explore.catalog(cx));
            } else if s.visible.is_empty()
                && s.page == Page::Library
                && !s.loading
                && !s.catalog.artists
            {
                let empty = !s
                    .tracks
                    .iter()
                    .any(|t| t.source == neri_model::TrackSource::Local);
                let add = empty && s.folders.is_empty();
                content = content.child(
                    column()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(
                            symbol(
                                if add {
                                    5
                                } else if empty {
                                    81
                                } else {
                                    27
                                },
                                48.,
                            )
                            .text_color(rgb(muted)),
                        )
                        .child(div().text_color(rgb(muted)).child(if add {
                            "还没有添加音乐文件夹"
                        } else if empty {
                            "已添加的文件夹里没有找到音频文件"
                        } else {
                            "没有匹配的本地文件"
                        }))
                        .when(add, |d| {
                            d.child(button("添加文件夹", true, Import(true), cx))
                        }),
                );
            } else if s.visible.is_empty() {
                content = content.child(
                    column()
                        .flex_1()
                        .justify_center()
                        .items_center()
                        .gap_3()
                        .text_color(rgb(muted))
                        .child(if s.loading {
                            "正在扫描…"
                        } else {
                            match s.page {
                                Page::Explore => "输入关键词，选择平台搜索",
                                Page::YoutubeLibrary => {
                                    "在 YouTube Music 搜索结果中收藏歌曲后，可在这里播放"
                                }
                                Page::Server => "选择服务器、专辑或歌单",
                                Page::Downloads => "从自己的音乐服务器下载后，可在这里离线播放",
                                Page::Lists => "在音乐库中选择「加入歌单」",
                                Page::Favorites => "点击歌曲右侧的收藏按钮添加音乐",
                                Page::Queue => "播放歌曲后在这里管理队列",
                                Page::Recent => "还没有播放记录",
                                _ => "选择音乐文件或文件夹，开始播放",
                            }
                        }),
                );
            } else {
                let indices = list_detail.then(|| s.local_matches()).flatten();
                let count = indices.as_ref().map_or(s.visible.len(), Vec::len);
                let local_detail = list_detail && !creator;
                let inner = available
                    - 2. * if local_detail {
                        song_row::detail_inset(available)
                    } else {
                        inset
                    };
                let narrow = artist_detail || inner < 760.;
                let target = s.locate_index(indices.as_deref());
                let list_key = if artist_detail {
                    key as usize
                } else {
                    s.page as usize
                };
                content = content
                .when((!list_detail && (s.page!=Page::Library || s.catalog.artists)) || s.batch.is_some(),|v|v.child(s.batch_toolbar(s.visible.len(), cx)))
                .when(local_detail && !narrow && count>0,|v|v.child(song_row::header(inner,s.batch.is_some(),true,None)))
                .when(count==0,|v|v.child("未找到匹配的歌曲"))
                .child(
                    locate::Tracks::new(list_key,target,accent,uniform_list(
                        ("songs", list_key),
                        count,
                        cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                            range
                                .filter_map(|i| {
                                    let ordinal=i+1;
                                    let i=indices.as_ref().map_or(i,|v|v[i]);
                                    let t=p.item(i)?;
                                    let cover=if t.source==neri_model::TrackSource::Local {
                                        library::local_art(t.cover_url.as_deref(),if !artist_detail && p.shell.as_ref()?.page==Page::Library{48.}else{44.})
                                    }else{
                                        let url=t.cover_url.clone();
                                        p.shell.as_mut()?.cloud.large_art(url.as_deref(),44.,cx)
                                    };
                                    let s=p.shell.as_ref().unwrap();
                                    let track = p.item(i)?;
                                    let artist=if artist_detail{""}else{song_row::artist(&track.artist)};
                                    let album=song_row::album(&track.album);
                                    let picking = s.batch.is_some();
                                    let checked = s.batch.as_ref().is_some_and(|b| b.urls.contains(&track.url));
                                    let selected = s.current.as_ref() == Some(&track.url);
                                    let liked = s.state.liked_url(&track.url);
                                    let local= s.page==Page::Library && !artist_detail;
                                    let compact_file=local && inner<=700.;
                                    let gap=if compact_file{8.}else if local{14.}else{12.};
                                    let index=s.visible[i];
                                    let mid=(s.page==Page::Explore).then(||s.explore.uploader(index)).flatten();
                                    let test=p.phase==31 && i==0 && s.smoke && s.menu.is_none();
                                    let body=row()
                                            .gap(px(gap)).text_size(px(14.))
                                            .when(!picking||local,|r|menu::track(r,i,None,cx))
                                            .when(test,|r|r.child(canvas(|_,_,_|(),|b:Bounds<Pixels>,_,_,_|{
                                                println!("DRAG_READY {} {}",f32::from(b.origin.x+px(154.)),f32::from(b.origin.y+px(30.)));
                                            }).absolute().inset_0().size_full()).on_mouse_move(|_,_,_|println!("DRAG_HOVER")))
                                            .w_full()
                                            .h(px(if local{68.}else{56.}))
                                            .rounded_lg()
                                            .when(local,|d|d.rounded(px(14.)).when(selected,|d|d.border_1().border_color(rgb(accent))))
                                            .px(px(if compact_file{4.}else if local{12.}else{10.}))
                                            .child(
                                                row()
                                                    .gap(px(gap))
                                                    .flex_1()
                                                    .min_w_0()
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                                                            if !picking && !p.shell.as_ref().unwrap().state.prefs.play_click(e.click_count) {return}
                                                            p.act(if picking { Batch(batch::Op::Toggle(i)) } else { Play(i) }, cx)
                                                        }),
                                                    )
                                                    .child(
                                                        if local {s.scan_checkbox(i,checked,cx)} else if picking {batch::indicator(checked,accent)} else if let Some(a)=p.audio.as_ref().filter(|a|selected && a.engine.is_playing){
                                                            win.request_animation_frame();
                                                            recent::equalizer(a.raw as f32,accent)
                                                        }else{div()
                                                            .w(px(28.)).flex_none().text_center().text_size(px(13.))
                                                            .text_color(rgb(muted))
                                                            .child(ordinal.to_string())},
                                                    )
                                                    .child(cover)
                                                    .child(
                                                        column()
                                                            .gap(px(2.))
                                                            .flex_1()
                                                            .min_w_0()
                                                            .child(
                                                                div()
                                                                    .truncate()
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .when(selected, |d| {
                                                                        d.text_color(rgb(accent)).font_weight(FontWeight::SEMIBOLD)
                                                                    })
                                                                    .child(track.title.clone()),
                                                            )
                                                            .when(!artist.is_empty() || ((narrow||local) && !album.is_empty()), |d| d.child(
                                                                div()
                                                                    .truncate()
                                                                    .text_size(px(12.))
                                                                    .text_color(rgb(muted))
                                                                    .when(!picking && local && !artist.is_empty(),|d|d.hover(|d|d.underline()).on_mouse_down(MouseButton::Left,cx.listener(move|p,_,_,cx|{
                                                                        cx.stop_propagation();p.act(Catalog(library::Op::Focus(index,true)),cx);
                                                                    })))
                                                                    .when_some(mid.filter(|_| !picking),|d,mid|d.hover(|d|d.underline()).on_mouse_down(MouseButton::Left,cx.listener(move|p,_,_,cx|{
                                                                        cx.stop_propagation();p.act(SearchVideo(explore::Provider::Uploader(mid),false),cx);
                                                                    })))
                                                                    .child(if (narrow||local) && !album.is_empty(){if artist.is_empty(){album.to_owned()}else{format!("{artist} · {album}")}}else{artist.to_owned()}),
                                                            ))
                                                            .when(local,|d|d.child(div().truncate().text_size(px(11.)).opacity(0.65).child(track.url.trim_start_matches(r"\\?\").to_owned()))),
                                                    )
                                                    .when(!narrow&&!local, |r| r.child(
                                                        div()
                                                            .w(px((inner*0.24).clamp(140.,320.))).flex_none().text_size(px(13.))
                                                            .truncate()
                                                            .text_color(rgb(muted))
                                                            .child(album.to_owned()),
                                                    ))
                                                    .when(local&&!compact_file, |r|r.child(s.scan_badges(index)))
                                                    .when(!compact_file,|r|r.child(div().flex_none().w(px(44.)).text_right().text_size(px(13.)).opacity(0.7).child(if track.duration_ms==0{"—".into()}else{time(track.duration_ms)}))),
                                            )
                                            .when(local,|d|d.child(icon_button(79,false,Tags(library::tags::Op::Open(index)),cx)).child(icon_button(14,false,Play(i),cx)))
                                            .when(!picking, |r| r.when(
                                                track.source == neri_model::TrackSource::Subsonic,
                                                |r| r.child(button("下载", false, Download(i), cx)),
                                            )
                                            .when(!local&&!local_detail,|d|d.child(s.row_tools(i, cx)))
                                            .when(!local&&!artist_detail,|d|d.child(song_row::heart(i,liked,s.state.light,Like(i),cx))));
                                    Some(div().h(px(if local{68.}else{56.})).child(song_row::SongRow{key:i,body,more:(!picking&&!local&&!artist_detail).then(||menu::more(i,None,cx)),active:if picking{checked||local&&selected}else{selected},accent}))
                                })
                                .collect()
                        }),
                    )
                    .w_full()
                    .flex_1()),
                );
            }
            content
        };
        let audio = self.audio.as_ref();
        let track = audio.and_then(|a| a.queue.current());
        let duration = audio.map_or(0, |a| a.engine.duration_ms);
        let position = audio.map_or(0, |a| (a.raw * 1000.) as u64);
        let left = row()
            .flex_1()
            .min_w_0()
            .gap(px(14.))
            .when(audio.is_some_and(|a| a.cover.is_none()), |r| {
                r.child(
                    row()
                        .flex_none()
                        .size(px(50.))
                        .justify_center()
                        .rounded(px(13.))
                        .bg(rgb(panel))
                        .child(symbol(1, 20.)),
                )
            })
            .when_some(
                audio.and_then(|a| a.cover.as_ref().map(|c| c.image.clone())),
                |d, cover| {
                    d.child(
                        div()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|p, _, _, cx| p.act(Expand, cx)),
                            )
                            .flex_none()
                            .size(px(50.))
                            .when(!s.sheet.flying(), |d| {
                                d.child(img(cover).size(px(50.)).rounded(px(13.)))
                            }),
                    )
                },
            )
            .child(
                column()
                    .flex_shrink_1()
                    .min_w_0()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| p.act(Expand, cx)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(track.map_or_else(|| "未在播放".into(), |t| t.title.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(muted))
                            .child(track.map_or_else(String::new, |t| {
                                song_row::artist(&t.artist).to_owned()
                            })),
                    ),
            )
            .when_some(track.filter(|_| available > 680.), |d, t| {
                d.child(song_row::heart(
                    usize::MAX,
                    s.state.liked_url(&t.url),
                    s.state.light,
                    CurrentLike,
                    cx,
                ))
            });
        let center = row()
            .flex_none()
            .gap(px(6.))
            .when(available > 680., |d| {
                if let Some(a) = audio
                    && !s.lan.active()
                {
                    return d.child(heartbeat::button(s, a, cx));
                }
                d.child(icon_button(
                    18,
                    s.lan.queue().map_or_else(
                        || audio.is_some_and(|a| a.queue.shuffle),
                        |q| q.shuffle_enabled,
                    ),
                    CycleShuffle,
                    cx,
                ))
            })
            .child(icon_button(12, false, Next(false), cx))
            .child(
                row()
                    .id("mini-play")
                    .w(px(58.))
                    .justify_center()
                    .on_hover(cx.listener(|p, hover: &bool, _, cx| {
                        p.shell.as_mut().unwrap().motion.play_hover = *hover;
                        cx.notify()
                    }))
                    .child(
                        icon_button(
                            if audio.is_some_and(|a| a.engine.is_playing) {
                                15
                            } else {
                                14
                            },
                            true,
                            Toggle,
                            cx,
                        )
                        .mx_0()
                        .size(px(frame.play_size))
                        .bg(rgb(accent))
                        .text_color(rgb(if s.state.light { 0xffffff } else { 0x141416 }))
                        .shadow_md(),
                    ),
            )
            .child(icon_button(13, false, Next(true), cx))
            .when(available > 680., |d| {
                d.child(icon_button(
                    match s
                        .lan
                        .queue()
                        .map(|q| {
                            if q.repeat_mode == 1 {
                                RepeatMode::One
                            } else {
                                RepeatMode::Off
                            }
                        })
                        .or_else(|| audio.map(|a| a.queue.repeat_mode))
                    {
                        Some(RepeatMode::One) => 17,
                        _ => 16,
                    },
                    s.lan.queue().map_or_else(
                        || audio.is_some_and(|a| a.queue.repeat_mode != RepeatMode::Off),
                        |q| q.repeat_mode != 0,
                    ),
                    Repeat,
                    cx,
                ))
            });
        let right = row()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(px(2.))
            .text_color(rgb(muted))
            .when(available > 860. && frame.volume < 1., |d| {
                d.child(
                    div()
                        .truncate()
                        .mr_2()
                        .opacity(1. - frame.volume)
                        .text_size(px(12.))
                        .child(format!("{} / {}", time(position), time(duration))),
                )
            })
            .child(s.volume_control(available, frame.volume, accent, cx))
            .when(available > 800., |r| {
                r.child(icon_button(32, false, Panel(true), cx))
                    .child(icon_button(
                        36,
                        s.page == Page::Together,
                        Go(Page::Together),
                        cx,
                    ))
            })
            .child(icon_button(
                Page::Queue.symbol(),
                s.queue_panel.is_open(),
                ToggleQueue,
                cx,
            ))
            .when(available > 860., |r| {
                r.child(icon_button(31, false, Expand, cx))
            });
        let seek = move |p: &mut Player, x: Pixels, cx: &mut Context<Player>| {
            if let Some(a) = &mut p.audio {
                a.seek(
                    (duration as f32 * ((f32::from(x) - sidebar) / available.max(1.)).clamp(0., 1.))
                        as u64,
                );
                cx.notify();
            }
        };
        let bar = column()
            .flex_none()
            .h(px(76.))
            .relative()
            .bg(rgb(surface))
            .child(
                row()
                    .h_full()
                    .pt(px(3.))
                    .px_4()
                    .gap(px(if available > 680. { 20. } else { 10. }))
                    .child(left)
                    .child(center)
                    .child(right),
            )
            .child(
                div()
                    .id("mini-progress")
                    .absolute()
                    .top(px(-8.))
                    .h(px(16.))
                    .pt(px((16. - crate::controls::PROGRESS_HEIGHT) / 2.))
                    .w_full()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, e: &MouseDownEvent, _, cx| seek(p, e.position.x, cx)),
                    )
                    .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
                        if e.dragging() {
                            seek(p, e.position.x, cx)
                        }
                    }))
                    .child(crate::controls::progress_bar(
                        position as f32 / duration.max(1) as f32,
                        accent,
                        line,
                    )),
            );
        div()
            .flex()
            .size_full()
            .font_family(s.state.appearance.font.clone())
            .text_size(px(14. * text))
            .track_focus(&s.focus)
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .on_key_down(cx.listener(Self::keys))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|p, e: &MouseUpEvent, _, cx| {
                    let s = p.shell.as_mut().unwrap();
                    if std::mem::take(&mut s.resizing_sidebar) {
                        s.state.sidebar_width =
                            f32::from(e.position.x).round().clamp(188., 340.) as u16;
                        s.save();
                        cx.notify()
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|p, e: &MouseUpEvent, _, cx| {
                    let s = p.shell.as_mut().unwrap();
                    if std::mem::take(&mut s.resizing_sidebar) {
                        s.state.sidebar_width =
                            f32::from(e.position.x).round().clamp(188., 340.) as u16;
                        s.save();
                        cx.notify();
                    }
                }),
            )
            .on_any_mouse_down(cx.listener(Self::mouse_key))
            .on_drop(cx.listener(|p, paths: &ExternalPaths, _, cx| {
                if paths.paths().is_empty() {
                    return;
                }
                p.act(Go(Page::Library), cx);
                let s = p.shell.as_mut().unwrap();
                s.catalog = Default::default();
                s.scan(paths.paths().to_vec(), cx);
                p.refresh();
                cx.notify();
            }))
            .children(s.state.appearance.wallpaper())
            .child(nav)
            .child(
                column()
                    .flex_none()
                    .w(px(available))
                    .min_w_0()
                    .h_full()
                    .when(captioned, |d| d.pt(px(36.)))
                    .child(content.opacity(alpha).relative().top(px(
                        if s.page == Page::Home || key == 200 {
                            0.
                        } else {
                            offset
                        },
                    )))
                    .when(audio.is_some(), |d| d.child(bar)),
            )
            .when(!compact, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(if s.resizing_sidebar { 0. } else { sidebar - 4. }))
                        .top(px(36.))
                        .h((win.viewport_size().height - px(36.)).max(px(0.)))
                        .when(s.resizing_sidebar, |d| d.w_full().occlude())
                        .on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, _, cx| {
                            let s = p.shell.as_mut().unwrap();
                            if s.resizing_sidebar && e.dragging() {
                                let width =
                                    f32::from(e.position.x).round().clamp(188., 340.) as u16;
                                if width != s.state.sidebar_width {
                                    s.state.sidebar_width = width;
                                    cx.notify()
                                }
                            }
                        }))
                        .when(!s.resizing_sidebar, |d| d.w(px(7.)))
                        .cursor(CursorStyle::ResizeColumn)
                        .child(
                            div()
                                .ml(px(if s.resizing_sidebar { sidebar - 2. } else { 2. }))
                                .w(px(3.))
                                .h_full()
                                .rounded_full()
                                .when(s.resizing_sidebar, |d| d.bg(rgb(accent)))
                                .hover(move |d| d.bg(rgba(accent << 8 | 0x99))),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, e: &MouseDownEvent, _, cx| {
                                let s = p.shell.as_mut().unwrap();
                                if e.click_count == 2 {
                                    s.state.sidebar_width = 228;
                                    s.save()
                                } else {
                                    s.resizing_sidebar = true
                                }
                                cx.stop_propagation();
                                cx.notify()
                            }),
                        ),
                )
            })
            .when_some(popup, |d, m| d.child(m))
            .when_some(s.select.as_ref(), |d, m| d.child(m.view(win, s, cx)))
            .children(s.state.appearance.crossfade(win))
            .children(
                s.mods
                    .question_view(s.state.light, s.focus.clone(), win, cx),
            )
            .when(captioned, |d| {
                d.child(
                    caption(win, false, s.state.light).child(
                        row()
                            .absolute()
                            .right(px(136.))
                            .h(px(36.))
                            .gap_0()
                            .child(icon_button(33, false, Panel(false), cx))
                            .child(icon_button(32, false, Panel(true), cx)),
                    ),
                )
            })
    }
}
