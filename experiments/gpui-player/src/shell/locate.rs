use super::*;
use std::time::Instant;

impl Shell {
    pub(super) fn locate_index(&self, filtered: Option<&[usize]>) -> Option<usize> {
        if self.batch.is_some()
            || !matches!(
                self.page,
                Page::Lists
                    | Page::Library
                    | Page::Favorites
                    | Page::Recent
                    | Page::WeekHot
                    | Page::MonthHot
            )
        {
            return None;
        }
        let current = self.current.as_ref()?;
        let index = self
            .visible
            .iter()
            .position(|&i| self.tracks.get(i).is_some_and(|t| &t.url == current))?;
        match filtered {
            Some(rows) => rows.iter().position(|i| *i == index),
            None => Some(index),
        }
    }
}

#[derive(gpui::IntoElement)]
pub(super) struct Tracks(usize, Option<usize>, u32, UniformList);
impl Tracks {
    pub(super) fn new(key: usize, index: Option<usize>, accent: u32, list: UniformList) -> Self {
        Self(key, index, accent, list)
    }
}
struct Motion {
    handle: UniformListScrollHandle,
    fade: chrome::Transition,
    flight: Option<(usize, Instant, f32)>,
}
impl gpui::RenderOnce for Tracks {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(key, index, accent, list) = self;
        let state = win.use_keyed_state(("locate-list", key), cx, |_, _| Motion {
            handle: UniformListScrollHandle::new(),
            fade: Default::default(),
            flight: None,
        });
        let handle = state.read(cx).handle.clone();
        let scroll = handle.0.borrow().base_handle.clone();
        let height = f32::from(scroll.bounds().size.height);
        let mut offset = f32::from(scroll.offset().y);
        let mut pulse = 0.;
        // The scan view has an extra line for the file path.
        let stride = if key == Page::Library as usize {
            68.
        } else {
            56.
        };
        let center = index.map_or(0., |n| (n as f32 + 0.5) * stride);
        let alpha = state.update(cx, |motion, _| {
            if let Some((row, start, from)) = motion.flight {
                let elapsed = start.elapsed().as_secs_f32();
                if index != Some(row) || elapsed >= 0.92 {
                    motion.flight = None;
                } else {
                    win.request_animation_frame();
                    {
                        let end = (height * 0.5 - center)
                            .clamp(-f32::from(scroll.max_offset().y).max(0.), 0.);
                        offset = from
                            + (end - from)
                                * chrome::ease((elapsed / 0.32).min(1.), [0.2, 0., 0., 1.]);
                        scroll.set_offset(point(px(0.), px(offset)));
                    }
                    if elapsed > 0.32 {
                        let t = (elapsed - 0.32) / 0.6;
                        pulse = if t < 0.35 {
                            chrome::ease(t / 0.35, [0.2, 0., 0., 1.])
                        } else {
                            1. - chrome::ease((t - 0.35) / 0.65, [0.2, 0., 0., 1.])
                        };
                    }
                }
            }
            let show = index.is_some()
                && height > 0.
                && motion.flight.is_none()
                && !(0. ..=height).contains(&(center + offset));
            motion.fade.sample(show, 200., [0.2, 0., 0., 1.], win)
        });
        let mut root = column()
            .relative()
            .min_h_0()
            .flex_1()
            .overflow_hidden()
            .child(list.track_scroll(&handle));
        if pulse > 0. {
            root = root.child(
                div()
                    .absolute()
                    .top(px(center + offset - stride * 0.5))
                    .w_full()
                    .h(px(stride))
                    .rounded_lg()
                    .bg(rgba(accent << 8 | (pulse * 25.5) as u32)),
            );
        }
        if alpha > 0.
            && let Some(row_index) = index
        {
            let size = 48. * (0.85 + alpha * 0.15);
            let base = appearance::mix(0x23212c, accent, 0.38);
            let click = state.clone();
            root = root.child(
                row()
                    .absolute()
                    .right(px(24. + (48. - size) * 0.5))
                    .bottom(px(14. + alpha * 10.))
                    .size(px(size))
                    .opacity(alpha)
                    .rounded(px(16.))
                    .shadow_md()
                    .justify_center()
                    .bg(rgb(base))
                    .text_color(rgb(0xffffff))
                    .cursor_pointer()
                    .hover(move |d| d.bg(rgb(appearance::mix(base, 0xffffff, 0.08))).shadow_lg())
                    .child(symbol(10, size * 0.5))
                    .id("locate-current")
                    .tooltip(|_, cx| cx.new(|_| batch::Hint("定位到正在播放的歌曲")).into())
                    .on_mouse_down(MouseButton::Left, move |_, win, cx| {
                        cx.stop_propagation();
                        click.update(cx, |m, _| {
                            m.flight = Some((row_index, Instant::now(), offset))
                        });
                        win.refresh();
                    }),
            );
        }
        root.on_scroll(move |_, win, cx| {
            if state.read(cx).flight.is_some() {
                state.update(cx, |m, _| m.flight = None);
            }
            win.refresh();
        })
    }
}
