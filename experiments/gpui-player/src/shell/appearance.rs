use super::Action::Look;
use super::*;
use std::{cell::Cell, rc::Rc, sync::Arc, time::Instant};

const ICONS: [(&str, &str, &str, &[u8]); 9] = [
    (
        "classic",
        "经典",
        "安装时的默认图标",
        include_bytes!("../../../../public/app-icon.png"),
    ),
    (
        "sakura",
        "樱",
        "音理的标记，樱粉底色",
        include_bytes!("../../../../public/app-icons/sakura.svg"),
    ),
    (
        "minimal",
        "极简",
        "字母 N，左脚是一颗音符",
        include_bytes!("../../../../public/app-icons/minimal.svg"),
    ),
    (
        "wave",
        "律动",
        "均衡器的五根条拼成 N",
        include_bytes!("../../../../public/app-icons/wave.svg"),
    ),
    (
        "ribbon",
        "丝结",
        "音理的蝴蝶结，两翼是一对播放键",
        include_bytes!("../../../../public/app-icons/ribbon.svg"),
    ),
    (
        "gold",
        "黑金",
        "进度环、播放键和小猫",
        include_bytes!("../../../../public/app-icons/gold.svg"),
    ),
    (
        "vinyl",
        "黑胶",
        "盘心印着音理的唱片",
        include_bytes!("../../../../public/app-icons/vinyl.svg"),
    ),
    (
        "cassette",
        "磁带",
        "老式卡带，小猫坐在上面",
        include_bytes!("../../../../public/app-icons/cassette.svg"),
    ),
    (
        "ink",
        "远山",
        "小猫看着唱片落到山后",
        include_bytes!("../../../../public/app-icons/ink.svg"),
    ),
];
pub(super) fn icon_pixels(index: usize, side: u32) -> image::RgbaImage {
    let bytes = ICONS[index].3;
    if index == 0 {
        return image::load_from_memory(bytes)
            .unwrap()
            .thumbnail(side, side)
            .into_rgba8();
    }
    crate::controls::svg_pixels(bytes, side)
}
pub(super) fn logo(i: usize) -> Arc<RenderImage> {
    use std::sync::OnceLock;
    static CACHE: [OnceLock<Arc<RenderImage>>; 9] = [const { OnceLock::new() }; 9];
    CACHE[i]
        .get_or_init(|| crate::controls::texture(icon_pixels(i, 160)))
        .clone()
}
fn radius(v: u16) -> u16 {
    (v.clamp(12, 64) + 2) / 4 * 4
}

// themeColor.ts and cleanScheme.ts, in the same order as the Vue swatches.
const COLORS: [[u32; 2]; 9] = [
    [0x6854cc, 0xac96ff],
    [0x0a6ade, 0x66a8ff],
    [0x00807a, 0x46ccbc],
    [0x1c8840, 0x60d080],
    [0x687012, 0xc4cc60],
    [0xc85c00, 0xffa652],
    [0xcc2c64, 0xff82a8],
    [0x8c5a3c, 0xdea884],
    [0x2c2c30, 0xe8e8ec],
];
const TINTS: [u32; 5] = [0xe0a060, 0x5b8def, 0x6fae8c, 0xe07a9a, 0xc8b48a];

pub(super) fn mix(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |out, i| {
        let c = |v: u32| ((v >> i) & 255u32) as f32;
        out | (((c(a) + (c(b) - c(a)) * t).round() as u32) << i)
    })
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Debug)]
enum Mode {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
enum Source {
    #[default]
    Manual,
    Cover,
    System,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
enum Tint {
    #[default]
    Accent,
    Neutral,
    Color(u32),
}
#[derive(Default)]
struct Live {
    system: Option<u32>,
    accent: u32,
    photo: Option<Arc<RenderImage>>,
    loaded: u64,
    glass_test: bool,
    reveal: Cell<Option<(bool, Instant, f32)>>,
    generation: u64,
    fonts: Vec<String>,
    picker: bool,
    custom: bool,
    probe: bool,
    fading: Option<(Instant, Arc<RenderImage>)>,
    saw_fade: bool,
    pending: u64,
    dragging: Option<Range>,
    changed: Option<Instant>,
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    mode: Option<Mode>,
    source: Source,
    color: usize,
    tint: Tint,
    strength: u16,
    text: u16,
    zoom: u16,
    icon: String,
    glass: bool,
    radius: u16,
    pub font: String,
    image: Option<PathBuf>,
    blur: u16,
    opacity: u16,
    dim: u16,
    #[serde(skip)]
    live: Live,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            mode: None,
            source: Source::Manual,
            color: 0,
            tint: Tint::Accent,
            strength: 12,
            text: 100,
            zoom: 100,
            icon: "classic".into(),
            glass: true,
            radius: 36,
            font: "MiSans".into(),
            image: None,
            blur: 20,
            opacity: 50,
            dim: 20,
            live: Live::default(),
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Change {
    Mode(usize),
    Source(usize),
    Color(usize),
    Tint(usize),
    Custom,
    Value(Range, u16),
    Fonts,
    Font(usize),
    Pick,
    Clear,
    Icon(usize),
    Glass,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Range {
    Mixer(bool),
    FadeMs(usize),
    TranslationScale,
    EmphasisMs,
    LyricBlur,
    LyricSize,
    LyricSpacing,
    LyricOffset,
    CoverRadius,
    CoverDim,
    Strength,
    Text,
    Zoom,
    Channel(u32),
    Blur,
    Opacity,
    Dim,
    Radius,
}
struct Active(u32, u32);
impl Global for Active {}
pub(super) fn button_colors(cx: &App) -> (u32, u32) {
    cx.try_global::<Active>()
        .map_or((0xac96ff, 0x141416), |v| (v.0, v.1))
}
fn limit(win: &Window) -> u16 {
    let size = win.unzoomed_size();
    ((f32::from(size.width) / 720.).min(f32::from(size.height) / 540.) * 20.)
        .floor()
        .clamp(5., 200.) as u16
        * 5
}
fn stepped(v: u16, min: u16, max: u16) -> u16 {
    (v.clamp(min, max) + 2) / 5 * 5
}
impl Preferences {
    pub(super) fn icon_index(&self) -> usize {
        ICONS.iter().position(|v| v.0 == self.icon).unwrap_or(0)
    }
    fn normalize(&mut self, light: bool) {
        self.mode
            .get_or_insert(if light { Mode::Light } else { Mode::Dark });
        self.color = self.color.min(COLORS.len() - 1);
        self.text = stepped(self.text, 85, 150);
        self.zoom = stepped(self.zoom, 25, 1000);
        self.icon = ICONS[self.icon_index()].0.into();
        self.radius = radius(self.radius);
        self.strength = self.strength.min(100);
        self.blur = self.blur.min(100);
        self.opacity = self.opacity.min(100);
        self.dim = self.dim.min(80);
    }
    pub(in crate::shell) fn restore(
        &mut self,
        mut next: Self,
        light: bool,
        cx: &mut Context<Player>,
    ) {
        next.normalize(light);
        next.image = self.image.take();
        std::mem::swap(&mut self.live, &mut next.live);
        *self = next;
        self.load_image(cx);
    }
    pub(super) fn init(&mut self, light: bool, win: &mut Window, cx: &mut Context<Player>) {
        self.normalize(light);
        win.observe_window_appearance(|w, _| w.refresh()).detach();
        self.load_image(cx);
        #[cfg(target_os = "linux")]
        cx.spawn(async move |this, cx| {
            use futures_util::StreamExt;
            let Ok(portal) = ashpd::desktop::settings::Settings::new().await else {
                return;
            };
            let Ok(mut changes) = portal.receive_accent_color_changed().await else {
                return;
            };
            let mut current = portal.accent_color().await.ok();
            loop {
                if let Some(color) = current {
                    let rgb = [color.red(), color.green(), color.blue()]
                        .into_iter()
                        .fold(0, |v, c| v << 8 | (c * 255.).round() as u32);
                    if this
                        .update(cx, |p, cx| {
                            p.shell.as_mut().unwrap().state.appearance.live.system = Some(rgb);
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                current = changes.next().await;
                if current.is_none() {
                    break;
                }
            }
        })
        .detach();
    }
    fn load_image(&mut self, cx: &mut Context<Player>) {
        self.live.generation += 1;
        let generation = self.live.generation;
        let Some(path) = self.image.clone() else {
            self.live.photo = None;
            return;
        };
        let blur = self.blur;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            if this
                .read_with(cx, |p, _| {
                    p.shell.as_ref().unwrap().state.appearance.live.generation
                })
                .ok()
                != Some(generation)
            {
                return;
            }
            let image = cx
                .background_executor()
                .spawn(async move {
                    let mut pic = image::open(path).ok()?;
                    let max = if blur == 0 { 2560 } else { 960 };
                    if pic.width() > max || pic.height() > max {
                        pic = pic.thumbnail(max, max)
                    }
                    if blur != 0 {
                        pic = pic.blur(blur as f32 * 0.75)
                    }
                    Some(crate::controls::texture(pic.into_rgba8()))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                let a = &mut s.state.appearance;
                if a.live.generation == generation {
                    a.live.loaded = generation;
                    a.live.photo = image;
                    if a.live.photo.is_none() {
                        s.status = "无法读取背景图片".into()
                    }
                    cx.notify()
                }
            });
        })
        .detach();
    }
    pub(super) fn wallpaper(&self) -> Option<Div> {
        let pic = self.live.photo.clone()?;
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .child(
                    img(pic)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .opacity(self.opacity as f32 / 100.),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(black())
                        .opacity(self.dim as f32 / 100.),
                ),
        )
    }
    pub(super) fn crossfade(&mut self, win: &mut Window) -> Option<Div> {
        let (start, old) = self.live.fading.as_ref()?;
        let t = start.elapsed().as_secs_f32() / 0.32;
        if t >= 1. {
            self.live.fading = None;
            return None;
        }
        win.request_animation_frame();
        let opacity = 1. - chrome::ease(t, [0.2, 0., 0., 1.]);
        self.live.saw_fade |= opacity > 0.01 && opacity < 0.99;
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .opacity(opacity)
                .child(img(old.clone()).size_full().object_fit(ObjectFit::Fill)),
        )
    }
    pub(super) fn text_factor(&self) -> f32 {
        self.text as f32 / 100.
    }
    fn select_tint(&mut self, t: Tint) {
        self.tint = t;
        if t != Tint::Neutral && self.strength == 0 {
            self.strength = 12
        }
    }
    fn custom(&self) -> u32 {
        match self.tint {
            Tint::Color(c) => c,
            _ => 0x8a7cf0,
        }
    }
}
impl State {
    pub(super) fn resolve_look(
        &mut self,
        audio: Option<&Audio>,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) {
        let a = &mut self.appearance;
        self.light = match a.mode.unwrap_or_default() {
            Mode::Light => true,
            Mode::Dark => false,
            Mode::System => matches!(
                win.appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            ),
        };
        let dynamic = match a.source {
            Source::Manual => None,
            Source::System => a.live.system,
            Source::Cover => audio.and_then(|v| v.cover.as_ref()).map(|pic| {
                pic.colors[1][..3]
                    .iter()
                    .fold(0, |v, c| v << 8 | c.round().clamp(0., 255.) as u32)
            }),
        };
        let accent = dynamic
            .map(|c| {
                let y = ((c >> 16) * 299 + ((c >> 8) & 255) * 587 + (c & 255) * 114) as f32 / 1000.;
                if self.light && y > 112. {
                    mix(c, 0, 1. - 112. / y)
                } else if !self.light && y < 168. {
                    mix(c, 0xffffff, (168. - y) / (255. - y))
                } else {
                    c
                }
            })
            .unwrap_or(COLORS[a.color][usize::from(!self.light)]);
        a.live.accent = accent;
        let ink = if self.light { 0xffffff } else { 0x141416 };
        if cx
            .try_global::<Active>()
            .is_none_or(|v| (v.0, v.1) != (accent, ink))
        {
            cx.set_global(Active(accent, ink))
        }
        win.request_ui_zoom(a.zoom.min(limit(win)) as f32 / 100.);
    }
    pub(super) fn accent(&self) -> u32 {
        self.appearance.live.accent
    }
    pub(super) fn has_glass(&self) -> bool {
        let a = &self.appearance;
        a.glass && a.opacity > 0 && a.live.photo.is_some()
    }
    pub(super) fn glass_layer(&self, corner: f32) -> Option<Div> {
        let a = &self.appearance;
        if !self.has_glass() {
            return None;
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .rounded(px(corner))
                .child(crate::backdrop(
                    (self.card() << 8) | 89,
                    corner,
                    a.radius as f32,
                    1.4,
                )),
        )
    }
    pub(super) fn tinted(&self, c: u32) -> u32 {
        let a = &self.appearance;
        let color = match a.tint {
            Tint::Accent => self.accent(),
            Tint::Neutral => return c,
            Tint::Color(v) => v,
        };
        mix(
            c,
            color,
            a.strength as f32 * if self.light { 0.0014 } else { 0.002 },
        )
    }
    pub(super) fn card(&self) -> u32 {
        self.tinted(if self.light { 0xffffff } else { 0x1b1b1e })
    }
    pub(super) fn slider(
        &self,
        label: &'static str,
        kind: Range,
        value: u16,
        min: u16,
        max: u16,
        cx: &Context<Player>,
    ) -> Div {
        let accent = self.accent();
        let bounds = Rc::new(Cell::new((0., 1.)));
        let record = bounds.clone();
        let probe = self.appearance.live.probe
            && matches!(
                (self.appearance.live.glass_test, kind),
                (false, Range::Strength) | (true, Range::Radius)
            );
        let change = move |p: &mut Player, x: Pixels, cx: &mut Context<Player>| {
            let (left, w) = bounds.get();
            let step = match kind {
                Range::FadeMs(_) => 100,
                Range::EmphasisMs | Range::LyricOffset => 50,
                Range::TranslationScale | Range::LyricSpacing => 5,
                Range::LyricSize => 2,
                _ => 1,
            };
            let v = min
                + (((f32::from(x) - left) / w).clamp(0., 1.) * f32::from((max - min) / step))
                    .round() as u16
                    * step;
            if v != value {
                if let Range::Mixer(vocal) = kind {
                    p.act(Action::Vocal(karaoke::Op::Level(vocal, v as i16)), cx)
                } else {
                    p.act(Look(Change::Value(kind, v)), cx)
                }
            }
        };
        let click = change.clone();
        let fraction = f32::from(value.clamp(min, max) - min) / f32::from((max - min).max(1));
        let unit = match kind {
            Range::FadeMs(_) | Range::EmphasisMs => "ms",
            Range::LyricSpacing => "px",
            Range::Strength | Range::Channel(_) => "",
            Range::Blur | Range::Radius | Range::CoverRadius => " px",
            _ => "%",
        };
        let display = match kind {
            Range::LyricBlur => format!("{:.1}px", f32::from(value) / 2.),
            Range::LyricOffset => format!("{:+}ms", i32::from(value) - 30000),
            Range::LyricSize => format!("{}%", value * 100 / 40),
            Range::CoverRadius => format!("{}{unit}", value * 3),
            _ => format!("{value}{unit}"),
        };
        let disabled = matches!(kind, Range::Strength) && self.appearance.tint == Tint::Neutral;
        row()
            .gap_3()
            .pl(px(if matches!(kind, Range::Mixer(_)) {
                12.
            } else {
                48.
            }))
            .text_sm()
            .when(disabled, |r| r.opacity(0.4))
            .child(preferences::tr(label))
            .child(
                row()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(26.))
                    .gap_0()
                    .when(!disabled, |r| {
                        r.cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                                    p.shell.as_mut().unwrap().state.appearance.live.dragging =
                                        Some(kind);
                                    click(p, e.position.x, cx)
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|p, _, _, _| {
                                    p.shell.as_mut().unwrap().state.appearance.live.dragging = None
                                }),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|p, _, _, _| {
                                    p.shell.as_mut().unwrap().state.appearance.live.dragging = None
                                }),
                            )
                            .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
                                if e.dragging()
                                    && p.shell.as_ref().unwrap().state.appearance.live.dragging
                                        == Some(kind)
                                {
                                    change(p, e.position.x, cx)
                                }
                            }))
                    })
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |b: Bounds<Pixels>, _, win, _| {
                                if probe {
                                    println!(
                                        "TINT_READY {} {} {}",
                                        f32::from(b.origin.x) * win.ui_zoom(),
                                        (f32::from(b.origin.y) + 13.) * win.ui_zoom(),
                                        f32::from(b.size.width) * win.ui_zoom()
                                    )
                                }
                                record.set((b.origin.x.into(), f32::from(b.size.width).max(1.)))
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .child(
                        div()
                            .rounded_full()
                            .w_full()
                            .h(px(6.))
                            .bg(rgba(accent << 8 | 0x30))
                            .child(
                                div()
                                    .rounded_full()
                                    .h_full()
                                    .w(relative(fraction))
                                    .bg(rgb(accent)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(fraction))
                            .ml(px(-3.))
                            .rounded_full()
                            .w(px(6.))
                            .h(px(22.))
                            .bg(rgb(accent)),
                    ),
            )
            .child(
                div()
                    .w(px(if kind == Range::LyricOffset { 80. } else { 54. }))
                    .text_right()
                    .child(display),
            )
    }
    pub(super) fn appearance_view(&self, win: &mut Window, cx: &mut Context<Player>) -> Div {
        use Change::*;
        let a = &self.appearance;
        let ink = if self.light { 0x1d1d1f } else { 0xf2f2f5 };
        let card = || {
            column()
                .flex_none()
                .gap(px(14.))
                .rounded(px(16.))
                .p_4()
                .when(!self.has_glass(), |d| d.bg(rgb(self.card())))
                .children(self.glass_layer(16.))
                .border_1()
                .border_color(rgba(0x88889924))
        };
        let heading = |icon, title: &'static str, note: &'static str| {
            row()
                .flex_wrap()
                .gap_3()
                .child(
                    row()
                        .justify_center()
                        .size(px(36.))
                        .rounded_xl()
                        .bg(rgba(self.accent() << 8 | 0x17))
                        .text_color(rgb(self.accent()))
                        .child(symbol(icon, 21.)),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w(px(128.))
                        .gap_1()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .when(!note.is_empty(), |r| {
                            r.child(div().text_sm().opacity(0.68).child(note))
                        }),
                )
        };
        let segment = |labels: [&'static str; 3], active: usize, op: fn(usize) -> Change| {
            row()
                .gap_0()
                .p_1()
                .rounded_full()
                .bg(rgba(0x8888991c))
                .children(
                    labels
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| button(label, active == i, Action::FadeLook(op(i)), cx)),
                )
        };
        let swatch = |color: u32, active: bool, op: Change, disabled: bool, probe: bool| {
            let mut d = row()
                .relative()
                .size(px(38.))
                .rounded_full()
                .justify_center()
                .border_2()
                .border_color(if active {
                    rgb(ink).into()
                } else {
                    transparent_black()
                })
                .child(
                    row()
                        .size(px(30.))
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(color))
                        .when(matches!(op, Custom), |r| {
                            r.text_color(white()).child(symbol(70, 17.))
                        })
                        .when(matches!(op, Tint(0)), |r| {
                            r.text_color(rgb(button_colors(cx).1)).child("✦")
                        }),
                );
            if disabled {
                return d.opacity(0.4);
            }
            if probe {
                d = d
                    .child(
                        canvas(
                            |_, _, _| (),
                            |b: Bounds<Pixels>, _, _, _| {
                                println!(
                                    "DRAG_READY {} {}",
                                    f32::from(b.origin.x) + 19.,
                                    f32::from(b.origin.y) + 19.
                                )
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .on_mouse_move(|_, _, _| println!("DRAG_HOVER"));
            }
            d.cursor_pointer()
                .hover(|r| r.bg(rgba(0x88889933)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        p.act(
                            if matches!(op, Color(_)) {
                                Action::FadeLook(op)
                            } else {
                                Look(op)
                            },
                            cx,
                        )
                    }),
                )
        };
        let swatches = || row().pl(px(46.)).gap(px(2.)).flex_wrap();
        let note = match a.source {
            self::Source::Manual => "用于按钮、选中项和播放进度",
            self::Source::Cover => "从正在播放的封面取色，无封面时使用预设",
            self::Source::System if a.live.system.is_none() => "系统未提供强调色，当前使用预设",
            self::Source::System => "跟随桌面强调色",
        };
        let mut view = column()
            .gap_3()
            .child("主题")
            .child(card().child(heading(64, "主题模式", "").child(segment(
                ["跟随系统", "浅色", "深色"],
                a.mode.unwrap_or_default() as usize,
                Mode,
            ))))
            .child(
                card()
                    .child(heading(63, "强调色", note).child(segment(
                        ["预设", "封面", "系统"],
                        a.source as usize,
                        Source,
                    )))
                    .child(
                        swatches().children(COLORS.iter().enumerate().map(|(i, pair)| {
                            swatch(
                                pair[usize::from(!self.light)],
                                a.color == i,
                                Color(i),
                                a.source != self::Source::Manual,
                                a.live.probe && !a.live.glass_test && i == 2,
                            )
                        })),
                    ),
            );
        let mut colors = swatches()
            .child(swatch(
                self.accent(),
                a.tint == self::Tint::Accent,
                Tint(0),
                false,
                false,
            ))
            .child(swatch(
                0x85858c,
                a.tint == self::Tint::Neutral,
                Tint(1),
                false,
                false,
            ));
        for (i, &color) in TINTS.iter().enumerate() {
            colors = colors.child(swatch(
                color,
                a.tint == self::Tint::Color(color),
                Tint(i + 2),
                false,
                false,
            ))
        }
        let other = matches!(a.tint,self::Tint::Color(c) if !TINTS.contains(&c));
        let mut tint = card()
            .child(heading(65, "背景偏色", "独立调整界面背景和卡片的色调"))
            .child(colors.child(swatch(
                if other { a.custom() } else { 0x8a7cf0 },
                other,
                Custom,
                false,
                false,
            )));
        if a.live.custom {
            for (label, shift) in [("红", 16), ("绿", 8), ("蓝", 0)] {
                tint = tint.child(self.slider(
                    label,
                    Range::Channel(shift),
                    ((a.custom() >> shift) & 255) as u16,
                    0,
                    255,
                    cx,
                ))
            }
        }
        let reset = |kind| button("重置", false, Look(Value(kind, 100)), cx);
        view = view
            .child(tint.child(self.slider("强度", Range::Strength, a.strength, 0, 100, cx)))
            .child(
                card()
                    .child(
                        heading(66, "文字大小", "独立于歌词字号和界面缩放")
                            .child(reset(Range::Text)),
                    )
                    .child(self.slider("Aa", Range::Text, a.text, 85, 150, cx))
                    .child(div().pl(px(48.)).child("每一段旋律，都有自己的故事。")),
            )
            .child("显示")
            .child(
                card()
                    .child(
                        heading(67, "界面缩放", "根据窗口大小限制实际缩放，保留偏好值")
                            .child(reset(Range::Zoom)),
                    )
                    .child(self.slider(
                        "缩放",
                        Range::Zoom,
                        a.zoom.min(limit(win)),
                        25,
                        limit(win),
                        cx,
                    )),
            )
            .child(
                card()
                    .child(heading(68, "应用字体", "").child(button(
                        a.font.clone(),
                        false,
                        Look(Fonts),
                        cx,
                    )))
                    .when(a.live.picker, |r| {
                        r.child(
                            column()
                                .id("appearance-fonts")
                                .max_h(px(180.))
                                .overflow_y_scroll()
                                .children(a.live.fonts.iter().enumerate().map(|(i, f)| {
                                    button(f.clone(), a.font == *f, Look(Font(i)), cx)
                                        .flex_none()
                                        .font_family(f.clone())
                                })),
                        )
                    }),
            );
        let mut background = card().child(
            heading(69, "背景图片", "")
                .child(button("选择图片", false, Look(Pick), cx))
                .when(a.image.is_some(), |r| {
                    r.child(button("清除", false, Look(Clear), cx))
                }),
        );
        if let Some(path) = &a.image {
            background = background
                .child(
                    div().truncate().child(
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    ),
                )
                .child(self.slider("模糊", Range::Blur, a.blur, 0, 100, cx))
                .child(self.slider("不透明度", Range::Opacity, a.opacity, 0, 100, cx))
                .child(self.slider("暗化", Range::Dim, a.dim, 0, 80, cx));
        }
        let icon = a.icon_index();
        let grid =
            row()
                .flex_wrap()
                .pl(px(42.))
                .gap(px(6.))
                .children(ICONS.iter().enumerate().map(|(i, (_, label, _, _))| {
                    let mut item = column()
                        .relative()
                        .flex_shrink_0()
                        .w(px(90.))
                        .items_center()
                        .gap_2()
                        .pt(px(10.))
                        .pb_2()
                        .rounded(px(14.))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .when(i == icon, |d| {
                            d.bg(rgba(self.accent() << 8 | 36))
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .hover(|d| d.bg(rgba(0x88889922)))
                        .child(img(logo(i)).size(px(52.)))
                        .child(*label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(Look(Icon(i)), cx)),
                        );
                    if a.live.glass_test && a.live.probe && i == 3 {
                        item = item
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    |b: Bounds<Pixels>, _, win, _| {
                                        let center = b.center();
                                        assert!((win.ui_zoom() - 0.9).abs() < 0.001);
                                        println!(
                                            "DRAG_READY {} {}",
                                            f32::from(center.x) * win.ui_zoom(),
                                            f32::from(center.y) * win.ui_zoom()
                                        );
                                    },
                                )
                                .absolute()
                                .inset_0()
                                .size_full(),
                            )
                            .on_mouse_move(|_, _, _| println!("DRAG_HOVER"));
                    }
                    item
                }));
        let icons = card()
            .child(heading(52, "应用图标", ICONS[icon].2))
            .child(grid)
            .child(
                div()
                    .pl(px(50.))
                    .text_size(px(12.))
                    .opacity(0.7)
                    .child("应用内标志和托盘会一起更换；Wayland 窗口图标由系统决定。"),
            );
        let target = if a.glass { 1. } else { 0. };
        let (old, start, from) = a
            .live
            .reveal
            .get()
            .unwrap_or((a.glass, Instant::now(), target));
        let t = (start.elapsed().as_secs_f32() / 0.24).min(1.);
        let f = from + ((if old { 1. } else { 0. }) - from) * chrome::ease(t, [0.2, 0., 0., 1.]);
        a.live.reveal.set(Some(if old == a.glass {
            (old, start, from)
        } else {
            (a.glass, Instant::now(), f)
        }));
        if (target - f).abs() > 0.001 {
            win.request_animation_frame()
        }
        let glass = card()
            .child(
                heading(
                    69,
                    "增强毛玻璃",
                    "模糊设置卡片、搜索框和统计卡片后的背景图片",
                )
                .child(
                    div()
                        .w(px(48.))
                        .h(px(28.))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(rgb(mix(0x888899, self.accent(), f)))
                        .child(
                            div()
                                .relative()
                                .left(px(6. + 17. * f))
                                .top(px(6. - 3. * f))
                                .size(px(16. + 6. * f))
                                .rounded_full()
                                .bg(rgb(if self.light || !a.glass {
                                    0xffffff
                                } else {
                                    0x36275d
                                })),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.act(Look(Glass), cx)),
                        ),
                ),
            )
            .when(f > 0., |d| {
                d.child(
                    div()
                        .overflow_hidden()
                        .h(px(30. * f))
                        .opacity(f)
                        .child(self.slider("模糊半径", Range::Radius, a.radius, 12, 64, cx)),
                )
            });
        view.child("背景图片")
            .child(background)
            .child("玻璃效果")
            .child(glass)
            .child(icons)
    }
}
impl Shell {
    // The original "ripple" now crossfades the old and new root snapshots.
    // Capture the app surface only; avoid delaying settings if no frame is available.
    pub(super) fn fade_look(&mut self, change: Change, cx: &mut Context<Player>) {
        let a = &mut self.state.appearance;
        a.live.pending += 1;
        let pending = a.live.pending;
        match change {
            Change::Color(i) if a.color == i => return,
            Change::Mode(i) if a.mode.unwrap_or_default() as usize == i => return,
            Change::Source(i) if a.source as usize == i => return,
            _ => {}
        }
        let (tx, rx) = std::sync::mpsc::channel();
        *gpui_renderer_wgpu::BACKDROP.lock().unwrap() = Some(tx);
        cx.spawn(async move |this, cx| {
            let image = cx
                .background_executor()
                .spawn(async move {
                    let (w, h, bytes) = rx.recv_timeout(Duration::from_millis(360)).ok()?;
                    Some(crate::controls::texture(image::RgbaImage::from_raw(
                        w, h, bytes,
                    )?))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                if s.state.appearance.live.pending != pending {
                    return;
                }
                if s.page == Page::Settings && s.settings.tab == settings::Tab::Appearance {
                    s.state.appearance.live.fading = image.map(|old| (Instant::now(), old));
                }
                s.change_look(change, cx);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn appearance_ready(&mut self) -> bool {
        let a = &mut self.state.appearance;
        if a.live.glass_test {
            self.settings
                .test_scroll
                .as_ref()
                .unwrap()
                .scroll_to_bottom();
            if a.live.photo.is_none() || a.live.loaded != a.live.generation {
                return false;
            }
            a.live.probe = true;
            if a.icon != "wave"
                || a.radius != 48
                || a.live
                    .changed
                    .is_some_and(|t| t.elapsed().as_millis() < 500)
            {
                return false;
            }
            assert!(a.glass);
            println!("PASS 90% zoom Wayland icon hit, live glass and 48px radius");
            return true;
        }
        if a.color != 2 {
            a.live.probe = true;
            return false;
        }
        if a.strength == 40 || a.live.fading.is_some() {
            return false;
        }
        if a.live
            .changed
            .is_some_and(|t| t.elapsed().as_millis() < 350)
        {
            return false;
        }
        assert_eq!(
            a.live.accent,
            if self.state.light { 0x00807a } else { 0x46ccbc }
        );
        assert!(a.live.photo.is_some());
        assert!(a.live.saw_fade);
        assert!(a.strength.abs_diff(65) <= 1);
        println!(
            "PASS 320ms crossfade intermediate frame and tint drag to {}",
            a.strength
        );
        println!(
            "PASS appearance swatch applied, background decoded, accent={:06x}",
            a.live.accent
        );
        true
    }
    pub(super) fn change_look(&mut self, change: Change, cx: &mut Context<Player>) {
        let a = &mut self.state.appearance;
        match change {
            Change::Icon(i) => {
                a.icon = ICONS[i].0.into();
                #[cfg(target_os = "linux")]
                let _ = self.desktop.icons.try_send(i);
                #[cfg(windows)]
                self.desktop.set_icon(i);
            }
            Change::Glass => {
                a.glass = !a.glass;
            }
            Change::Mode(i) => a.mode = Some([Mode::System, Mode::Light, Mode::Dark][i]),
            Change::Source(i) => a.source = [Source::Manual, Source::Cover, Source::System][i],
            Change::Color(i) if a.source == Source::Manual && i < COLORS.len() => a.color = i,
            Change::Color(_) => return,
            Change::Tint(i) => {
                a.live.custom = false;
                a.select_tint(match i {
                    0 => Tint::Accent,
                    1 => Tint::Neutral,
                    _ => Tint::Color(TINTS[i - 2]),
                })
            }
            Change::Custom => {
                a.live.custom = !a.live.custom;
                if a.live.custom {
                    a.select_tint(Tint::Color(a.custom()))
                }
            }
            Change::Value(kind, v) => match kind {
                Range::Mixer(_) => return,
                Range::FadeMs(i) => self.state.prefs.durations[i] = v.into(),
                Range::TranslationScale => self.state.prefs.translation = v as i16,
                Range::EmphasisMs => self.state.prefs.threshold = v.into(),
                // The renderer multiplies its 1.5px base radius by a stored percentage.
                Range::LyricBlur => self.state.prefs.blur = ((v * 100 + 1) / 3) as i16,
                Range::LyricSize => self.state.lyric_size = v as i16,
                Range::LyricSpacing => self.state.lyric_spacing = v as i16,
                Range::LyricOffset => self.state.offset = i32::from(v) - 30000,
                Range::CoverRadius => self.state.prefs.cover_radius = v.min(80) as u8,
                Range::CoverDim => self.state.prefs.cover_dim = stepped(v, 0, 80) as u8,
                Range::Strength => {
                    if a.tint != Tint::Neutral {
                        a.strength = v.min(100)
                    }
                }
                Range::Text => a.text = stepped(v, 85, 150),
                Range::Zoom => a.zoom = stepped(v, 25, 1000),
                Range::Radius => {
                    a.radius = radius(v);
                }
                Range::Channel(shift) => {
                    a.tint =
                        Tint::Color((a.custom() & !(255 << shift)) | ((v.min(255) as u32) << shift))
                }
                Range::Blur => {
                    a.blur = stepped(v, 0, 100);
                    a.load_image(cx)
                }
                Range::Opacity => a.opacity = stepped(v, 0, 100),
                Range::Dim => a.dim = stepped(v, 0, 80),
            },
            Change::Fonts => {
                if a.live.fonts.is_empty() {
                    let mut fonts = cx.text_system().all_font_names();
                    fonts.sort();
                    fonts.dedup();
                    fonts.retain(|v| v != "MiSans" && !v.starts_with('.'));
                    fonts.insert(0, "MiSans".into());
                    a.live.fonts = fonts;
                }
                a.live.picker = !a.live.picker;
                return;
            }
            Change::Font(i) => {
                a.font = a.live.fonts[i].clone();
                a.live.picker = false
            }
            Change::Clear => {
                a.image = None;
                a.load_image(cx)
            }
            Change::Pick => {
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("选择背景图片".into()),
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = dialog.await
                        && let Some(path) = paths.first()
                    {
                        let _ = this.update(cx, |p, cx| {
                            let s = p.shell.as_mut().unwrap();
                            s.state.appearance.image = Some(path.clone());
                            s.state.appearance.load_image(cx);
                            s.save();
                            cx.notify();
                        });
                    }
                })
                .detach();
                return;
            }
        }
        let stamp = Instant::now();
        a.live.changed = Some(stamp);
        if matches!(change, Change::Value(..)) {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let _ = this.update(cx, |p, _| {
                    let s = p.shell.as_mut().unwrap();
                    if s.state.appearance.live.changed == Some(stamp) {
                        s.save()
                    }
                });
            })
            .detach();
        } else {
            self.save()
        }
    }
}
impl Player {
    pub(super) fn verify_appearance(&mut self, cx: &mut Context<Self>) {
        use Change::*;
        assert!(settings::results("背景偏色 强度").next().unwrap().0 == settings::Tab::Appearance);
        self.act(Action::Preferences(settings::Tab::Appearance), cx);
        let light = std::env::var_os("NERI_LIGHT").is_some();
        for change in [
            Mode(0),
            Mode(if light { 1 } else { 2 }),
            Source(1),
            Color(5),
            Source(0),
            Value(Range::Strength, 0),
            Tint(1),
            Tint(2),
            Value(Range::Text, 151),
        ] {
            self.act(Look(change), cx)
        }
        let a = &mut self.shell.as_mut().unwrap().state.appearance;
        assert_eq!((a.color, a.strength, a.text), (0, 12, 150));
        a.image = Some("B.png".into());
        a.load_image(cx);
        for change in [
            Value(Range::Text, 106),
            Value(Range::Zoom, 100),
            Value(Range::Opacity, 20),
            Value(Range::Dim, 0),
            Tint(0),
            Value(Range::Strength, 40),
        ] {
            self.act(Look(change), cx)
        }
        let state: State = serde_json::from_slice(
            &serde_json::to_vec(&self.shell.as_ref().unwrap().state).unwrap(),
        )
        .unwrap();
        assert_eq!(state.appearance.text, 105);
        if std::env::var_os("NERI_GLASS_CAPTURE").is_some() {
            let path = PathBuf::from(std::env::var_os("NERI_DRAG_TEST").unwrap()).join("Glass.png");
            image::RgbImage::from_fn(1280, 800, |x, y| {
                let wave = if (x + y * 2) % 96 < 48 { 36 } else { 0 };
                image::Rgb([40 + (x / 12) as u8 + wave, 52 + (y / 13) as u8, 136 + wave])
            })
            .save(&path)
            .unwrap();
            self.shell.as_mut().unwrap().state.appearance.image = Some(path);
            for change in [
                Value(Range::Zoom, 90),
                Value(Range::Opacity, 75),
                Value(Range::Blur, 0),
                Glass,
                Glass,
                Value(Range::Radius, 35),
            ] {
                self.act(Look(change), cx)
            }
            let a = &mut self.shell.as_mut().unwrap().state.appearance;
            assert_eq!((a.radius, a.glass), (36, true));
            a.live.glass_test = true;
            self.shell
                .as_mut()
                .unwrap()
                .settings
                .test_scroll
                .get_or_insert_default()
                .scroll_to_bottom();
        }
        assert_eq!(
            state.appearance.mode,
            Some(if light {
                self::Mode::Light
            } else {
                self::Mode::Dark
            })
        );
        println!(
            "PASS appearance search, disabled manual swatches, tint restoration, text clamp and JSON reload"
        );
    }
}
