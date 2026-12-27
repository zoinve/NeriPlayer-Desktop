use super::*;
use std::time::Instant;

#[derive(gpui::IntoElement)]
pub(crate) struct Glyph {
    pub(super) probe: Option<std::rc::Rc<Probe>>,
    pub(super) expanded: bool,
    pub(super) size: f32,
    pub(super) active: bool,
    pub(super) badge: bool,
    pub(super) searching: bool,
    pub(super) playing: bool,
    pub(super) color: u32,
    pub(super) reduce: bool,
}

const OUT: [f32; 4] = [0.22, 1., 0.36, 1.];
const CSS: [f32; 4] = [0.25, 0.1, 0.25, 1.];
fn phase(t: f32, duration: f32, curve: [f32; 4]) -> f32 {
    ease((t / duration).clamp(0., 1.), curve)
}

// Quantize only the tiny stroke masks. The transforms still run at display rate.
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Mask {
    Shuffle(u8),
    Badge,
    Draw(u8, u8),
    Scan(u8),
    Glow,
}
fn texture(mask: Mask, color: u32) -> Arc<RenderImage> {
    transformed(mask, color, 0, 0)
}
fn transformed(mask: Mask, color: u32, angle: i8, blur: u8) -> Arc<RenderImage> {
    thread_local! {
        static IMAGES:RefCell<std::collections::HashMap<(Mask,u32,i8,u8),Arc<RenderImage>>>=RefCell::new(Default::default());
    }
    IMAGES.with_borrow_mut(|images| {
        let key = (mask, color, angle, blur);
        if let Some(image) = images.get(&key) {
            return image.clone();
        }
        if images.len() >= 320 {
            images.clear()
        }
        let image = raster(mask, color, angle, blur);
        images.insert(key, image.clone());
        image
    })
}
fn raster(mask: Mask, color: u32, angle: i8, blur: u8) -> Arc<RenderImage> {
    let svg = match mask {
        Mask::Shuffle(_) => include_str!("../../../assets/player/shuffle.svg").to_owned(),
        _ => {
            let (heart, ecg) = match mask {
                Mask::Badge => ("stroke-width=\"2.6\"".into(), "opacity=\"0\"".into()),
                Mask::Draw(h, e) => {
                    let stroke = |width: f32, length: f32, n: u8| match n {
                        0 => "opacity=\"0\"".into(),
                        32 => format!("stroke-width=\"{width}\""),
                        _ => format!(
                            "stroke-width=\"{width}\" stroke-dasharray=\"{} 100\"",
                            length * n as f32 / 32.
                        ),
                    };
                    (stroke(1.9, 62., h), stroke(1.55, 18.6, e))
                }
                Mask::Scan(i) => {
                    let t = i as f32 / 48.;
                    let off = 18.6 * (1. - phase(t, 1., [0.45, 0., 0.55, 1.]));
                    (
                        "opacity=\"0\"".into(),
                        format!(
                            "stroke-width=\"1.55\" stroke-dasharray=\"6.324 12.276\" stroke-dashoffset=\"{off}\""
                        ),
                    )
                }
                Mask::Glow => (
                    "stroke-width=\"1.9\"".into(),
                    "stroke-width=\"1.55\"".into(),
                ),
                _ => unreachable!(),
            };
            include_str!("../../../assets/player/heartbeat.svg")
                .replace("stroke-width=\"2.2\"", &heart)
                .replace("stroke-width=\"1.8\"", &ecg)
        }
    };
    let svg = if angle == 0 {
        svg
    } else {
        svg.replacen(
            '>',
            &format!("><g transform=\"rotate({} 12 12)\">", angle as f32 / 4.),
            1,
        )
        .replace("</svg>", "</g></svg>")
    };
    let mut pixels = crate::controls::svg_pixels(svg.as_bytes(), 64);
    let (sin, cos) = (angle as f32 / 4.).to_radians().sin_cos();
    for (x, y, p) in pixels.enumerate_pixels_mut() {
        p.0[..3].copy_from_slice(&color.to_be_bytes()[1..]);
        if let Mask::Shuffle(cut) = mask
            && cut > 0
        {
            let dist =
                (x as f32 - 32. - 13.9 * (cos - sin)).hypot(y as f32 - 32. - 13.9 * (sin + cos));
            p.0[3] =
                (p.0[3] as f32 * ((dist - 21.824 * cut as f32 / 16.) / 1.33).clamp(0., 1.)) as u8;
        }
    }
    if mask == Mask::Glow || blur > 0 {
        let mut padded = image::RgbaImage::new(128, 128);
        image::imageops::replace(&mut padded, &pixels, 32, 32);
        pixels = image::imageops::fast_blur(
            &padded,
            if mask == Mask::Glow {
                14.
            } else {
                blur as f32 / 4.
            },
        );
        for p in pixels.pixels_mut() {
            p.0[..3].copy_from_slice(&color.to_be_bytes()[1..]);
        }
    }
    crate::controls::texture(pixels)
}

struct Motion {
    active: bool,
    swap: Option<Instant>,
    beat: Option<Instant>,
    scan: Option<Instant>,
    badge: [chrome::Transition; 3],
    reduced: bool,
}
fn pulse(t: f32) -> f32 {
    let keys = [
        (0., 1.),
        (144., 1.14),
        (288., 0.98),
        (416., 1.07),
        (576., 1.),
    ];
    for pair in keys.windows(2) {
        let [(a, x), (b, y)] = [pair[0], pair[1]];
        if t <= b {
            return x + (y - x) * phase(t - a, b - a, [0.4, 0., 0.2, 1.]);
        }
    }
    1.
}
impl gpui::RenderOnce for Glyph {
    fn render(mut self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        if let Some(p) = &self.probe {
            let t = p.start.elapsed().as_millis();
            self.badge = t < 400;
            self.active = t >= 400;
            self.searching = (1100..1400).contains(&t);
            self.playing = t >= 1400;
            win.request_animation_frame();
        }
        let key = if self.expanded {
            "shuffle-player"
        } else {
            "shuffle-mini"
        };
        let state = win.use_keyed_state(key, cx, |_, _| {
            #[cfg(windows)]
            let reduced = desktop::reduced_motion();
            #[cfg(not(windows))]
            let reduced = false;
            RefCell::new(Motion {
                active: self.active,
                swap: None,
                beat: None,
                scan: None,
                badge: Default::default(),
                reduced,
            })
        });
        let mut m = state.read(cx).borrow_mut();
        let reduce = (m.reduced || self.reduce) && self.probe.is_none();
        let mut samples = 0u8;
        if m.active != self.active {
            m.swap = Some(Instant::now());
            m.active = self.active;
            m.beat = None;
            m.scan = None;
        }
        if reduce {
            m.swap = None
        }
        let ms = m.swap.map_or(1000., |i| i.elapsed().as_secs_f32() * 1000.);
        let side = self.size;
        let layer = |size: f32| {
            div()
                .absolute()
                .left(px((side - size) / 2.))
                .top(px((side - size) / 2.))
                .size(px(size))
        };
        let mut root = div().relative().flex_none().size(px(side));
        let fade = phase(ms, 220., CSS);
        let zoom = phase(ms, 360., OUT);
        let filter = phase(ms, 260., CSS);
        let mut swap_samples = 0;
        let mut swap = |mask, enter: bool, w: f32, opacity: f32| {
            let angle = if enter {
                -14. * (1. - zoom)
            } else {
                10. * zoom
            };
            let radius = if enter { 1. - filter } else { filter };
            let blur = (2. * radius * 64. / w * 4.).round() as u8;
            if blur > 0 && angle.abs() > 0.5 && (0.05..0.95).contains(&opacity) {
                swap_samples |= if enter { 32 } else { 64 };
            }
            layer(if blur > 0 { 2. * w } else { w })
                .opacity(opacity)
                .child(
                    img(transformed(
                        mask,
                        self.color,
                        (angle * 4.).round() as i8,
                        blur,
                    ))
                    .size_full(),
                )
        };
        if ms < if self.active { 840. } else { 360. } {
            win.request_animation_frame()
        }
        let mut badge = |i: usize, duration, curve| {
            if reduce {
                self.badge as u8 as f32
            } else {
                m.badge[i].sample(self.badge, duration, curve, win)
            }
        };
        let cut = badge(0, 260., OUT);
        let alpha = badge(1, 200., CSS);
        let scale = badge(2, 320., OUT);
        if !self.active || fade < 1. {
            let w = side
                * if self.active {
                    1. + 0.25 * zoom
                } else {
                    0.55 + 0.45 * zoom
                };
            root = root.child(swap(
                Mask::Shuffle((cut * 16.).round() as u8),
                !self.active,
                w,
                if self.active { 1. - fade } else { fade },
            ));
            if alpha > 0. {
                if alpha > 0.95 && cut > 0.95 {
                    samples |= 1;
                }
                let w = side * 0.55 * (0.4 + 0.6 * scale);
                let inset = (side * 0.55 - w) * 0.3;
                root = root.child(
                    div()
                        .absolute()
                        .bottom(px(inset))
                        .right(px(inset))
                        .size(px(w))
                        .opacity(alpha)
                        .child(img(texture(Mask::Badge, self.color)).size_full()),
                );
            }
        }
        if self.active || fade < 1. {
            let mut size = side
                * if self.active {
                    0.55 + 0.45 * zoom
                } else {
                    1. + 0.25 * zoom
                };
            let mut opacity = if self.active { fade } else { 1. - fade };
            if self.active && (120. ..840.).contains(&ms) {
                let r = phase(ms - 120., 720., OUT);
                root = root.child(
                    layer(side * 1.6 * (0.5 + 0.65 * r))
                        .rounded_full()
                        .border(px(1.5))
                        .border_color(rgb(self.color))
                        .opacity(0.55 * (1. - r)),
                );
            }
            if !self.searching {
                m.scan = None;
            }
            let mask = if self.searching && !reduce {
                win.request_animation_frame();
                let t = m
                    .scan
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    .as_secs_f32();
                let breathe =
                    0.45 + 0.55 * phase(((t % 1.4) / 0.7 - 1.).abs(), 1., [0.42, 0., 0.58, 1.]);
                root = root.child(swap(
                    Mask::Draw(32, 0),
                    self.active,
                    size,
                    breathe * opacity,
                ));
                Mask::Scan(((t % 1.1) * 48. / 1.1) as u8)
            } else if self.active && ms < 680. {
                Mask::Draw(
                    (phase(ms, 560., OUT) * 32.).round() as u8,
                    (phase(ms - 260., 420., OUT) * 32.).round() as u8,
                )
            } else {
                Mask::Draw(32, 32)
            };
            samples |= match mask {
                Mask::Draw(1..=31, 0) => 2,
                Mask::Draw(_, 1..=31) => 4,
                Mask::Scan(2..=47) => 8,
                _ => 0,
            };
            if self.active && self.playing && !self.searching && !reduce && ms >= 700. {
                win.request_animation_frame();
                let t = m
                    .beat
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    .as_secs_f32()
                    * 1000.;
                let tick = t % 1600.;
                size *= pulse(tick);
                if size > side * 1.08 {
                    samples |= 16;
                }
                if tick < 640. {
                    let glow = phase(
                        if tick < 160. {
                            tick / 160.
                        } else {
                            (640. - tick) / 480.
                        },
                        1.,
                        [0.4, 0., 0.2, 1.],
                    );
                    root = root.child(
                        layer(size * 2.)
                            .opacity(0.55 * glow)
                            .child(img(texture(Mask::Glow, self.color)).size_full()),
                    );
                }
            } else {
                m.beat = None
            }
            if self.searching && reduce {
                opacity *= 0.6
            }
            root = root.child(swap(mask, self.active, size, opacity));
        }
        if let Some(p) = self.probe {
            samples |= swap_samples;
            root = root.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, win, _| {
                        if win.content_mask().bounds.contains(&bounds.center()) {
                            p.samples.set(p.samples.get() | samples);
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        root
    }
}
