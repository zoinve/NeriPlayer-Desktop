use super::*;

pub(super) fn detail_inset(width: f32) -> f32 {
    (width * 0.026).clamp(18., 36.).max((width - 1480.) / 2.)
}

// TrackListHeader.vue: the breakpoint is relative to the padded list, not the window.
pub(super) fn header(
    width: f32,
    picking: bool,
    second_action: bool,
    extra: Option<&'static str>,
) -> Div {
    row()
        .flex_none()
        .h(px(34.))
        .px(px(10.))
        .gap(px(12.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .opacity(0.68)
        .border_b_1()
        .border_color(rgba(0x9999aa44))
        .child(div().w(px(28.)).text_center().child("#"))
        .child(div().w(px(44.)))
        .child(div().flex_1().child("标题"))
        .child(div().w(px((width * 0.24).clamp(140., 320.))).child("专辑"))
        .when_some(extra, |d, label| {
            d.child(div().w(px(60.)).text_right().child(label))
        })
        .child(row().w(px(44.)).justify_end().child(symbol(78, 16.)))
        .when(!picking && second_action, |d| d.child(div().w(px(32.))))
        .when(!picking, |d| d.child(div().w(px(32.))))
}

// These are fallback tags from the scanner, not searchable artist or album names.
pub(crate) fn artist(raw: &str) -> &str {
    let value = raw.trim();
    if value.eq_ignore_ascii_case("Unknown Artist") || matches!(value, "未知艺术家" | "未知歌手")
    {
        ""
    } else {
        value
    }
}
pub(crate) fn album(raw: &str) -> &str {
    let value = raw.trim();
    if value.eq_ignore_ascii_case("Unknown Album") || value == "未知专辑" {
        ""
    } else {
        value
    }
}
use std::{
    cell::RefCell,
    sync::{Arc, OnceLock},
    time::Instant,
};

pub(super) fn heart_image(liked: bool, light: bool, size: f32) -> Div {
    static IMAGES: [OnceLock<Arc<RenderImage>>; 3] = [const { OnceLock::new() }; 3];
    let image = IMAGES[if liked { 2 } else { light as usize }].get_or_init(|| {
        let mut pixels = crate::controls::svg_pixels(
            if liked {
                include_bytes!("../../assets/player/liked.svg")
            } else {
                include_bytes!("../../assets/player/favorite.svg")
            },
            72,
        );
        if light && !liked {
            for p in pixels.pixels_mut() {
                p.0[..3].fill(56);
            }
        }
        crate::controls::texture(pixels)
    });
    div()
        .size(px(size))
        .flex_none()
        .child(img(image.clone()).size_full())
}

#[derive(gpui::IntoElement)]
struct Heart(usize, bool, bool);
impl gpui::RenderOnce for Heart {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(("song-heart", self.0), cx, |_, _| {
            (
                RefCell::new(chrome::Transition::default()),
                RefCell::new((self.1, None::<Instant>)),
            )
        });
        let (opacity, pop) = state.read(cx);
        let t = opacity
            .borrow_mut()
            .sample(self.1, 150., [0.25, 0.1, 0.25, 1.], win);
        // MiniPlayer.vue: only entering the liked state triggers mp-like.
        let mut pop = pop.borrow_mut();
        if pop.0 != self.1 {
            *pop = (self.1, self.1.then(Instant::now));
        }
        let mut scale = 1.;
        if let Some(start) = pop.1 {
            let progress = start.elapsed().as_secs_f32() / 0.46;
            if progress < 1. {
                scale = 0.4 + 0.6 * chrome::ease(progress, [0.43, 1.53, 0.04, 0.96]);
                win.request_animation_frame();
            } else {
                pop.1 = None;
            }
        }
        heart_image(self.1, self.2, 18. * scale).opacity(0.62 + 0.38 * t)
    }
}
pub(super) fn heart(
    i: usize,
    liked: bool,
    light: bool,
    action: Action,
    cx: &Context<Player>,
) -> Div {
    row()
        .size(px(32.))
        .flex_none()
        .justify_center()
        .cursor_pointer()
        .child(Heart(i, liked, light))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, _, cx| {
                cx.stop_propagation();
                p.act(action, cx)
            }),
        )
}

#[derive(gpui::IntoElement)]
pub(super) struct SongRow {
    pub key: usize,
    pub body: Div,
    pub more: Option<Div>,
    pub active: bool,
    pub accent: u32,
}
impl gpui::RenderOnce for SongRow {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(("song-hover", self.key), cx, |_, _| {
            (
                false,
                RefCell::new([chrome::Transition::default(), chrome::Transition::default()]),
            )
        });
        let (hover, motion) = state.read(cx);
        let ease = [0.25, 0.1, 0.25, 1.];
        let fade = motion.borrow_mut()[0].sample(*hover, 120., ease, win);
        let tools = motion.borrow_mut()[1].sample(*hover, 150., ease, win);
        let color = if self.active {
            self.accent << 8 | 26
        } else {
            0x9999aa00 | (fade * 32.) as u32
        };
        self.body
            .id(("song-row", self.key))
            .bg(rgba(color))
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh();
            })
            .when_some(self.more, |d, more| d.child(more.opacity(tools)))
    }
}
