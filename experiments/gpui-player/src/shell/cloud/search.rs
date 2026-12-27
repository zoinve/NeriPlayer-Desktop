use super::*;

pub(super) const ROW_STRIDE: usize = 64 + 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::shell) enum SearchPreview {
    Empty,
    NetworkError,
    Scroll,
    Motion,
}

impl SearchPreview {
    pub(super) fn rows(self, offset: u32) -> Result<Vec<Entry>, String> {
        match self {
            Self::Empty => Ok(vec![]),
            Self::NetworkError => Err(ERROR.into()),
            Self::Motion => Ok(vec![Entry {
                id: 1,
                target: Some(Section::Playlist(1)),
                name: "沿海公路 · 午后歌单".into(),
                count: Some(32),
                ..Default::default()
            }]),
            Self::Scroll => {
                let count = if offset == 0 { browse::LIMIT } else { 8 };
                Ok((offset + 1..=offset + count)
                    .map(|n| Entry {
                        id: u64::from(n),
                        name: format!("海边的风 · {n:02}"),
                        artist: "夏日乐队".into(),
                        album: "沿海公路".into(),
                        ms: 180_000 + u64::from(n) * 1000,
                        ..Default::default()
                    })
                    .collect())
            }
        }
    }
}

// The smoke driver changes only the hover target. RenderOnce records the same
// transition samples that paint the chip, card lift and cover shadow.
#[derive(Default)]
struct HoverTrace {
    last: Option<f32>,
    middle: Option<f32>,
}
impl HoverTrace {
    fn record(&mut self, value: f32, on: bool) {
        assert!((0.0..=1.0).contains(&value));
        if let Some(last) = self.last {
            assert!(
                if on { value >= last } else { value <= last },
                "explore hover reversed: {last} -> {value}, target={on}"
            );
        }
        if value > 0.
            && value < 1.
            && self
                .middle
                .is_none_or(|old| (value - 0.5).abs() < (old - 0.5).abs())
        {
            self.middle = Some(value);
        }
        self.last = Some(value);
    }
}

struct ExploreMotion {
    step: usize,
    since: std::time::Instant,
    traces: std::cell::RefCell<[HoverTrace; 4]>,
}
impl Global for ExploreMotion {}
impl ExploreMotion {
    const NAMES: [&'static str; 4] = ["kind", "tag", "lift", "shadow"];

    fn target(&self, channel: usize) -> bool {
        // Baseline, kind on/off, tag on/off, card on/off.
        self.step == 1 + 2 * channel.min(2)
    }
    fn record(&self, channel: usize, value: f32) {
        self.traces.borrow_mut()[channel].record(value, self.target(channel));
    }
    fn advance(&mut self) -> bool {
        let step = self.step;
        let targets = [0, 1, 2, 3].map(|i| if self.target(i) { 1. } else { 0. });
        let traces = self.traces.get_mut();
        for (i, trace) in traces.iter().enumerate() {
            if trace.last != Some(targets[i]) {
                assert!(
                    self.since.elapsed() < Duration::from_secs(5),
                    "explore motion step={step} {} stalled at {:?}, expected {}",
                    Self::NAMES[i],
                    trace.last,
                    targets[i]
                );
                return false;
            }
        }
        for (i, trace) in traces.iter_mut().enumerate() {
            let middle = trace.middle.take();
            if step == 0 || i.min(2) != (step - 1) / 2 {
                continue;
            }
            let mid = middle.unwrap_or_else(|| {
                panic!(
                    "explore motion {} step={step}: no intermediate render frame",
                    Self::NAMES[i]
                )
            });
            println!(
                "PASS explore hover {} {} mid={mid:.5} final={}",
                Self::NAMES[i],
                if targets[i] == 1. { "on" } else { "off" },
                trace.last.unwrap()
            );
        }
        self.step += 1;
        self.since = std::time::Instant::now();
        step == 6
    }
}

impl Shell {
    pub(in crate::shell) fn preview_search(
        &mut self,
        mode: SearchPreview,
        cx: &mut Context<Player>,
    ) {
        let motion = mode == SearchPreview::Motion;
        if motion {
            if !self.smoke || std::env::var_os("NERI_EXPLOREMOTION_CAPTURE").is_none() {
                return;
            }
            cx.set_global(ExploreMotion {
                step: 0,
                since: std::time::Instant::now(),
                traces: Default::default(),
            });
        }
        self.comments.close();
        self.field = Default::default();
        self.batch = None;
        self.page = Page::Netease;
        let c = &mut self.cloud;
        c.close_playlist();
        if motion {
            c.query.clear();
            c.tag = 0;
        } else {
            c.query = "海边的风".into();
        }
        c.searched = c.query.clone();
        c.search_preview = Some(mode);
        c.start_page(Section::Search, 0, cx);
        cx.notify();
    }

    // Called by the smoke driver once per frame. Never call continue_search here:
    // only the virtual list's visible range may initiate the second request.
    pub(in crate::shell) fn search_preview_ready(&self, cx: &mut Context<Player>) -> bool {
        let c = &self.cloud;
        let Some(mode) = c.search_preview else {
            return false;
        };
        if self.page != Page::Netease || !self.motion.settled() || c.loading_since.is_some() {
            return false;
        }
        assert_eq!(c.load_failed, mode == SearchPreview::NetworkError);
        if mode == SearchPreview::Motion {
            assert!(self.smoke && c.rows.len() == 1);
            if cx.global_mut::<ExploreMotion>().advance() {
                cx.remove_global::<ExploreMotion>();
                return true;
            }
            cx.notify();
            return false;
        }
        if mode != SearchPreview::Scroll {
            assert!(c.rows.is_empty() && c.search_next.is_none());
            return true;
        }
        if c.search_next == Some(browse::LIMIT) {
            assert_eq!(c.rows.len(), browse::LIMIT as usize);
            c.search_scroll
                .scroll_to_item(browse::LIMIT as usize, ScrollStrategy::Bottom);
            cx.notify();
            return false;
        }
        assert!(c.search_next.is_none());
        assert_eq!(c.rows.len(), browse::LIMIT as usize + 8);
        assert!(c.rows.iter().enumerate().all(|(i, r)| r.id == i as u64 + 1));
        c.preview_appended_visible
    }
}

#[derive(gpui::IntoElement)]
struct HoverFill {
    key: &'static str,
    base: Option<u32>,
    color: u32,
    alpha: u8,
    body: Div,
}
impl gpui::RenderOnce for HoverFill {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(self.key, cx, |_, _| {
            (
                false,
                std::cell::RefCell::new(chrome::Transition::default()),
            )
        });
        let (hover, motion) = state.read(cx);
        let t = motion
            .borrow_mut()
            .sample(*hover, 150., [0.2, 0., 0., 1.], win);
        let opacity = f32::from(self.alpha) * t;
        let fill = match self.base {
            Some(base) => rgb(appearance::mix(base, self.color, opacity / 255.)),
            None => rgba(self.color << 8 | opacity as u32),
        };
        self.body
            .id(self.key)
            .bg(fill)
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh();
            })
    }
}

pub(super) const TAGS: [&str; 26] = [
    "全部",
    "流行",
    "影视原声",
    "华语",
    "怀旧",
    "摇滚",
    "ACG",
    "欧美",
    "清新",
    "夜晚",
    "儿童",
    "民谣",
    "日语",
    "浪漫",
    "学习",
    "韩语",
    "工作",
    "电子",
    "粤语",
    "舞曲",
    "伤感",
    "游戏",
    "下午茶",
    "治愈",
    "说唱",
    "轻音乐",
];

#[derive(gpui::IntoElement)]
struct Card(u64, Div, Div, bool);
impl gpui::RenderOnce for Card {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(("quality-hover", self.0 as usize), cx, |_, _| {
            (
                false,
                std::cell::RefCell::new(chrome::Transition::default()),
                std::cell::RefCell::new(chrome::Transition::default()),
            )
        });
        let (over, motion, shadow) = state.read(cx);
        let probe = if self.3 {
            cx.try_global::<ExploreMotion>()
        } else {
            None
        };
        let over = if self.3 {
            probe.is_some_and(|p| p.target(2))
        } else {
            *over
        };
        let t = motion
            .borrow_mut()
            .sample(over, 150., [0.2, 0., 0., 1.], win);
        let depth = shadow
            .borrow_mut()
            .sample(over, 220., [0.2, 0., 0., 1.], win);
        if let Some(probe) = probe {
            probe.record(2, t);
            probe.record(3, depth);
        }
        self.1
            .child(self.2.shadow(vec![BoxShadow {
                inset: false,
                offset: point(px(0.), px(2. + depth * 4.)),
                blur_radius: px(6. + depth * 10.),
                spread_radius: px(0.),
                color: rgba((24. + depth * 22.) as u32).into(),
            }]))
            .id(("quality-card", self.0 as usize))
            .relative()
            .top(px(-2. * t))
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh()
            })
    }
}
#[derive(gpui::IntoElement)]
struct Chip {
    key: usize,
    probe: bool,
    active: bool,
    fg: u32,
    muted: u32,
    surface: u32,
    accent: Option<u32>,
    body: Div,
}
impl gpui::RenderOnce for Chip {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::cell::RefCell;
        let state = win.use_keyed_state(("explore-chip", self.key), cx, |_, _| {
            (
                false,
                RefCell::new(chrome::Transition::default()),
                RefCell::new(chrome::Transition::default()),
            )
        });
        let (over, selection, hover) = state.read(cx);
        let curve = [0.2, 0., 0., 1.];
        let a = selection.borrow_mut().sample(self.active, 150., curve, win);
        let channel = match self.key {
            101 => Some(0), // inactive 歌单
            1 => Some(1),   // inactive 流行
            _ => None,
        };
        let probe = if self.probe {
            channel.zip(cx.try_global::<ExploreMotion>())
        } else {
            None
        };
        let over = if self.probe {
            probe.is_some_and(|(i, p)| p.target(i))
        } else {
            *over
        };
        let h = hover.borrow_mut().sample(over, 150., curve, win);
        if let Some((i, probe)) = probe {
            assert!(!self.active);
            probe.record(i, h);
        }
        let d = self
            .body
            .id(("search-chip", self.key))
            .font_weight(if self.active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            });
        let d = if let Some(accent) = self.accent {
            let base = appearance::mix(self.surface, self.fg, 0.06 * h * (1. - a));
            d.bg(rgb(appearance::mix(base, accent, 0.14 * a)))
                .shadow(vec![BoxShadow {
                    inset: true,
                    color: rgba(accent << 8 | (153. * a) as u32).into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.5),
                }])
        } else {
            let ink = appearance::mix(self.muted, self.fg, h);
            d.bg(rgba(self.fg << 8 | (255. * a + 20. * h * (1. - a)) as u32))
                .text_color(rgb(appearance::mix(ink, self.surface, a)))
        };
        d.on_hover(move |over, win, cx| {
            state.update(cx, |s, _| s.0 = *over);
            win.refresh()
        })
    }
}
impl Cloud {
    pub(super) fn near_search_end(&self, end: usize) -> bool {
        // ExploreView's 400px observer margin, including the 2px row gap.
        self.search_next.is_some()
            && self.loading_since.is_none()
            && !self.load_failed
            && self.rows.len().saturating_sub(end) <= 400usize.div_ceil(ROW_STRIDE)
    }

    pub(super) fn continue_search(&mut self, cx: &mut Context<Player>) {
        if let (Some(section), Some(offset)) = (self.section, self.search_next)
            && section.is_search()
            && self.loading_since.is_none()
            && self.query == self.searched
            && !self.searched.trim().is_empty()
        {
            // Keep request (the virtual list key) and detail's cover cache stable.
            self.fetch_page(section, offset, cx);
        }
    }

    pub(super) fn finish_search_page(
        &mut self,
        epoch: u64,
        request: u64,
        section: Section,
        offset: u32,
        result: Result<Vec<Entry>, String>,
    ) -> bool {
        if (self.epoch, self.request) != (epoch, request)
            || self.section != Some(section)
            || self.query != self.searched
            || self.loading_since.is_none()
            || self.search_next.unwrap_or(self.offset) != offset
        {
            return false;
        }
        self.loading_since = None;
        self.load_failed = result.is_err();
        match result {
            Ok(page) => {
                // Offset counts server rows, not unique entries in the displayed list.
                let full = page.len() >= browse::LIMIT as usize;
                let before = self.rows.len();
                let mut seen: HashSet<_> = self.rows.iter().map(|r| r.id).collect();
                self.rows
                    .extend(page.into_iter().filter(|r| seen.insert(r.id)));
                self.search_next = if full && self.rows.len() > before {
                    offset.checked_add(browse::LIMIT)
                } else {
                    None
                };
                self.message = format!("{} · {} 项", section.title(), self.rows.len());
            }
            Err(error) => self.message = error,
        }
        true
    }

    pub(super) fn search_footer(&self, accent: u32, cx: &mut Context<Player>) -> Div {
        let footer = row()
            .h(px(ROW_STRIDE as f32))
            .justify_center()
            .gap_3()
            .text_size(px(13.));
        if let Some(at) = self.loading_since {
            return footer.child(Self::spinner(at, accent));
        }
        if !self.load_failed {
            return footer;
        }
        let expected = (self.epoch, self.request, self.search_next);
        footer.child("加载更多失败").child(
            div()
                .cursor_pointer()
                .px_3()
                .py_1()
                .rounded_full()
                .text_color(rgb(accent))
                .hover(|d| d.bg(rgba(accent << 8 | 24)))
                .child("重试")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        let c = &mut p.shell.as_mut().unwrap().cloud;
                        if c.load_failed && (c.epoch, c.request, c.search_next) == expected {
                            c.continue_search(cx);
                            cx.notify();
                        }
                    }),
                ),
        )
    }

    pub(in crate::shell) fn verify_search_paging() {
        let limit = browse::LIMIT;
        let page = |start: u32| {
            (start..start + limit)
                .map(|id| Entry {
                    id: id.into(),
                    ..Default::default()
                })
                .collect::<Vec<_>>()
        };
        let mut c = Self {
            section: Some(Section::Search),
            searched: "test".into(),
            query: "test".into(),
            request: 7,
            loading_since: Some(std::time::Instant::now()),
            ..Default::default()
        };
        assert!(c.finish_search_page(0, 7, Section::Search, 0, Ok(page(1))));
        assert!(!c.near_search_end(1));
        assert!(c.near_search_end(limit as usize - 6));
        c.loading_since = Some(std::time::Instant::now());
        assert!(!c.near_search_end(limit as usize));
        assert!(!c.finish_search_page(0, 6, Section::Search, limit, Ok(vec![])));
        assert!(!c.finish_search_page(1, 7, Section::Search, limit, Ok(vec![])));
        assert!(!c.finish_search_page(0, 7, Section::Search, 0, Ok(vec![])));
        assert!(c.finish_search_page(0, 7, Section::Search, limit, Err(ERROR.into())));
        assert!(c.load_failed && !c.near_search_end(limit as usize));
        assert_eq!((c.rows.len(), c.search_next), (limit as usize, Some(limit)));
        c.loading_since = Some(std::time::Instant::now());
        assert!(c.finish_search_page(0, 7, Section::Search, limit, Ok(page(limit))));
        assert_eq!(c.rows.len(), (2 * limit - 1) as usize);
        assert_eq!((c.rows[0].id, c.search_next), (1, Some(2 * limit)));
        c.loading_since = Some(std::time::Instant::now());
        assert!(c.finish_search_page(0, 7, Section::Search, 2 * limit, Ok(vec![])));
        assert_eq!(c.rows.len(), (2 * limit - 1) as usize);
        assert!(c.search_next.is_none() && !c.load_failed);
        c.rows.clear();
        c.request += 1;
        c.loading_since = Some(std::time::Instant::now());
        assert!(c.finish_search_page(0, 8, Section::Search, 0, Err(ERROR.into())));
        assert!(c.rows.is_empty() && c.load_failed && c.search_next.is_none());
        c.loading_since = Some(std::time::Instant::now());
        assert!(c.finish_search_page(0, 8, Section::Search, 0, Ok(vec![])));
        assert!(c.rows.is_empty() && !c.load_failed && c.search_next.is_none());
        println!("PASS NetEase search prefetch, stale responses, retry, dedup and end");
    }

    pub(in crate::shell) fn select_tag(&mut self, i: usize, cx: &mut Context<Player>) {
        if i < TAGS.len() && self.searching() && self.searched.is_empty() {
            self.tag = i;
            self.page(self.section.unwrap(), 0, cx)
        }
    }
    pub(in crate::shell) fn discovery_ready(&self) -> bool {
        self.loading_since.is_none() && (self.rows.is_empty() || self.detail.art_ready())
    }
    fn discovery(
        &mut self,
        history: Option<Div>,
        probe: bool,
        width: f32,
        fg: u32,
        muted: u32,
        raised: u32,
        accent: u32,
        cx: &mut Context<Player>,
    ) -> impl IntoElement + use<> {
        let tags = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .children(TAGS.iter().enumerate().map(|(i, &label)| {
                Chip {
                    key: i,
                    probe,
                    active: i == self.tag,
                    fg,
                    muted,
                    surface: raised,
                    accent: None,
                    body: row()
                        .flex_none()
                        .h(px(32.))
                        .px(px(14.))
                        .text_size(px(13.))
                        .rounded_full()
                        .cursor_pointer()
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(Action::ExploreTag(i), cx)),
                        ),
                }
            }));
        let mut body = column()
            .id(("quality-grid", self.tag))
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .gap(px(22.))
            .pb(px(32.))
            .children(history)
            .child(tags);
        if let Some(at) = self.loading_since {
            return body.child(
                row()
                    .justify_center()
                    .py_6()
                    .child(Self::spinner(at, accent)),
            );
        }
        if self.rows.is_empty() {
            return body.child(
                row()
                    .justify_center()
                    .gap_3()
                    .child(if self.load_failed {
                        "精品歌单加载失败"
                    } else {
                        "暂无精品歌单"
                    })
                    .child(button("重试", false, Action::ExploreTag(self.tag), cx)),
            );
        }
        let cols = ((width + 18.) / 174.).floor().max(1.) as usize;
        let size = ((width + 18.) / cols as f32 - 18.).max(1.);
        for chunk in self.rows.chunks(cols) {
            let mut line = row().flex_none().gap(px(18.)).items_start();
            for item in chunk {
                let id = item.id;
                let cover = self.detail.art(item.cover.as_deref(), size, cx);
                line = line.child(Card(
                    id,
                    column()
                        .map(|d| menu::netease(d, Section::Playlist(id), cx))
                        .flex_none()
                        .w(px(size))
                        .cursor_pointer()
                        .pt(px(size))
                        .child(
                            div()
                                .mt(px(6.))
                                .truncate()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(item.name.clone()),
                        )
                        .when_some(item.count, |d, n| {
                            d.child(
                                div()
                                    .mt(px(2.))
                                    .opacity(0.68)
                                    .text_size(px(11.))
                                    .child(format!("{n} 首歌曲")),
                            )
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| {
                                p.act(Action::Load(Section::Playlist(id)), cx)
                            }),
                        ),
                    cover.absolute().top_0().left_0(),
                    probe,
                ));
            }
            body = body.child(line);
        }
        body
    }
    pub(in crate::shell) fn searching(&self) -> bool {
        self.section.is_some_and(Section::is_search)
    }
    pub(in crate::shell) fn search_loaded(&self) -> bool {
        self.searching() && !self.rows.is_empty() && self.detail.art_ready()
    }
}
impl Shell {
    pub(in crate::shell) fn record_search(&mut self, q: String) {
        if q.is_empty() || !self.state.remember_search {
            return;
        }
        self.state.search_history.retain(|old| old != &q);
        self.state.search_history.insert(0, q);
        self.state.search_history.truncate(20);
        self.save();
    }
    pub(in crate::shell) fn search_view(
        &mut self,
        width: f32,
        viewport: f32,
        cx: &mut Context<Player>,
    ) -> Div {
        use crate::shell::Action::*;
        use explore::Provider;
        let c = &self.cloud;
        let video = self.page == Page::Explore;
        let probe = self.smoke && !video && c.search_preview == Some(SearchPreview::Motion);
        let yt = video && self.explore.provider.youtube();
        let query = if video { &self.explore.query } else { &c.query };
        let kind = if video {
            input::Kind::Explore
        } else {
            input::Kind::Cloud
        };
        let editing = self.field.kind == Some(kind);
        let surface = if self.state.light { 0xedecf2 } else { 0x26262c };
        let (fg, muted, raised) = if self.state.light {
            (0x202027, 0x615e6b, 0xffffff)
        } else {
            (0xf5f5fa, 0xc5c2ce, 0x414149)
        };
        let inset = (viewport * 0.032).clamp(18., 44.).max((width - 1480.) / 2.);
        let inner = (width - 2. * inset).max(1.);
        let clear = || HoverFill {
            key: "search-clear",
            base: None,
            color: fg,
            alpha: 20,
            body: row()
                .flex_none()
                .size(px(32.))
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .text_color(rgb(muted))
                .child(symbol(76, 20.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| {
                        cx.stop_propagation();
                        p.act(ClearCloudSearch, cx)
                    }),
                ),
        };
        let mut field = row()
            .flex_none()
            .min_w_0()
            .gap(px(10.))
            .pl_4()
            .pr_2()
            .h(px(46.))
            .rounded_full()
            .text_size(px(14.))
            .child(symbol(27, 22.).flex_none().text_color(rgb(muted)));
        field = if editing {
            field
                .shadow(vec![
                    BoxShadow {
                        inset: false,
                        offset: point(px(0.), px(3.)),
                        blur_radius: px(10.),
                        spread_radius: px(0.),
                        color: rgba(0x00000024).into(),
                    },
                    BoxShadow {
                        inset: false,
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(2.),
                        color: rgb(self.state.accent()).into(),
                    },
                ])
                .child(self.field.view(self.focus.clone(), cx))
                .when(!self.field.value.is_empty(), |d| d.child(clear()))
        } else {
            field
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| p.act(Edit(kind), cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(query.is_empty(), |d| d.text_color(rgb(muted)))
                        .child(if query.is_empty() {
                            "搜索歌曲、歌手或专辑".into()
                        } else {
                            query.clone()
                        }),
                )
                .when(!query.is_empty(), |d| d.child(clear()))
        };
        let mut platforms = row()
            .rounded_full()
            .bg(rgb(surface))
            .gap(px(2.))
            .p(px(3.))
            .flex_none();
        for (page, name, action, selected) in [
            (Page::Netease, "网易云音乐", NeteaseTab, !video),
            (
                Page::BiliLibrary,
                "哔哩哔哩",
                VideoTab(Provider::Music),
                video && !yt,
            ),
            (
                Page::YoutubeLibrary,
                "YouTube Music",
                VideoTab(Provider::Youtube),
                yt,
            ),
        ] {
            platforms = platforms.child(library::LibraryTab {
                page,
                search: Some((name, action)),
                selected,
                surface: raised,
                fg,
                muted,
                accent: self.state.accent(),
                player: cx.weak_entity(),
            });
        }
        let mut view = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_4()
            .pt(px(22.))
            .px(px(inset))
            .child(
                row()
                    .flex_none()
                    .mb(px(2.))
                    .when(video && !self.explore.show_history(), |d| {
                        d.child(icon_button(42, false, SearchBack, cx))
                    })
                    .child(
                        div()
                            .text_size(px((inner * 0.034).clamp(26., 36.)))
                            .font_weight(FontWeight::BOLD)
                            .child("探索"),
                    ),
            )
            .child(HoverFill {
                key: "explore-search-field",
                base: Some(if editing { raised } else { surface }),
                color: fg,
                alpha: if editing { 0 } else { 13 },
                body: field,
            })
            .child(
                row()
                    .id("search-platforms")
                    .min_w_0()
                    .max_w_full()
                    .mb(px(-4.))
                    .flex_none()
                    .overflow_x_scroll()
                    .child(platforms),
            )
            .child(if video {
                self.explore.toolbar(cx)
            } else {
                row()
                    .flex_none()
                    .min_w_0()
                    .flex_wrap()
                    .gap_2()
                    .mb(px(2.))
                    .children(
                        [
                            Section::Search,
                            Section::FindLists,
                            Section::FindArtists,
                            Section::FindAlbums,
                        ]
                        .into_iter()
                        .zip([1, 6, 86, 85])
                        .enumerate()
                        .map(|(i, (kind, icon))| {
                            let active = c.section == Some(kind);
                            let accent = self.state.accent();
                            Chip {
                                key: 100 + i,
                                probe,
                                active,
                                fg,
                                muted,
                                surface,
                                accent: Some(accent),
                                body: row()
                                    .flex_none()
                                    .h(px(32.))
                                    .gap(px(6.))
                                    .pl(px(10.))
                                    .pr(px(14.))
                                    .rounded_full()
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .child(symbol(icon, 18.))
                                    .child(kind.title())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| p.act(Load(kind), cx)),
                                    ),
                            }
                        }),
                    )
            });
        if query.is_empty() && (!video || self.explore.show_history()) {
            let history = (!probe
                && self.state.remember_search
                && !self.state.search_history.is_empty())
            .then(|| {
                column()
                    .min_w_0()
                    .flex_none()
                    .gap(px(10.))
                    .child(
                        row()
                            .min_w_0()
                            .justify_between()
                            .text_size(px(14.))
                            .text_color(rgb(muted))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("搜索历史")
                            .child(HoverFill {
                                key: "clear-search-history",
                                base: None,
                                color: surface,
                                alpha: 255,
                                body: div()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(rgb(self.state.accent()))
                                    .child("清空搜索历史")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|p, _, _, cx| p.act(ClearSearchHistory, cx)),
                                    ),
                            }),
                    )
                    .child(row().flex_wrap().gap_2().children(
                        self.state.search_history.iter().enumerate().map(|(i, v)| {
                            Chip {
                                key: 200 + i,
                                probe: false,
                                active: false,
                                fg,
                                muted,
                                surface: raised,
                                accent: None,
                                body: row()
                                    .flex_none()
                                    .min_w_0()
                                    .h(px(32.))
                                    .px(px(14.))
                                    .max_w_full()
                                    .rounded_full()
                                    .text_size(px(13.))
                                    .cursor_pointer()
                                    .child(div().min_w_0().truncate().child(v.clone()))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| p.act(SearchHistory(i), cx)),
                                    ),
                            }
                        }),
                    ))
            });
            if !video {
                return view.child(self.cloud.discovery(
                    history,
                    probe,
                    inner,
                    fg,
                    muted,
                    raised,
                    self.state.accent(),
                    cx,
                ));
            }
            return view.when_some(history, |v, history| {
                v.child(
                    column()
                        .id("explore-history")
                        .min_h_0()
                        .min_w_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .pb(px(32.))
                        .child(history),
                )
            });
        }
        if video {
            return view;
        }
        if c.account.is_some() && (c.pending.is_some() || c.writing || !c.notice.is_empty()) {
            view = view.child(c.management(cx))
        }
        if c.rows.is_empty()
            && let Some(at) = c.loading_since
        {
            return view.child(
                row()
                    .justify_center()
                    .py(px(40.))
                    .child(Cloud::spinner(at, self.state.accent())),
            );
        }
        if c.rows.is_empty() {
            return view.child(
                column()
                    .items_center()
                    .py(px(40.))
                    .gap_2()
                    .text_size(px(14.))
                    .text_color(rgb(muted))
                    .child(symbol(27, 32.).opacity(0.4))
                    .child(if c.load_failed {
                        "搜索失败，请检查网络连接"
                    } else {
                        "没有找到相关结果"
                    })
                    .when(c.load_failed, |d| {
                        d.child(button(
                            "重试",
                            false,
                            Load(c.section.unwrap_or(Section::Search)),
                            cx,
                        ))
                    }),
            );
        }
        if self.batch.is_some() && c.song_count() > 0 {
            view = view.child(self.batch_toolbar(c.song_count(), cx))
        }
        c.results(view, None, Some(inner), None, cx)
    }
}
