use super::*;
use std::cell::RefCell;

#[derive(gpui::IntoElement)]
pub(in crate::shell) struct LibraryTab {
    pub page: Page,
    pub search: Option<(&'static str, Action)>,
    pub selected: bool,
    pub surface: u32,
    pub fg: u32,
    pub muted: u32,
    pub accent: u32,
    pub player: WeakEntity<Player>,
}

impl gpui::RenderOnce for LibraryTab {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            page,
            search,
            selected,
            surface,
            fg,
            muted,
            accent,
            player,
        } = self;
        let exploring = search.is_some();
        let state = win.use_keyed_state(
            (
                if exploring {
                    "explore-tab"
                } else {
                    "library-tab"
                },
                page as usize,
            ),
            cx,
            |_, _| {
                (
                    false,
                    RefCell::new(chrome::Transition::default()),
                    RefCell::new(chrome::Transition::default()),
                    RefCell::new(None),
                )
            },
        );
        let (hover, active, ink, images) = state.read(cx);
        let curve = [0.2, 0., 0., 1.];
        let a = active.borrow_mut().sample(selected, 150., curve, win);
        let t = ink
            .borrow_mut()
            .sample(selected || *hover, 150., curve, win);
        let brand: Option<&[u8]> = match page {
            Page::Netease => Some(include_bytes!("../../../../../public/icons/ic_netease.svg")),
            Page::BiliLibrary => Some(include_bytes!(
                "../../../../../public/icons/ic_bilibili.svg"
            )),
            Page::YoutubeLibrary => {
                Some(include_bytes!("../../../../../public/icons/ic_youtube.svg"))
            }
            _ => None,
        };
        let color = appearance::mix(muted, fg, t);
        let icon = if let Some(svg) = brand {
            let (fg, t) = if exploring { (accent, a) } else { (fg, t) };
            let mut cache = images.borrow_mut();
            if !matches!(&*cache,Some((colors,_)) if *colors==(muted,fg)) {
                let mask = crate::controls::svg_pixels(svg, 72);
                *cache = Some((
                    (muted, fg),
                    [muted, fg].map(|c| {
                        let mut pixels = mask.clone();
                        for pixel in pixels.pixels_mut() {
                            pixel.0[..3].copy_from_slice(&c.to_be_bytes()[1..]);
                        }
                        crate::controls::texture(pixels)
                    }),
                ));
            }
            let (_, pair) = cache.as_ref().unwrap();
            div()
                .relative()
                .size(px(if exploring { 20. } else { 18. }))
                .flex_none()
                .child(img(pair[0].clone()).size_full().opacity(1. - t))
                .child(
                    img(pair[1].clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .opacity(t),
                )
        } else {
            symbol(
                if page == Page::Library {
                    37
                } else {
                    page.symbol()
                },
                18.,
            )
            .text_color(rgb(appearance::mix(color, accent, a)))
        };
        row()
            .id(("library-chip", page as usize))
            .flex_none()
            .gap(px(if exploring { 8. } else { 6. }))
            .h(px(34.))
            .pl_3()
            .pr_4()
            .rounded_full()
            .text_size(px(13.))
            .text_color(rgb(color))
            .font_weight(if selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .cursor_pointer()
            .bg(rgba(surface << 8 | (255. * a) as u32))
            .when(a > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .shadow_sm()
                        .opacity(a),
                )
            })
            .child(icon)
            .child(search.as_ref().map(|s| s.0).unwrap_or_else(|| match page {
                Page::Library => "本地音乐",
                Page::Netease => "网易云",
                _ => page.name(),
            }))
            .on_hover(move |hover, win, cx| {
                state.update(cx, |s, _| s.0 = *hover);
                win.refresh()
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                if !selected {
                    let _ = player.update(cx, |p, cx| p.act(search.map_or(Go(page), |s| s.1), cx));
                }
            })
    }
}
