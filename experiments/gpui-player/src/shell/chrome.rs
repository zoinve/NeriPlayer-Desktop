use super::*;
use std::time::Instant;

const STANDARD: [f32; 4] = [0.2, 0., 0., 1.];
const SOFT: [f32; 4] = [0.28, 0.5, 0.08, 1.];
const OUT: [f32; 4] = [0., 0., 0.58, 1.];
const POP: [f32; 4] = [0.43, 1.53, 0.04, 0.96];

// CSS cubic-bezier uses elapsed time as x, not as the curve parameter.
pub(crate) fn ease(x: f32, [x1, y1, x2, y2]: [f32; 4]) -> f32 {
    if x <= 0. || x >= 1. {
        return x.clamp(0., 1.);
    }
    let cubic = |t: f32, a: f32, b: f32| 3. * (1. - t) * t * ((1. - t) * a + t * b) + t * t * t;
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let t = (lo + hi) * 0.5;
        if cubic(t, x1, x2) < x { lo = t } else { hi = t }
    }
    cubic((lo + hi) * 0.5, y1, y2)
}
#[derive(Default)]
pub(super) struct Transition {
    start: Option<Instant>,
    from: f32,
    to: f32,
}
impl Transition {
    pub(super) fn sample(
        &mut self,
        target: bool,
        ms: f32,
        curve: [f32; 4],
        win: &mut Window,
    ) -> f32 {
        self.value(if target { 1. } else { 0. }, ms, curve, win)
    }
    pub(super) fn value(&mut self, next: f32, ms: f32, curve: [f32; 4], win: &mut Window) -> f32 {
        let now = Instant::now();
        let Some(start) = self.start else {
            self.start = Some(now);
            self.from = next;
            self.to = next;
            return next;
        };
        let t = now.duration_since(start).as_secs_f32() * 1000. / ms;
        let value = if t >= 1. || self.from == self.to {
            self.to
        } else {
            win.request_animation_frame();
            self.from + (self.to - self.from) * ease(t, curve)
        };
        if self.to != next {
            self.from = value;
            self.to = next;
            self.start = Some(now);
            win.request_animation_frame();
        }
        value
    }
}
#[derive(Default)]
pub(super) struct Motion {
    pub scan_banner: Transition,
    route: Option<(u8, Instant)>,
    leaving: Option<(Page, Instant)>,
    rail: Transition,
    rail_pending: bool,
    pub resizing: bool,
    labels: Transition,
    selection: Transition,
    selection_alpha: Transition,
    settings_alpha: Transition,
    nav_hover: Option<Page>,
    nav_pressed: Option<Page>,
    nav_scales: [Transition; NAV.len() + 1],
    nav_colors: [[Transition; 2]; NAV.len() + 1],
    nav_hovers: [Transition; NAV.len() + 1],
    volume: MiniVolume,
    play: Transition,
    pub play_hover: bool,
}
#[derive(Default)]
struct MiniVolume {
    hover: bool,
    slider_hover: bool,
    dragging: bool,
    edit: Option<VolumeEdit>,
    committed: Option<(Instant, u8, u8)>,
    position: f32,
    drawer: Transition,
    fade: Transition,
    background: Transition,
    time: Transition,
    thumb: Transition,
    width: f32,
    opacity: f32,
    tint: f32,
    diameter: f32,
}

struct VolumeEdit {
    focus: FocusHandle,
    draft: String,
    selected: bool,
    invalid: bool,
}
impl MiniVolume {
    fn frame(&mut self, available: f32, volume: u8, win: &mut Window) -> f32 {
        self.position = volume as f32;
        // EditableRangeValue animates only the visual track after numeric entry.
        if let Some((start, from, to)) = self.committed {
            let t = start.elapsed().as_secs_f32() / 0.240;
            if t < 1. && to == volume && !self.dragging {
                self.position += (from as f32 - to as f32) * (1. - t).powi(3);
                win.request_animation_frame();
            } else {
                self.committed = None;
            }
        }
        if available <= 980.
            || self
                .edit
                .as_ref()
                .is_some_and(|edit| !edit.focus.is_focused(win))
        {
            self.edit = None;
        }
        if !win.is_window_active() {
            self.dragging = false;
            self.hover = false;
            self.slider_hover = false;
        }
        let open = self.hover || self.dragging || self.edit.is_some();
        let width = if available <= 980. {
            82.
        } else if self.edit.is_some() {
            174.
        } else {
            158.
        };
        self.width = self
            .drawer
            .value(if open { width } else { 0. }, 320., SOFT, win);
        self.opacity = self.fade.sample(open, 160., OUT, win);
        self.tint = self.background.sample(open, 180., OUT, win);
        let scale = if self.dragging {
            1.35
        } else if open && self.slider_hover {
            1.15
        } else {
            1.
        };
        self.diameter = 12. * self.thumb.value(scale, 220., POP, win);
        // The time and drawer have independent transitions in MiniPlayer.vue.
        self.time.sample(open, 140., OUT, win)
    }
}
pub(super) struct Frame {
    pub sidebar: f32,
    pub layout_sidebar: f32,
    pub label: f32,
    pub volume: f32,
    pub play_size: f32,
}
impl Motion {
    pub fn category_switched(&mut self, key: u8) {
        // Category changes have their own opacity transition, without a page slide.
        self.route = Some((key, Instant::now() - Duration::from_secs(1)));
    }
    pub fn navigate(&mut self, page: Page) {
        // Retarget an in-flight out-in transition without restarting the fade.
        if let Some((target, _)) = &mut self.leaving {
            *target = page;
        } else {
            self.leaving = Some((page, Instant::now()));
        }
    }
    pub fn destination(&mut self) -> Option<Page> {
        if self
            .leaving
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(90))
        {
            // A redirect can resolve to the same key as the outgoing page.
            if let Some((_, at)) = &mut self.route {
                *at = Instant::now();
            }
            return self.leaving.take().map(|(page, _)| page);
        }
        None
    }
    pub fn settled(&self) -> bool {
        self.leaving.is_none()
            && self
                .route
                .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(460))
    }
    pub fn page(&mut self, key: u8, win: &mut Window) -> (f32, f32) {
        let now = Instant::now();
        let (last, at) = self
            .route
            .get_or_insert((key, now - Duration::from_secs(1)));
        if *last != key {
            *last = key;
            *at = now;
            self.leaving = None;
        }
        let ms = now.duration_since(*at).as_secs_f32() * 1000.;
        if ms < 460. || self.leaving.is_some() {
            win.request_animation_frame();
        }
        let alpha = self.leaving.map_or_else(
            || ease(ms / 260., OUT),
            |(_, start)| {
                let before = start.saturating_duration_since(*at).as_secs_f32();
                ease(before / 0.26, OUT)
                    * (1.
                        - ease(
                            now.duration_since(start).as_secs_f32() / 0.09,
                            [0.42, 0., 1., 1.],
                        ))
            },
        );
        (alpha, 14. * (1. - ease(ms / 460., SOFT)))
    }
    pub fn frame(&mut self, compact: bool, width: f32, volume: u8, win: &mut Window) -> Frame {
        let layout_sidebar = if compact {
            68.
        } else {
            width.clamp(188., 340.)
        };
        if self.resizing {
            self.rail = Transition::default();
            self.rail_pending = false;
        }
        // sidebarMotion.ts starts the clock after the first heavy layout frame.
        if self.rail_pending {
            self.rail.start = Some(Instant::now());
        }
        self.rail_pending = self.rail.start.is_some() && self.rail.to != layout_sidebar;
        let sidebar = self.rail.value(layout_sidebar, 260., STANDARD, win);
        Frame {
            sidebar,
            layout_sidebar,
            label: self.labels.sample(!compact, 180., STANDARD, win),
            volume: self.volume.frame(
                f32::from(win.viewport_size().width) - layout_sidebar,
                volume,
                win,
            ),
            play_size: 46. * (1. + 0.07 * self.play.sample(self.play_hover, 300., POP, win)),
        }
    }
}

const NAV: [Page; 11] = [
    Page::Home,
    Page::Explore,
    Page::Library,
    Page::Recent,
    Page::Downloads,
    Page::Stats,
    Page::Server,
    Page::Together,
    Page::Queue,
    Page::Favorites,
    Page::Lists,
];

impl Shell {
    pub(super) fn navigation(
        &mut self,
        frame: &Frame,
        key: u8,
        [fg, muted, line]: [u32; 3],
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> (Stateful<Div>, Stateful<Div>) {
        let compact = frame.layout_sidebar == 68.;
        let height = if compact { 42. } else { 38. };
        let size = if compact { 23. } else { 20. };
        let accent = self.state.accent();
        let text = self.state.appearance.text_factor();
        let motion = &mut self.motion;
        let selected = match motion.leaving.map_or(self.page, |(target, _)| target) {
            Page::Netease if motion.leaving.is_none() && self.cloud.searching() => Page::Explore,
            Page::Netease | Page::BiliLibrary | Page::Collections | Page::YoutubeLibrary => {
                Page::Library
            }
            page => page,
        };
        let mut links = column()
            .id("navigation")
            .relative()
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .gap(px(2.));
        // Measure the target in scroll-content coordinates, including both divider gaps.
        let mut top = 0.;
        let mut target = None;
        for page in NAV {
            if matches!(page, Page::Recent | Page::Favorites) {
                top += 23.;
            }
            if page == selected {
                target = Some(top);
                break;
            }
            top += height + 2.;
        }
        let show = target.is_some();
        if show && (motion.selection_alpha.to == 0. || frame.sidebar != frame.layout_sidebar) {
            motion.selection = Transition::default();
            motion.selection_alpha = Transition::default();
        }
        let alpha = motion.selection_alpha.sample(show, 160., OUT, win);
        if alpha > 0. {
            let y = motion
                .selection
                .value(target.unwrap_or(motion.selection.to), 380., SOFT, win);
            links = links.child(
                div()
                    .absolute()
                    .top(px(y))
                    .left_0()
                    .w_full()
                    .h(px(height))
                    .rounded(px(12.))
                    .bg(rgba(accent << 8 | 0x24))
                    .opacity(alpha),
            );
        }
        let settings = selected == Page::Settings;
        if settings {
            motion.settings_alpha = Transition::default();
        }
        let footer_alpha = motion.settings_alpha.sample(settings, 160., OUT, win);
        let mut item = |index: usize, page: Page| {
            let active = page == selected;
            let hovered = motion.nav_hover == Some(page);
            let pressed = motion.nav_pressed == Some(page);
            let icon_size =
                size * (1. - 0.14 * motion.nav_scales[index].sample(pressed, 280., POP, win));
            let [focus, over] = &mut motion.nav_colors[index];
            let ink = appearance::mix(
                appearance::mix(muted, fg, over.sample(hovered, 180., OUT, win)),
                accent,
                focus.sample(active, 180., OUT, win),
            );
            // GlidePill shows immediately and only fades on leaving the group.
            if motion.nav_hover.is_some() {
                motion.nav_hovers[index] = Transition::default();
            }
            let hover = motion.nav_hovers[index].sample(hovered, 140., OUT, win);
            let target = if page == Page::Library {
                Page::Netease
            } else {
                page
            };
            let d = row();
            #[cfg(all(windows, debug_assertions))]
            let d = live::control(d, Action::Go(target));
            d.id(("nav-row", index))
                .flex_none()
                .h(px(height))
                .rounded(px(12.))
                .px(px(12.))
                .gap(px(12.))
                .overflow_hidden()
                .text_size(px(13.5 * text))
                .text_color(rgb(ink))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .cursor_pointer()
                .when(page == Page::Settings && footer_alpha > 0., |d| {
                    d.bg(rgba(accent << 8 | (36. * footer_alpha) as u32))
                })
                .when(hover > 0. && !active, |d| {
                    d.bg(rgba((line & !0xff) | ((line & 0xff) as f32 * hover) as u32))
                })
                .child(row().flex_none().size(px(size)).justify_center().child(
                    if page == Page::Favorites {
                        song_row::heart_image(true, self.state.light, icon_size)
                    } else {
                        symbol(page.symbol(), icon_size)
                    },
                ))
                .when(frame.label > 0., |d| {
                    d.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .opacity(frame.label)
                            .child(preferences::tr(page.name())),
                    )
                })
                .on_hover(cx.listener(move |p, over: &bool, _, cx| {
                    let motion = &mut p.shell.as_mut().unwrap().motion;
                    if !*over && motion.nav_pressed == Some(page) {
                        motion.nav_pressed = None;
                    }
                    let hover = &mut motion.nav_hover;
                    if *over || *hover == Some(page) {
                        *hover = over.then_some(page);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        if p.shell
                            .as_mut()
                            .unwrap()
                            .motion
                            .nav_pressed
                            .take()
                            .is_some()
                        {
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        if target == Page::Queue {
                            return p.act(Action::ToggleQueue, cx);
                        }
                        let motion = &mut p.shell.as_mut().unwrap().motion;
                        motion.nav_pressed = Some(page);
                        cx.notify();
                        if key != target as u8 || motion.leaving.is_some() {
                            motion.navigate(target);
                        } else if page != Page::Explore {
                            p.act(Action::Go(target), cx);
                        }
                    }),
                )
        };
        for (index, page) in NAV.into_iter().enumerate() {
            if matches!(page, Page::Recent | Page::Favorites) {
                links = links.child(
                    div()
                        .flex_none()
                        .mx_3()
                        .my(px(10.))
                        .h(px(1.))
                        .bg(rgba(line)),
                );
            }
            links = links.child(item(index, page));
        }
        (links, item(NAV.len(), Page::Settings))
    }

    fn mini_volume_label(&self, accent: u32, cx: &mut Context<Player>) -> Div {
        let label = row()
            .flex_none()
            .gap(px(4.))
            .h(px(24.))
            .text_size(px(12. * self.state.appearance.text_factor()))
            .font_weight(FontWeight::MEDIUM);
        let Some(edit) = &self.motion.volume.edit else {
            return label
                .w(px(28.))
                .justify_end()
                .cursor_text()
                .child(self.state.volume.to_string())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, win, cx| {
                        cx.stop_propagation();
                        let focus = cx.focus_handle();
                        win.focus(&focus, cx);
                        let s = p.shell.as_mut().unwrap();
                        s.motion.volume.edit = Some(VolumeEdit {
                            focus,
                            draft: s.state.volume.to_string(),
                            selected: true,
                            invalid: false,
                        });
                        cx.notify();
                    }),
                );
        };
        let invalid = edit.invalid;
        label
            .w(px(68.))
            .track_focus(&edit.focus)
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, win, cx| {
                cx.stop_propagation();
                let Some(edit) = &mut p.shell.as_mut().unwrap().motion.volume.edit else {
                    return;
                };
                match e.keystroke.key.as_str() {
                    "enter" | "return" | "numpadenter" | "tab" => {
                        p.finish_mini_volume(true, win, cx)
                    }
                    "escape" => p.finish_mini_volume(false, win, cx),
                    "a" if e.keystroke.modifiers.control => edit.selected = true,
                    k if k == "backspace"
                        || k == "delete"
                        || (k.len() == 1 && k.as_bytes()[0].is_ascii_digit()) =>
                    {
                        if std::mem::take(&mut edit.selected) {
                            edit.draft.clear();
                        }
                        edit.invalid = false;
                        if k == "backspace" {
                            edit.draft.pop();
                        } else if k != "delete" && edit.draft.len() < 3 {
                            edit.draft.push_str(k);
                        }
                    }
                    _ => return,
                }
                cx.notify();
            }))
            .on_mouse_down_out(cx.listener(|p, _, win, cx| p.finish_mini_volume(true, win, cx)))
            .child(
                row()
                    .w(px(40.))
                    .h_full()
                    .justify_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(if invalid { 0xe34b56 } else { accent }))
                    .child(if edit.selected {
                        div().bg(rgba(accent << 8 | 90)).child(edit.draft.clone())
                    } else {
                        div().child(format!("{}│", edit.draft))
                    }),
            )
            .child(
                row()
                    .size(px(24.))
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .bg(rgb(accent))
                    .text_color(rgb(if self.state.light { 0xffffff } else { 0x141416 }))
                    .child(symbol(77, 15.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, win, cx| p.finish_mini_volume(true, win, cx)),
                    ),
            )
    }

    pub(super) fn volume_control(
        &self,
        available: f32,
        time_fade: f32,
        accent: u32,
        cx: &mut Context<Player>,
    ) -> impl IntoElement {
        let v = &self.motion.volume;
        let track = if available <= 980. {
            62.
        } else if v.edit.is_some() {
            72.
        } else {
            96.
        };
        let ink = if self.state.light {
            0x1d1d1f_u32
        } else {
            0xf2f2f5
        };
        let amount = self.state.volume;
        // Match the native range input: the thumb centre travels between two 6px insets.
        let travel = track - 12.;
        let center = 6. + travel * v.position / 100.;
        let origin = std::rc::Rc::new(std::cell::Cell::new(0_f32));
        let measure = origin.clone();
        let drag = cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
            if e.dragging() && p.shell.as_ref().unwrap().motion.volume.dragging {
                p.set_mini_volume((f32::from(e.position.x) - measure.get() - 6.) / travel, cx);
            }
        });
        let release =
            |p: &mut Player, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Player>| {
                if std::mem::take(&mut p.shell.as_mut().unwrap().motion.volume.dragging) {
                    cx.notify();
                }
            };
        let measured = origin.clone();
        let slider = row()
            .id("mini-volume-slider")
            .relative()
            .flex_none()
            .w(px(track))
            .h(px(24.))
            .mr(px(6.))
            .cursor_pointer()
            .on_hover(cx.listener(|p, hover: &bool, _, cx| {
                p.shell.as_mut().unwrap().motion.volume.slider_hover = *hover;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                    p.shell.as_mut().unwrap().motion.volume.dragging = true;
                    p.set_mini_volume((f32::from(e.position.x) - origin.get() - 6.) / travel, cx);
                    cx.notify();
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b: Bounds<Pixels>, _, win, _| {
                        measured.set(b.origin.x.into());
                        // Keep tracking a drag past the ends of the slider.
                        win.on_mouse_event(move |e: &MouseMoveEvent, phase, win, cx| {
                            if phase == DispatchPhase::Capture && e.dragging() {
                                drag(e, win, cx);
                            }
                        });
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded_full()
                    .bg(rgba(ink << 8 | 0x24))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(accent))
                            .w(relative(v.position / 100.)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(center - v.diameter * 0.5))
                    .top(px(12. - v.diameter * 0.5))
                    .size(px(v.diameter))
                    .rounded_full()
                    .bg(rgb(accent)),
            );
        let mute = row();
        #[cfg(all(windows, debug_assertions))]
        let mute = live::control(mute, Action::Mute);
        row()
            .id("volume-control")
            .flex_none()
            .gap_0()
            .rounded_full()
            .bg(rgba(ink << 8 | (v.tint * 15.).round() as u32))
            .on_scroll(cx.listener(|p, e: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let dy = f32::from(e.delta.pixel_delta(px(1.)).y);
                if dy != 0. {
                    p.act(Action::Volume(if dy > 0. { 5 } else { -5 }), cx);
                }
            }))
            .on_hover(cx.listener(|p, hover: &bool, _, cx| {
                p.shell.as_mut().unwrap().motion.volume.hover = *hover;
                cx.notify()
            }))
            .when(v.width > 0., |r| {
                r.child(
                    row()
                        .flex_none()
                        .gap(px(12.))
                        .overflow_hidden()
                        .justify_end()
                        .opacity(v.opacity)
                        .w(px(v.width))
                        .when(available > 980., |d| {
                            d.child(self.mini_volume_label(accent, cx))
                        })
                        .child(slider),
                )
            })
            .child(
                mute.flex_none()
                    .size(px(36.))
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .when(time_fade > 0., |d| d.text_color(rgb(ink)))
                    .child(symbol(
                        match amount {
                            0 => 20,
                            1..=49 => 60,
                            _ => 19,
                        },
                        20.,
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| p.act(Action::Mute, cx)),
                    ),
            )
    }
}

impl Player {
    fn set_mini_volume(&mut self, ratio: f32, cx: &mut Context<Self>) {
        let value = (100. * ratio.clamp(0., 1.)).round() as i16;
        let delta = value - self.shell.as_ref().unwrap().state.volume as i16;
        if delta != 0 {
            self.act(Action::Volume(delta), cx);
        }
    }

    fn finish_mini_volume(&mut self, commit: bool, win: &mut Window, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let Some(edit) = &mut s.motion.volume.edit else {
            return;
        };
        let next = edit.draft.parse::<u16>().ok();
        if commit && next.is_none_or(|n| n > 100) {
            edit.invalid = true;
            edit.selected = true;
            win.focus(&edit.focus, cx);
            cx.notify();
            return;
        }
        if edit.focus.is_focused(win) {
            win.focus(&s.focus, cx);
        }
        s.motion.volume.edit = None;
        if commit && let Some(n) = next {
            s.motion.volume.committed =
                (s.state.volume != n as u8).then(|| (Instant::now(), s.state.volume, n as u8));
            self.set_mini_volume(n as f32 / 100., cx);
        }
        cx.notify();
    }
}
