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
    pub(super) full: Option<shelves::Full>,
    layout: layout::Motion,
    pub(super) browse: shelves::Browse,
    entered: Option<Instant>,
    panel: u8,
    group: usize,
    fan: chrome::Transition,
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
        .hover(|d| d.bg(rgba(0xffffff47)))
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
    fn radio_card(&self, cx: &mut Context<Player>) -> Div {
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
        let mut bands = row().gap_1().mt_3();
        for (i, (group, _)) in GROUPS.iter().enumerate() {
            bands = bands.child(
                row()
                    .flex_none()
                    .rounded_full()
                    .px_2()
                    .h(px(30.))
                    .cursor_pointer()
                    .when(i == h.group, |d| d.bg(rgba(0xffffff33)))
                    .hover(|d| d.bg(rgba(0xffffff27)))
                    .child(label("groups", group))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Action::Home(Op::Band(i)), cx)),
                    ),
            );
        }
        let stations = GROUPS[h.group].1.split_whitespace().collect::<Vec<_>>();
        let count = if stations.len() < 5 {
            stations.len()
        } else {
            stations.len().div_ceil(2)
        };
        let mut choices = column().gap_1().mt_2().flex_none();
        for chunk in stations.chunks(count) {
            choices = choices.child(row().gap_2().children(chunk.iter().map(|&key| {
                chip(
                    label("modes", key),
                    h.radio == Some(key),
                    Action::Home(Op::Station(key)),
                    cx,
                )
            })));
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
            .child(bands)
            .child(
                div()
                    .id(("stations", h.group))
                    .overflow_x_scroll()
                    .child(choices),
            )
    }
    fn daily_card(&self, spread: f32, width: f32, cx: &mut Context<Player>) -> impl IntoElement {
        let h = &self.home;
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
                p.shell.as_mut().unwrap().home.hover = *hover;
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
        let size = ((width - 190.) / 2.).clamp(70., 132.);
        let step = (40. + spread * 12.) * size / 132.;
        for i in (0..3).rev() {
            let n = i as f32;
            let side = size * (1. - n * (0.08 - spread * 0.03));
            let mut face = row()
                .absolute()
                .right(px(26. + (2. - n) * step + (size - side) / 2.))
                .top(px(112. - side / 2. - n))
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
            if i < h.daily.len() {
                face = face.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| p.act(Action::Home(Op::Daily(i)), cx)),
                )
            }
            card = card.child(face);
        }
        card.child(
            column()
                .relative()
                .h_full()
                .w(px((width - size - 2. * step - 58.).max(122.)))
                .child(heading("每日推荐"))
                .child(div().mt_2().opacity(0.8).child("根据你的音乐口味生成"))
                .child(div().mt_2().truncate().child(note.to_owned()))
                .child(
                    row()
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
                        .truncate()
                        .opacity(0.7)
                        .child("搜索歌曲、歌手或专辑"),
                )
                .child(div().text_size(px(11.)).opacity(0.7).child("Ctrl F"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Action::Edit(input::Kind::Cloud), cx)),
                )
        };
        let top = row().flex_none().h(px(48.)).child(search).child(
            row()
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
        while pos < ids.len() {
            let start = pos;
            let id = ids[pos];
            pos += 1;
            if id < 2 {
                let wide = space >= 860. && ids.get(pos).is_some_and(|&v| v < 2);
                if wide {
                    pos += 1
                }
                let mut features = if wide { row() } else { column() }.gap(px(20.));
                for &feature in &ids[start..pos] {
                    if feature == 0 {
                        features =
                            features.child(self.radio_card(cx).when(!wide, |d| d.flex_none()))
                    } else {
                        features = features.child(div().min_w_0().when(wide, |d| d.flex_1()).child(
                            self.daily_card(fan, if wide { (space - 20.) / 2. } else { space }, cx),
                        ))
                    }
                }
                feed = feed.child(block(elapsed, start, win).child(features));
                continue;
            }
            if id != 4 {
                while pos < ids.len() && ids[pos] >= 2 && ids[pos] != 4 {
                    pos += 1
                }
                feed = self.render_shelves(feed, &ids[start..pos], start, space, elapsed, win, cx);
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
                        line = line.child(
                            row()
                                .flex_1()
                                .min_w_0()
                                .h(px(56.))
                                .px_2()
                                .rounded_lg()
                                .cursor_pointer()
                                .hover(|d| d.bg(rgba(0x9999aa22)))
                                .child(
                                    row()
                                        .size(px(44.))
                                        .rounded_lg()
                                        .bg(rgba(0x9988cc35))
                                        .justify_center()
                                        .child(symbol(1, 20.)),
                                )
                                .child(
                                    column()
                                        .min_w_0()
                                        .child(div().truncate().child(t.title.clone()))
                                        .child(
                                            div().truncate().opacity(0.65).child(t.artist.clone()),
                                        ),
                                )
                                .child(div().ml_auto().child(symbol(14, 20.)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, _, _, cx| p.act(Action::Play(i), cx)),
                                ),
                        );
                    }
                    shelf = shelf.child(line);
                }
                feed = feed.child(block(elapsed, start, win).child(shelf));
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
            Op::Band(i) => s.home.group = i,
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
