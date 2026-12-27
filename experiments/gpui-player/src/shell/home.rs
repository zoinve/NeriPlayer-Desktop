use super::*;
pub(super) mod layout;
mod shelves;
use std::{
    sync::{Arc, LazyLock},
    time::Instant,
};

const GROUPS: [(&str, &str); 5] = [
    ("mode", "DEFAULT FAMILIAR EXPLORE"),
    (
        "scene",
        "EXERCISE FOCUS SLEEP_HELP COMMUTE TAKE_SHOWER COFFEE_SHOP RAINY GAMES DANCE",
    ),
    (
        "mood",
        "NIGHT_EMO RELAX CHEERFUL LYRICAL CURE SWEET INSPIRATIONAL",
    ),
    (
        "genre",
        "RHYTHM_BLUES RAP ELECTRONIC ROCK FOLK GUOFENG LIGHT JAZZ GUDIAN BLUE PUNK LATIN COUNTRY K_POP ACG MANYAO JINGDIAN ORIGINAL_MUSICIAL MUSICAL YINGSHI",
    ),
    ("language", "CHINESE ENGLISH YUEYU JAPANESE FRANCH GLOBAL"),
];
static TEXT: LazyLock<serde_json::Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../src/i18n/zh-CN.json")).unwrap()
});
fn label(group: &str, key: &'static str) -> &'static str {
    TEXT["roaming"][group][key].as_str().unwrap_or(key)
}
fn station(id: &'static str) -> (&'static str, Option<&'static str>) {
    if GROUPS[0].1.split_whitespace().any(|key| key == id) {
        (id, None)
    } else {
        ("SCENE_RCMD", Some(id))
    }
}
const RANK: usize = 14;
const HOT: usize = 15;
const RECENT: usize = 16;
const LOCAL: usize = 17;
const FOLDERS: usize = 18;
const LISTS: usize = 19;
const GUESS: usize = 20;
const DAILY: usize = 21;
const FEED: usize = 22;
const BLOCKS: [(&str, &str); 22] = [
    ("private_fm", "私人漫游"),
    ("daily_recommend", "每日推荐"),
    ("personal_radar", "私人雷达"),
    ("radar_playlists", "雷达歌单"),
    ("continue", "继续收听"),
    ("top_soaring", "热力飙升"),
    ("personalized_new_songs", "推荐新歌"),
    ("top_hot", "热歌榜"),
    ("top_new", "新歌榜"),
    ("personalized", "为你推荐"),
    ("daily_resource", "每日推荐歌单"),
    ("high_quality", "精品歌单"),
    ("hot_playlists", "热门歌单"),
    ("acg_playlists", "ACG 歌单"),
    ("bili_music_rank", "Bilibili 音乐榜"),
    ("bili_music_hot", "Bilibili 音乐热门"),
    ("recent", "最近播放"),
    ("local_music", "本地音乐"),
    ("bili_favorites", "哔哩哔哩 · 收藏"),
    ("my_playlists", "我的歌单"),
    ("youtube_guess", "猜你喜欢"),
    ("youtube_daily", "每日发现"),
];
#[derive(Clone, Copy)]
pub(super) enum Op {
    Full(usize),
    PlayFull,
    Date(usize),
    Reload,
    CloseFull,
    Refresh,
    Panel(u8),
    Hide(&'static str),
    Expand(&'static str),
    Move(&'static str, usize, usize),
    ResetLayout,
    History,
    International,
    MoreYoutube,
    Youtube(usize),
    Rank(bool),
    Retry(usize),
    Band(usize),
    Station(&'static str),
    Daily(usize),
    Page(usize, usize),
    Song(usize, usize),
}
#[derive(Default)]
pub(super) struct Feed {
    row_probe: Option<motion::RowProbe>,
    pub(super) full: Option<shelves::Full>,
    layout: layout::Motion,
    pub(super) browse: shelves::Browse,
    entered: Option<Instant>,
    panel: u8,
    group: usize,
    swap: Option<(usize, Instant)>,
    fan: chrome::Transition,
    face: Option<usize>,
    lift: [chrome::Transition; 3],
    hover: bool,
    focus: chrome::Transition,
    daily: Vec<TrackInfo>,
    covers: [Option<Arc<RenderImage>>; 3],
    loaded: bool,
    loading: bool,
    request: u64,
    radio_request: u64,
    radio: Option<&'static str>,
    pending: bool,
    message: String,
}
impl Feed {
    pub fn reset(&mut self) {
        *self = Self {
            request: self.request + 1,
            radio_request: self.radio_request + 1,
            ..Default::default()
        }
    }
    pub fn leave(&mut self) {
        self.browse.library_dirty = true;
        self.browse.hovered = None;
        self.entered = None;
        self.panel = 0;
        self.hover = false;
        self.face = None;
        self.swap = None;
    }
    pub fn invalidate_library(&mut self) {
        self.browse.library_dirty = true
    }
    pub fn ready(&self) -> bool {
        if std::env::var_os("NERI_HOME_ONLINE").is_some()
            && !self.browse.ready()
            && self.entered.is_some_and(|t| t.elapsed().as_secs() < 12)
        {
            return false;
        }
        self.entered.is_some_and(|t| t.elapsed().as_millis() > 830)
    }
}
fn feature() -> Div {
    column()
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(224.))
        .overflow_hidden()
        .rounded(px(24.))
        .px(px(22.))
        .py(px(20.))
        .text_color(rgb(0xffffff))
}
fn heading(text: &'static str) -> Div {
    div()
        .truncate()
        .text_size(px(24.))
        .line_height(px(31.))
        .font_weight(FontWeight::BOLD)
        .child(text)
}
fn chip(name: &'static str, selected: bool, action: Action, cx: &mut Context<Player>) -> Div {
    row()
        .flex_none()
        .px_3()
        .h(px(32.))
        .text_size(px(13.))
        .rounded_full()
        .cursor_pointer()
        .bg(rgba(0xffffff26))
        .when(!selected, |d| d.hover(|d| d.bg(rgba(0xffffff47))))
        .when(selected, |d| d.bg(rgb(0xffffff)).text_color(rgb(0x1b1722)))
        .child(name)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, _, cx| p.act(action, cx)),
        )
}
fn play(action: Action, cx: &mut Context<Player>) -> Div {
    row()
        .flex_none()
        .size(px(46.))
        .rounded_full()
        .justify_center()
        .bg(rgb(0xffffff))
        .text_color(rgb(0x211b30))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0xeae4ff)))
        .child(symbol(14, 27.))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, _, cx| p.act(action, cx)),
        )
}
fn block(elapsed: f32, order: usize, win: &mut Window) -> Div {
    let t = (elapsed - order.min(6) as f32 * 45.).max(0.);
    if t >= 560. {
        return div().flex_none();
    }
    win.request_animation_frame();
    div()
        .flex_none()
        .relative()
        .top(px(
            22. * (1. - chrome::ease(t / 560., [0.28, 0.5, 0.08, 1.]))
        ))
        .opacity(chrome::ease((t / 320.).min(1.), [0., 0., 0.58, 1.]))
}

// Shared by the two smoke fixtures. Only a visible GPUI paint may advance
// a hover leg: the virtual download list also creates rows for measurement.
pub(super) mod motion {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Phase {
        Waiting,
        Baseline,
        Enter,
        Leave,
        Done,
    }

    struct Run {
        name: &'static str,
        phase: Phase,
        since: Instant,
        frames: usize,
        middle: [Option<f32>; 2],
        last: [f32; 2],
    }

    #[derive(Clone)]
    pub(in crate::shell) struct RowProbe(Rc<RefCell<Run>>);

    impl RowProbe {
        pub(in crate::shell) fn new(name: &'static str) -> Self {
            Self(Rc::new(RefCell::new(Run {
                name,
                phase: Phase::Waiting,
                since: Instant::now(),
                frames: 0,
                middle: [None; 2],
                last: [0.; 2],
            })))
        }

        pub(in crate::shell) fn over(&self) -> bool {
            self.0.borrow().phase == Phase::Enter
        }

        pub(in crate::shell) fn sample(&self, values: [f32; 2]) -> impl IntoElement + use<> {
            let run = self.0.clone();
            let phase = run.borrow().phase;
            canvas(
                |_, _, _| (),
                move |bounds, _, win, _| {
                    let mut r = run.borrow_mut();
                    if phase != r.phase || matches!(phase, Phase::Waiting | Phase::Done)
                        || !win.content_mask().bounds.contains(&bounds.center())
                    {
                        return;
                    }
                    win.request_animation_frame();
                    r.frames += 1;
                    r.last = values;
                    assert!(values.iter().all(|v| v.is_finite()), "{}: {values:?}", r.name);
                    if phase == Phase::Baseline {
                        assert_eq!(values, [0.; 2], "{} baseline", r.name);
                        println!("{} Baseline {values:?}", r.name);
                        r.phase = Phase::Enter;
                        r.since = Instant::now();
                        return;
                    }
                    // The spring can overshoot. Require a genuine interior
                    // sample from each channel, but not on the same frame.
                    for (mid, value) in r.middle.iter_mut().zip(values) {
                        if value > 0.001 && value < 0.999 {
                            mid.get_or_insert(value);
                        }
                    }
                    let target = if phase == Phase::Enter { 1. } else { 0. };
                    if values != [target; 2] {
                        return;
                    }
                    assert!(r.middle.iter().all(Option::is_some),
                        "{} {phase:?}: skipped intermediate frame, middle={:?}, final={values:?}, frames={}",
                        r.name, r.middle, r.frames);
                    println!("{} {phase:?} middle={:?} final={values:?} elapsed={:?}",
                        r.name, r.middle, r.since.elapsed());
                    r.middle = [None; 2];
                    r.since = Instant::now();
                    if phase == Phase::Enter {
                        r.phase = Phase::Leave;
                    } else {
                        r.phase = Phase::Done;
                        println!("PASS {} hover off -> on -> off, painted frames={}", r.name, r.frames);
                    }
                },
            )
            .absolute().inset_0().size_full()
        }
    }

    impl Player {
        pub(in crate::shell) fn start_row_motion_capture(
            &mut self,
            cx: &mut Context<Self>,
        ) -> bool {
            let s = self.shell.as_mut().unwrap();
            if !s.smoke {
                return false;
            }
            let home = std::env::var_os("NERI_HOMEMOTION_CAPTURE").is_some();
            let downloads = std::env::var_os("NERI_DOWNLOADMOTION_CAPTURE").is_some();
            assert!(!(home && downloads), "run one row motion capture at a time");
            if home {
                s.verify_home_media(false);
                self.act(Action::Go(Page::Home), cx);
                self.shell.as_mut().unwrap().home.row_probe =
                    Some(RowProbe::new("home alpha/scale"));
            } else if downloads {
                self.verify_download_view(cx);
                self.shell.as_mut().unwrap().files.row_probe =
                    Some(RowProbe::new("downloads fade/tools"));
            } else {
                return false;
            }
            cx.notify();
            true
        }
    }

    impl Shell {
        pub(in crate::shell) fn row_motion_ready(&self) -> bool {
            let Some(probe) = self
                .home
                .row_probe
                .as_ref()
                .or(self.files.row_probe.as_ref())
                .or(self.queue_panel.row_probe.as_ref())
            else {
                return true;
            };
            let mut r = probe.0.borrow_mut();
            if r.phase == Phase::Done {
                return true;
            }
            assert!(
                r.since.elapsed().as_secs() < 6,
                "{} {:?} timed out, frames={}, middle={:?}, last={:?}",
                r.name,
                r.phase,
                r.frames,
                r.middle,
                r.last
            );
            if r.phase == Phase::Waiting && (self.page != Page::Home || self.home.ready()) {
                r.phase = Phase::Baseline;
                r.since = Instant::now();
            }
            false
        }
    }
}

#[derive(gpui::IntoElement)]
struct HomeTrack {
    probe: Option<motion::RowProbe>,
    section: usize,
    index: usize,
    line: Div,
}
impl gpui::RenderOnce for HomeTrack {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ((self.section as u64) << 32) | self.index as u64;
        let state = win.use_keyed_state(("home-track-motion", key), cx, |_, _| {
            (
                false,
                std::cell::RefCell::new([
                    chrome::Transition::default(),
                    chrome::Transition::default(),
                ]),
            )
        });
        let (over, motion) = state.read(cx);
        let over = self.probe.as_ref().map_or(*over, motion::RowProbe::over);
        let alpha = motion.borrow_mut()[0].sample(over, 150., [0., 0., 0.58, 1.], win);
        let scale = motion.borrow_mut()[1].sample(over, 280., [0.43, 1.53, 0.04, 0.96], win);
        self.line
            .relative()
            .id(("home-track", key))
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh();
            })
            .child(
                row()
                    .absolute()
                    .left(px(8.))
                    .size(px(44.))
                    .justify_center()
                    .rounded(px(11.))
                    .bg(rgba(0x0000006b))
                    .text_color(rgb(0xffffff))
                    .opacity(alpha)
                    .child(symbol(14, 26. * (0.6 + 0.4 * scale))),
            )
            .when_some(self.probe, |d, probe| d.child(probe.sample([alpha, scale])))
    }
}
impl Shell {
    fn shown(&self, id: &str) -> bool {
        self.state.shown(id)
    }
    fn load_daily(&mut self, cx: &mut Context<Player>) {
        let Some(api) = self.cloud.session.clone() else {
            return;
        };
        if self.smoke || self.home.loading {
            return;
        }
        self.home.loaded = true;
        self.home.loading = true;
        self.home.request += 1;
        let request = self.home.request;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(
                    async move { cloud::runtime()?.block_on(cloud::Cloud::home_batch(&api, None)) },
                )
                .await;
            let urls = this
                .update(cx, |p, cx| {
                    let h = &mut p.shell.as_mut().unwrap().home;
                    if h.request != request {
                        return vec![];
                    }
                    h.loading = false;
                    cx.notify();
                    match result {
                        Ok(songs) if !songs.is_empty() => {
                            h.daily = songs;
                            h.covers = Default::default();
                            h.message.clear();
                            h.daily
                                .iter()
                                .take(3)
                                .enumerate()
                                .filter_map(|(i, t)| Some((i, t.cover_url.clone()?)))
                                .collect()
                        }
                        _ => {
                            h.message = "每日推荐加载失败，请刷新重试".into();
                            vec![]
                        }
                    }
                })
                .unwrap_or_default();
            for (i, url) in urls {
                let cover = cx
                    .background_executor()
                    .spawn(async move { crate::artwork::remote(&url) })
                    .await;
                if !this
                    .update(cx, |p, cx| {
                        let h = &mut p.shell.as_mut().unwrap().home;
                        if h.request != request {
                            return false;
                        }
                        h.covers[i] = cover.map(|c| c.image);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }
    fn radio_card(&self, width: f32, win: &mut Window, cx: &mut Context<Player>) -> Div {
        let h = &self.home;
        let id = h.radio.unwrap_or("DEFAULT");
        let note = if self.cloud.session.is_none() {
            "登录网易云后才能使用私人漫游".into()
        } else if h.pending {
            format!("正在准备 · {}", label("modes", id))
        } else if h.radio.is_some() {
            format!("正在漫游 · {}", label("modes", id))
        } else {
            "选个心情或场景，一直听下去".into()
        };
        let (previous, elapsed) = h.swap.map_or((h.group, 640.), |(old, at)| {
            (old, at.elapsed().as_secs_f32() * 1000.)
        });
        if elapsed < 640. {
            win.request_animation_frame();
        }
        let tab = ((width - 44.) / GROUPS.len() as f32).clamp(36., 50.);
        let glide = chrome::ease(elapsed / 260., [0.2, 0., 0., 1.]);
        let position = previous as f32 + (h.group as f32 - previous as f32) * glide;
        let mut bands = row().relative().gap_0().child(
            div()
                .absolute()
                .left(px(position * tab))
                .w(px(tab))
                .h(px(28.))
                .rounded_full()
                .bg(rgba(0xffffff33)),
        );
        for (i, (group, _)) in GROUPS.iter().enumerate() {
            bands = bands.child(
                row()
                    .flex_none()
                    .rounded_full()
                    .w(px(tab))
                    .justify_center()
                    .text_size(px(13.))
                    .h(px(28.))
                    .cursor_pointer()
                    .when(i != h.group, |d| d.opacity(0.76).hover(|d| d.opacity(1.)))
                    .child(label("groups", group))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Action::Home(Op::Band(i)), cx)),
                    ),
            );
        }
        let group = if elapsed < 80. { previous } else { h.group };
        let stations = GROUPS[group].1.split_whitespace().collect::<Vec<_>>();
        let rows = if stations.len() < 6 { 1 } else { 2 };
        let mut choices = row()
            .items_start()
            .gap_2()
            .flex_none()
            .when(elapsed < 80., |d| {
                d.opacity(1. - chrome::ease(elapsed / 80., [0.42, 0., 1., 1.]))
            });
        for (col, chunk) in stations.chunks(rows).enumerate() {
            choices = choices.child(column().flex_none().gap_2().children(
                chunk.iter().enumerate().map(|(r, &key)| {
                    let t = elapsed - 80. - (col * rows + r).min(12) as f32 * 14.;
                    chip(
                        label("modes", key),
                        h.radio == Some(key),
                        Action::Home(Op::Station(key)),
                        cx,
                    )
                    .justify_center()
                    .when(elapsed >= 80. && t < 380., |d| {
                        d.relative()
                            .top(px(
                                8. * (1. - chrome::ease(t / 380., [0.43, 1.53, 0.04, 0.96]))
                            ))
                            .opacity(chrome::ease(t / 200., [0., 0., 0.58, 1.]))
                    })
                }),
            ));
        }
        feature()
            .bg(linear_gradient(
                115.,
                linear_color_stop(rgb(0x5364bd), 0.),
                linear_color_stop(rgb(0x753683), 1.),
            ))
            .child(
                row()
                    .justify_between()
                    .child(
                        column()
                            .min_w_0()
                            .child(heading("私人漫游"))
                            .child(div().truncate().opacity(0.8).child(note)),
                    )
                    .child(play(Action::Home(Op::Station(id)), cx)),
            )
            .child(
                div()
                    .id("radio-groups")
                    .mt_auto()
                    .flex_none()
                    .overflow_x_scroll()
                    .child(bands),
            )
            .child(
                div()
                    .id(("stations", group))
                    .mt_2()
                    .h(px(76.))
                    .flex_none()
                    .overflow_x_scroll()
                    .child(choices),
            )
    }
    fn daily_card(
        &mut self,
        spread: f32,
        width: f32,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> impl IntoElement + use<> {
        let h = &mut self.home;
        let highlights = h
            .daily
            .iter()
            .take(3)
            .map(|t| t.title.as_str())
            .collect::<Vec<_>>()
            .join(" · ");
        let note = if self.cloud.session.is_none() {
            "登录网易云后查看每日推荐"
        } else if h.loading {
            "正在加载…"
        } else if highlights.is_empty() {
            "暂无推荐"
        } else {
            &highlights
        };
        let mut card = feature()
            .bg(rgb(0x484361))
            .id("daily-card")
            .on_hover(cx.listener(|p, hover: &bool, _, cx| {
                let h = &mut p.shell.as_mut().unwrap().home;
                h.hover = *hover;
                if !*hover {
                    h.face = None;
                }
                cx.notify()
            }));
        if let Some(image) = &h.covers[0] {
            card = card.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.16)
                    .child(img(image.clone()).size_full().object_fit(ObjectFit::Cover)),
            );
        }
        // Reserve the entire fan slot so the text doesn't reflow while hovering.
        let slot = (width - 180.).clamp(0., if width <= 460. { 160. } else { 240. });
        let size = if width <= 460. { slot * 0.65 } else { 132. };
        let step = (slot - size) * (0.37 + spread * 0.1);
        for i in (0..3).rev() {
            if size < 40. {
                break;
            }
            let n = i as f32;
            let side = size * (1. - n * (0.08 - spread * 0.03));
            let lift = h.lift[i].sample(h.face == Some(i), 320., [0.43, 1.53, 0.04, 0.96], win);
            let hit = div()
                .absolute()
                .right(px(22. + slot - size - n * step + (size - side) / 2.))
                .top(px(112. - side / 2. - n))
                .size(px(side))
                .id(("daily-face", i))
                .on_hover(cx.listener(move |p, over: &bool, _, cx| {
                    let h = &mut p.shell.as_mut().unwrap().home;
                    if *over {
                        h.face = Some(i);
                    } else if h.face == Some(i) {
                        h.face = None;
                    }
                    cx.notify();
                }));
            let mut face = row()
                .relative()
                .top(px(-6. * lift))
                .size(px(side))
                .justify_center()
                .rounded(px(16.))
                .overflow_hidden()
                .shadow_lg()
                .bg(rgb([0x786e9c, 0x998aaf, 0xb5a5bb][i]));
            face = if let Some(image) = &h.covers[i] {
                face.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover))
            } else {
                face.child(symbol(1, 36.))
            };
            card = card.child(
                hit.when(i < h.daily.len(), |d| {
                    d.cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Action::Home(Op::Daily(i)), cx)),
                    )
                })
                .child(face),
            );
        }
        card.child(
            column()
                .relative()
                .h_full()
                .w(px((width - slot - 44.).max(0.)))
                .child(heading("每日推荐"))
                .child(
                    div()
                        .mt_2()
                        .truncate()
                        .text_size(px(13.))
                        .opacity(0.8)
                        .child("根据你的音乐口味生成"),
                )
                .child(div().mt_2().truncate().child(note.to_owned()))
                .child(
                    row()
                        .gap_2()
                        .mt_auto()
                        .child(play(Action::Home(Op::Daily(0)), cx))
                        .child(chip("更多 ›", false, Action::Home(Op::Full(1)), cx)),
                ),
        )
    }
    pub(super) fn home_view(
        &mut self,
        available: f32,
        width: f32,
        idle: bool,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        if self.home.full.is_some() {
            return self.full_view(available, win, cx);
        }
        self.load_shelves(cx);
        if !self.state.international && !self.home.loaded && self.shown("daily_recommend") {
            self.load_daily(cx)
        }
        let elapsed = self
            .home
            .entered
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs_f32()
            * 1000.;
        let inset = (width * 0.026)
            .clamp(18., 36.)
            .max((available - 1680.) / 2.);
        let space = available - 2. * inset;
        let editing = self.field.kind == Some(input::Kind::Cloud);
        let focus = self
            .home
            .focus
            .sample(editing, 420., [0.28, 0.5, 0.08, 1.], win);
        let fan = self
            .home
            .fan
            .sample(self.home.hover, 460., [0.43, 1.53, 0.04, 0.96], win);
        let mut search = row()
            .flex_1()
            .min_w_0()
            .gap_2()
            .max_w(px(420. + 80. * focus))
            .h(px(36.))
            .pl(px(13.))
            .pr_2()
            .rounded_full()
            .bg(rgba(0x9999aa22))
            .children(self.state.glass_layer(18.))
            .child(symbol(27, 19.));
        search = if editing {
            search
                .child(self.field.view(self.focus.clone(), cx))
                .when(!self.field.value.trim().is_empty(), |d| {
                    d.child(icon_button(41, false, Action::Submit, cx))
                })
        } else {
            search
                .cursor_text()
                .hover(|d| d.bg(rgba(0x9999aa33)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .opacity(0.7)
                        .child("搜索歌曲、歌手或专辑"),
                )
                .when(space >= 420., |r| {
                    r.child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .opacity(0.7)
                            .child("Ctrl F"),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Action::Edit(input::Kind::Cloud), cx)),
                )
        };
        let top = row().flex_none().h(px(48.)).child(search).child(
            row()
                .flex_none()
                .ml_auto()
                .gap_1()
                .child(icon_button(
                    38,
                    self.home.loading,
                    Action::Home(Op::Refresh),
                    cx,
                ))
                .child(icon_button(
                    39,
                    self.home.panel == 1,
                    Action::Home(Op::Panel(1)),
                    cx,
                ))
                .child(icon_button(
                    40,
                    self.home.panel == 2,
                    Action::Home(Op::Panel(2)),
                    cx,
                )),
        );
        let mut feed = column()
            .id("home-feed")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .pt_3()
            .pb(px(40.))
            .gap(px(32.));
        if self.home.panel == 1 {
            feed = feed.child(
                self.state
                    .layout_editor(space, &mut self.home.layout, win, cx),
            );
        } else if self.home.panel == 2 {
            feed = feed.child(div().child(if self.status.is_empty() {
                "暂无通知".to_string()
            } else {
                self.status.clone()
            }));
        }
        if self.field.kind.is_some() && !editing {
            feed = feed.child(self.tools(cx))
        }
        if !self.home.message.is_empty() {
            feed = feed.child(self.home.message.clone())
        }
        let ids = self.ordered_shelves();
        let mut pos = 0;
        let mut order = 0;
        while pos < ids.len() {
            let start = pos;
            let id = ids[pos];
            pos += 1;
            if id < 2 {
                if ids.get(pos).is_some_and(|&v| v < 2) {
                    pos += 1
                }
                let wide = space >= 860. && pos - start > 1;
                let card_width = if wide { (space - 20.) / 2. } else { space };
                let mut features = if wide { row() } else { column() }.gap(px(20.));
                for &feature in &ids[start..pos] {
                    let tile = row().min_w_0().h(px(224.)).when_else(
                        wide,
                        |d| d.flex_1(),
                        |d| d.flex_none(),
                    );
                    features = features.child(if feature == 0 {
                        tile.child(self.radio_card(card_width, win, cx))
                    } else {
                        tile.child(self.daily_card(fan, card_width, win, cx))
                    });
                }
                feed = feed.child(block(elapsed, order, win).child(features));
                order += 1;
                continue;
            }
            if id != 4 {
                while pos < ids.len() && ids[pos] >= 2 && ids[pos] != 4 {
                    pos += 1
                }
                feed = self.render_shelves(
                    feed,
                    &ids[start..pos],
                    &mut order,
                    space,
                    elapsed,
                    win,
                    cx,
                );
                continue;
            }
            if idle && let Some(label) = self.resume.label() {
                feed = feed.child(row().child(button(label, true, Action::Restore, cx)))
            }
            if self.shown("continue") && !self.visible.is_empty() {
                let mut shelf = column().gap_3().child(
                    row()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(19.))
                                .child("继续收听"),
                        )
                        .child(button("更多 ›", false, Action::Go(Page::Recent), cx)),
                );
                for (n, pair) in self
                    .visible
                    .chunks(if space >= 680. { 2 } else { 1 })
                    .enumerate()
                {
                    let mut line = row().gap(px(20.));
                    for (j, &index) in pair.iter().enumerate() {
                        let i = if space >= 680. { 2 * n + j } else { n };
                        let t = &self.tracks[index];
                        let artist = song_row::artist(&t.artist);
                        let cover = if t.source == neri_model::TrackSource::Local {
                            library::local_art(t.cover_url.as_deref(), 44.)
                        } else {
                            self.home.browse.art(
                                t.cover_url.as_deref().unwrap_or_default(),
                                44.,
                                0.,
                                cx,
                            )
                        };
                        line = line.child(HomeTrack {
                            probe: None,
                            section: 4,
                            index: i,
                            line: row()
                                .flex_1()
                                .min_w_0()
                                .h(px(56.))
                                .px(px(8.))
                                .rounded_lg()
                                .cursor_pointer()
                                .gap_3()
                                .child(cover)
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().truncate().child(t.title.clone()))
                                        .when(!artist.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .opacity(0.65)
                                                    .child(artist.to_owned()),
                                            )
                                        }),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, _, _, cx| p.act(Action::Play(i), cx)),
                                ),
                        });
                    }
                    shelf = shelf.child(line);
                }
                feed = feed.child(block(elapsed, order, win).child(shelf));
                order += 1;
            }
        }
        if self.state.international {
            feed = self.home.browse.youtube_footer(feed, cx);
        }
        column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(inset))
            .child(top)
            .child(feed)
    }
}
impl Player {
    pub(super) fn home_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        match op {
            Op::Full(id) => self.open_full(id, cx),
            Op::PlayFull => {
                if let Some(f) = &s.home.full
                    && !f.tracks().is_empty()
                {
                    let tracks = f.tracks().to_vec();
                    self.play_set(tracks, 0, false, cx)
                }
            }
            Op::Reload => self.load_full(None, cx),
            Op::Date(i) => self.load_full(Some(i), cx),
            Op::CloseFull => {
                s.home.full = None;
                s.home.entered = None;
                s.batch = None;
                s.field = Default::default();
                self.refresh()
            }
            Op::International => {
                s.state.international = !s.state.international;
                s.state.prefs.apply_content(s.state.international);
                s.state.layout_open.clear();
                s.home.browse = Default::default();
                s.home.entered = None;
                s.save();
                if s.state.international {
                    s.load_youtube_home(cx)
                }
            }
            Op::MoreYoutube => s.load_youtube_home(cx),
            Op::Youtube(i) => {
                if let Some((id, title, cover, artist)) = s.home.browse.youtube_target(i) {
                    s.field = Default::default();
                    s.page = Page::Explore;
                    s.explore.home_detail(id, title, cover, artist, cx);
                    self.refresh()
                }
            }
            Op::Rank(original) => s.home.browse.rank(original),
            Op::Retry(id) => s.home.browse.retry(id),
            Op::Page(id, start) => s.home.browse.page(id, start),
            Op::Song(id, i) => {
                if let Some(tracks) = s.home.browse.tracks(id) {
                    self.play_set(tracks, i, false, cx)
                }
            }
            Op::Refresh => {
                s.home.browse = Default::default();
                s.home.entered = None;
                if !s.state.international {
                    s.load_daily(cx);
                }
                self.refresh();
            }
            Op::Panel(i) => s.home.panel = if s.home.panel == i { 0 } else { i },
            Op::Expand(key) => {
                if !s.state.layout_open.remove(key) {
                    s.state.layout_open.insert(key);
                }
            }
            Op::History => {
                s.state.remember_search = !s.state.remember_search;
                s.save()
            }
            Op::Move(group, from, to) => {
                s.state.move_section(group, from, to);
                s.save();
            }
            Op::ResetLayout => {
                s.home.browse.refilter();
                s.home.invalidate_library();
                s.state.home_order.clear();
                s.state.home_hidden.clear();
                s.save();
            }
            Op::Hide(key) => {
                s.home.browse.refilter();
                s.home.invalidate_library();
                if !s.state.home_hidden.iter().any(|v| v == key) {
                    s.state.home_hidden.push(key.into())
                } else {
                    s.state.home_hidden.retain(|k| k != key)
                }
                s.save();
            }
            Op::Band(i) => {
                if i != s.home.group {
                    s.home.swap = Some((s.home.group, Instant::now()));
                    s.home.group = i;
                }
            }
            Op::Daily(i) => {
                if s.cloud.session.is_none() {
                    return self.act(Action::Go(Page::Netease), cx);
                }
                if s.home.daily.is_empty() {
                    return s.load_daily(cx);
                }
                let songs = s.home.daily.clone();
                self.play_set(songs, i, false, cx)
            }
            Op::Station(id) => {
                let Some(api) = s.cloud.session.clone() else {
                    return self.act(Action::Go(Page::Netease), cx);
                };
                s.home.radio_request += 1;
                let request = s.home.radio_request;
                s.home.radio = Some(id);
                s.home.pending = true;
                let generation = s.generation;
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            cloud::runtime()?
                                .block_on(cloud::Cloud::home_batch(&api, Some(station(id))))
                        })
                        .await;
                    let _ = this.update(cx, |p, cx| {
                        let s = p.shell.as_mut().unwrap();
                        if s.home.radio_request != request {
                            return;
                        }
                        s.home.pending = false;
                        cx.notify();
                        if s.generation != generation {
                            s.home.radio = None;
                            return;
                        }
                        match result {
                            Ok(tracks) if !tracks.is_empty() => {
                                s.home.message.clear();
                                p.play_set(tracks, 0, false, cx)
                            }
                            _ => {
                                s.home.radio = None;
                                s.home.message = "私人漫游暂时没有可播放的歌".into()
                            }
                        }
                    });
                })
                .detach();
            }
        }
    }
}
