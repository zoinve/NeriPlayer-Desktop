use super::*;
use std::time::Instant;

// CSS cubic-bezier uses elapsed time as x, not as the curve parameter.
pub(super) fn ease(x: f32, [x1, y1, x2, y2]: [f32; 4]) -> f32 {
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
        let now = Instant::now();
        let next = if target { 1. } else { 0. };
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
    route: Option<(u8, Instant)>,
    leaving: Option<(Page, Instant)>,
    rail: Transition,
    drawer: Transition,
    play: Transition,
    progress: Transition,
    pub volume_hover: bool,
    pub play_hover: bool,
    pub seeking: bool,
}
pub(super) struct Frame {
    pub sidebar: f32,
    pub label: f32,
    pub volume: f32,
    pub play_size: f32,
    pub progress: f32,
}
impl Motion {
    pub fn navigate(&mut self, page: Page) {
        self.leaving = Some((page, Instant::now()));
    }
    pub fn destination(&mut self) -> Option<Page> {
        if self
            .leaving
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(90))
        {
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
        }
        let ms = now.duration_since(*at).as_secs_f32() * 1000.;
        if ms < 460. || self.leaving.is_some() {
            win.request_animation_frame();
        }
        let exit = self.leaving.map_or(1., |(_, start)| {
            1. - ease(
                (start.elapsed().as_secs_f32() / 0.09).min(1.),
                [0.42, 0., 1., 1.],
            )
        });
        let alpha = if ms >= 260. {
            1.
        } else {
            ease(ms / 260., [0., 0., 0.58, 1.])
        };
        let offset = if ms >= 460. {
            0.
        } else {
            14. * (1. - ease(ms / 460., [0.28, 0.5, 0.08, 1.]))
        };
        (alpha * exit, offset)
    }
    pub fn frame(&mut self, compact: bool, win: &mut Window) -> Frame {
        let label = self.rail.sample(!compact, 260., [0.2, 0., 0., 1.], win);
        Frame {
            sidebar: 68. + 160. * label,
            label,
            volume: self
                .drawer
                .sample(self.volume_hover, 320., [0.28, 0.5, 0.08, 1.], win),
            play_size: 46.
                * (1.
                    + 0.07
                        * self
                            .play
                            .sample(self.play_hover, 300., [0.43, 1.53, 0.04, 0.96], win)),
            progress: 3.
                + 3. * self
                    .progress
                    .sample(self.seeking, 220., [0.28, 0.5, 0.08, 1.], win),
        }
    }
}

impl Shell {
    pub(super) fn volume_control(
        &self,
        available: f32,
        drawer: f32,
        accent: u32,
        cx: &mut Context<Player>,
    ) -> impl IntoElement {
        let track = if available > 980. { 96. } else { 62. };
        let right = 16.
            + 38.
                * (1.
                    + if available > 800. { 2. } else { 0. }
                    + if available > 860. { 1. } else { 0. });
        let amount = self.state.volume;
        let change = move |p: &mut Player, x: Pixels, w: &Window, cx: &mut Context<Player>| {
            let end = f32::from(w.viewport_size().width) - right - 36.;
            let value = ((1. - (end - f32::from(x)) / track) * 100.)
                .round()
                .clamp(0., 100.) as i16;
            let old = p.shell.as_ref().unwrap().state.volume as i16;
            if value != old {
                p.act(Action::Volume(value - old), cx)
            }
        };
        row()
            .id("volume-control")
            .flex_none()
            .gap_0()
            .rounded_full()
            .on_hover(cx.listener(|p, hover: &bool, _, cx| {
                p.shell.as_mut().unwrap().motion.volume_hover = *hover;
                cx.notify()
            }))
            .when(drawer > 0., |r| {
                r.bg(rgba(0x9988cc19)).child(
                    row()
                        .gap_3()
                        .overflow_hidden()
                        .justify_end()
                        .opacity(drawer)
                        .w(px(drawer * if available > 980. { 152. } else { 76. }))
                        .when(available > 980., |d| {
                            d.child(div().text_size(px(12.)).child(format!("{amount}")))
                        })
                        .child(
                            row()
                                .flex_none()
                                .w(px(track))
                                .h(px(32.))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                                        change(p, e.position.x, w, cx)
                                    }),
                                )
                                .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, w, cx| {
                                    if e.dragging() {
                                        change(p, e.position.x, w, cx)
                                    }
                                }))
                                .child(
                                    div()
                                        .h(px(4.))
                                        .w_full()
                                        .rounded_full()
                                        .bg(rgba(0x9988cc50))
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .bg(rgb(accent))
                                                .w(relative(amount as f32 / 100.)),
                                        ),
                                ),
                        ),
                )
            })
            .child(icon_button(
                if amount == 0 { 20 } else { 19 },
                false,
                Action::Mute,
                cx,
            ))
    }
}
