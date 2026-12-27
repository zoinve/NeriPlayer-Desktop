use super::*;

mod controls;
mod stage;
use controls::Slider;
use stage::{Palette, THEMES};

// Keep the original five persisted font IDs independent of menu order.
const FONTS: [&str; 12] = [
    "MiSans",
    "Microsoft YaHei",
    "SimSun",
    "Segoe UI",
    "Noto Sans CJK SC",
    "应用默认字体",
    "PingFang SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "SimHei",
    "KaiTi",
    "Inter",
];
const APP_FONT: usize = 5;
const FONT_MENU: [usize; 11] = [APP_FONT, 0, 1, 6, 7, 8, 9, 10, 2, 11, 3];
const DETAILS: [&str; 5] = ["翻译与注音", "译文", "音译", "下一句", "不显示"];
const WEIGHTS: [i16; 6] = [400, 500, 600, 700, 800, 900];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Style {
    size: i16,
    theme: usize,
    layout: usize,
    align: usize,
    sweep: usize,
    detail: usize,
    track: bool,
    bold: bool,
    font: usize,
    custom_font: Option<String>,
    width: i16,
    spacing: f32,
    secondary: i16,
    stroke: f32,
    stroke_enabled: Option<bool>,
    shadow: i16,
    shadow_enabled: Option<bool>,
    glow: i16,
    opacity: i16,
    background: usize,
    alpha: i16,
    weight: i16,
    colors: Option<Palette>,
    #[serde(skip)]
    editing_color: Option<usize>,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            size: 36,
            theme: 0,
            layout: 0,
            align: 1,
            sweep: 0,
            detail: 1,
            track: true,
            bold: true,
            font: APP_FONT,
            custom_font: None,
            width: 860,
            spacing: 0.,
            secondary: 55,
            stroke: 0.5,
            stroke_enabled: None,
            shadow: 1,
            shadow_enabled: None,
            glow: 0,
            opacity: 100,
            background: 0,
            alpha: 55,
            weight: 700,
            colors: None,
            editing_color: None,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Edit {
    Theme(usize),
    Layout(usize),
    Align(usize),
    Sweep(usize),
    Detail(usize),
    Track,
    Weight(i16),
    Font(usize),
    OtherFont,
    CustomFont(&'static str),
    Background(usize),
    Stroke,
    Shadow,
    Glow,
    PickColor(usize),
    Reset,
}
impl Style {
    pub(super) fn edit(&mut self, op: Edit) {
        use Edit::*;
        match op {
            Theme(i) => {
                self.theme = i % THEMES.len();
                self.colors = None;
            }
            Layout(i) => self.layout = i % 3,
            Align(i) => self.align = i % 3,
            Sweep(i) => self.sweep = i % 3,
            Detail(i) => self.detail = i,
            Track => self.track = !self.track,
            Weight(weight) => {
                self.weight = weight;
                self.bold = weight >= 600;
            }
            Font(i) => {
                self.font = i;
                self.custom_font = None;
            }
            OtherFont => {
                let id = self.font % FONTS.len();
                self.custom_font.get_or_insert_with(|| {
                    if id == APP_FONT {
                        String::new()
                    } else {
                        FONTS[id].to_owned()
                    }
                });
            }
            CustomFont(name) => self.custom_font = Some(name.to_owned()),
            Background(i) => self.background = i % 3,
            Stroke => {
                self.stroke_enabled = Some(!self.has_stroke());
                self.stroke = self.stroke.clamp(0.5, 4.);
            }
            Shadow => self.shadow_enabled = Some(!self.has_shadow()),
            Glow => self.glow = if self.glow > 0 { 0 } else { 8 },
            PickColor(i) => self.editing_color = (self.editing_color != Some(i)).then_some(i),
            Reset => *self = Self::default(),
        }
    }
    // Older configurations used zero as the off switch.
    fn has_stroke(&self) -> bool {
        self.stroke_enabled.unwrap_or(self.stroke > 0.)
    }
    fn has_shadow(&self) -> bool {
        self.shadow_enabled.unwrap_or(self.shadow > 0)
    }
    fn weight(&self) -> i16 {
        if !self.bold && self.weight == 700 {
            400
        } else {
            self.weight.clamp(100, 900)
        }
    }
    fn font_controls(&self, cx: &Context<Player>) -> Div {
        use super::Action::DesktopStyle as Set;
        use Edit::*;
        let detail = self.detail % DETAILS.len();
        let first = usize::from(detail != 0);
        let weight = self.weight();
        let mut weights = WEIGHTS.to_vec();
        let selected_weight = weights.binary_search(&weight).unwrap_or_else(|i| {
            weights.insert(i, weight);
            i
        });
        let font = self.font % FONTS.len();
        let custom = self.custom_font.is_some() || font == 4;
        let selected_font = if custom {
            FONT_MENU.len()
        } else {
            FONT_MENU.iter().position(|&id| id == font).unwrap_or(0)
        };
        column()
            .gap_1()
            .child(controls::card(
                "第二行",
                if self.layout % 3 == 1 {
                    div().opacity(0.5).child(preferences::tr(DETAILS[detail]))
                } else {
                    select::trigger(
                        DETAILS[first..].iter().copied(),
                        detail - first,
                        |i| Set(Detail(first + i)),
                        cx,
                    )
                },
            ))
            .child(controls::card(
                "字体",
                select::trigger(
                    FONT_MENU.iter().map(|&id| FONTS[id]).chain(["其他字体…"]),
                    selected_font,
                    |i| match FONT_MENU.get(i) {
                        Some(&id) => Set(Font(id)),
                        None => Set(OtherFont),
                    },
                    cx,
                ),
            ))
            .child(settings::Reveal(
                "desktop-other-font",
                custom,
                if custom {
                    // Keep the names stable for the Copy actions held by the animated menu.
                    static SYSTEM_FONTS: std::sync::OnceLock<Vec<String>> =
                        std::sync::OnceLock::new();
                    let fonts = SYSTEM_FONTS.get_or_init(|| {
                        let mut names = cx.text_system().all_font_names();
                        names.retain(|name| !name.starts_with('.'));
                        names.sort();
                        names.dedup();
                        names
                    });
                    let current = self.custom_font.as_deref().unwrap_or(FONTS[font]);
                    let selected = fonts.iter().position(|name| name == current);
                    let extra = selected.is_none();
                    let label = if current.is_empty() {
                        "选择系统字体"
                    } else {
                        current
                    };
                    vec![controls::card(
                        "系统字体",
                        select::trigger(
                            extra
                                .then(|| label.to_owned())
                                .into_iter()
                                .chain(fonts.iter().cloned()),
                            selected.unwrap_or(0),
                            |i| {
                                if extra && i == 0 {
                                    Set(OtherFont)
                                } else {
                                    Set(CustomFont(&fonts[i - usize::from(extra)]))
                                }
                            },
                            cx,
                        ),
                    )]
                } else {
                    vec![div()]
                },
            ))
            .child(controls::card(
                "字重",
                select::trigger(
                    weights.iter().map(i16::to_string),
                    selected_weight,
                    |i| Set(Weight(weights[i])),
                    cx,
                ),
            ))
    }
}

// GPUI highlight ranges are UTF-8 byte offsets. Keep punctuation and spaces from
// the displayed line, even when the timed tokens don't contain them.
pub(super) fn verify_highlight(line: &neri_library::lyrics::parser::LyricLine) {
    assert_eq!(highlight(line, 100, None, 0), "测".len());
    assert_eq!(highlight(line, 700, None, 0), "测试".len());
    assert_eq!(highlight(line, 1000, None, 0), "测试窗".len());
    assert_eq!(highlight(line, 1000, None, 2), line.text.len());
    println!("PASS desktop word sweep: UTF-8 boundaries, inter-word pause and whole line");
}
fn highlight(
    line: &neri_library::lyrics::parser::LyricLine,
    ms: u64,
    next: Option<u64>,
    sweep: usize,
) -> usize {
    if sweep == 2 {
        return line.text.len();
    }
    let prefix = |text: &str, start: u64, duration: u64| {
        let fraction = ms.saturating_sub(start) as f64 / duration.max(1) as f64;
        let count = (fraction.min(1.) * text.chars().count() as f64).ceil() as usize;
        text.char_indices()
            .nth(count)
            .map_or(text.len(), |(i, _)| i)
    };
    if sweep == 0 && !line.words.is_empty() {
        let mut offset = 0;
        for word in &line.words {
            if ms < word.start_ms {
                return offset;
            }
            let Some(skip) = line.text[offset..].find(&word.text) else {
                return highlight(line, ms, next, 1);
            };
            offset += skip;
            if ms < word.start_ms.saturating_add(word.duration_ms) {
                return offset + prefix(&word.text, word.start_ms, word.duration_ms);
            }
            offset += word.text.len();
        }
        return line.text.len();
    }
    let duration = if line.duration_ms > 0 {
        line.duration_ms
    } else {
        next.filter(|&v| v > line.start_ms)
            .map_or(4000, |v| v - line.start_ms)
    };
    prefix(&line.text, line.start_ms, duration)
}

#[derive(Default)]
pub(super) struct Panels {
    dragging: Option<Slider>,
    windows: [Option<WindowHandle<Panel>>; 2],
    opening: [bool; 2],
}
#[derive(Default, PartialEq, Clone)]
struct Display {
    accent: u32,
    title: String,
    playing: bool,
    text: String,
    translation: String,
    roman: String,
    style: Style,
    family: String,
    previous: String,
    next: String,
    following: String,
    odd: bool,
    lit: usize,
    seconds: u64,
    light: bool,
}
impl Display {
    fn sample(audio: Option<&Audio>, state: &State) -> Self {
        let style = &state.desktop;
        let font = style.font % FONTS.len();
        let mut d = Self {
            light: state.light,
            accent: state.accent(),
            style: style.clone(),
            family: match style.custom_font.as_deref() {
                Some("") => state.appearance.font.clone(),
                Some(name) => name.to_owned(),
                None if font == APP_FONT => state.appearance.font.clone(),
                None => FONTS[font].to_owned(),
            },
            ..Default::default()
        };
        let Some(a) = audio else { return d };
        if let Some(track) = a.queue.current() {
            d.title = format!("{} · {}", track.title, track.artist);
        }
        d.playing = a.engine.is_playing;
        let pos = a.engine.position_ms();
        d.seconds = pos / 1000;
        let ms = pos.saturating_add_signed(state.lyric_offset(a) as i64);
        let lines = &a.lyrics.lines;
        if let Some(line) = lines
            .partition_point(|l| l.start_ms <= ms)
            .checked_sub(1)
            .and_then(|i| lines.get(i).map(|line| (i, line)))
        {
            let (index, line) = line;
            d.odd = index % 2 != 0;
            if let Some(prev) = index.checked_sub(1).and_then(|i| lines.get(i)) {
                d.previous.clone_from(&prev.text);
            }
            let next = lines.get(index + 1);
            if let Some(n) = next {
                d.next.clone_from(&n.text)
            }
            if d.style.layout % 3 == 2 && d.style.detail == 3 {
                if let Some(n) = lines.get(index + 2) {
                    d.following.clone_from(&n.text);
                }
            }
            d.lit = highlight(line, ms, next.map(|l| l.start_ms), d.style.sweep % 3);
            d.text = line.text.clone();
            if state.translation || d.style.detail == 1 {
                d.translation = line.translation.clone().unwrap_or_default();
            }
            if state.roman || d.style.detail == 2 {
                d.roman = line.roman.clone().unwrap_or_default();
            }
        }
        d
    }
}
struct Panel {
    hovered: bool,
    player: WeakEntity<Player>,
    lyrics: bool,
    display: Display,
    rendered: bool,
}
impl Panels {
    pub(super) fn lyrics_visible(&self) -> bool {
        self.opening[1] || self.windows[1].is_some()
    }
    pub(super) fn toggle(&mut self, lyrics: bool, cx: &mut Context<Player>) {
        let i = lyrics as usize;
        if self.opening[i] {
            return;
        }
        if let Some(w) = self.windows[i].take() {
            if w.update(cx, |_, win, _| win.remove_window()).is_ok() {
                return;
            }
        }
        self.opening[i] = true;
        let dims = if lyrics {
            size(px(860.), px(218.))
        } else {
            size(px(420.), px(138.))
        };
        let options = WindowOptions {
            app_id: Some("io.neriplayer.Native".into()),
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, dims, cx))),
            window_min_size: Some(if lyrics {
                size(px(360.), px(110.))
            } else {
                size(px(350.), px(124.))
            }),
            window_background: if lyrics {
                WindowBackgroundAppearance::Transparent
            } else {
                Default::default()
            },
            kind: if lyrics {
                WindowKind::Floating
            } else {
                WindowKind::Normal
            },
            titlebar: None,
            ..Default::default()
        };
        let player = cx.weak_entity();
        let task = cx.open_window(options, move |win, cx| {
            win.set_window_title(if lyrics {
                "NeriPlayer · 桌面歌词"
            } else {
                "NeriPlayer · 迷你播放"
            });
            cx.new(|_| Panel {
                hovered: false,
                player,
                lyrics,
                display: Default::default(),
                rendered: false,
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                s.panels.opening[i] = false;
                match result {
                    Ok(w) => s.panels.windows[i] = Some(w),
                    Err(_) => s.status = "独立窗口创建失败".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn publish(&mut self, a: Option<&Audio>, state: &State, cx: &mut Context<Player>) {
        if self.windows.iter().all(Option::is_none) {
            return;
        }
        let display = Display::sample(a, state);
        for slot in &mut self.windows {
            if let Some(handle) = *slot {
                if handle
                    .update(cx, |panel, _, cx| {
                        if panel.display != display {
                            panel.display = display.clone();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    *slot = None;
                }
            }
        }
    }
    pub(super) fn verify(&self, cx: &mut Context<Player>) {
        for w in self.windows {
            w.unwrap()
                .update(cx, |panel, _, _| {
                    assert!(panel.rendered && panel.display.playing);
                    assert_eq!(panel.display.text, "测试窗口");
                    assert_eq!(panel.display.translation, "Test window");
                    assert_eq!(panel.display.roman, "ce shi chuang kou");
                })
                .unwrap();
        }
        println!(
            "PASS two native windows: mini transport + desktop lyrics, translation and romanization"
        );
    }
}
impl Render for Panel {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rendered = true;
        let d = &self.display;
        let light = !self.lyrics && d.light;
        let (bg, fg, accent) = if light {
            (0xf8f7fe, 0x242135, 0x6040c5)
        } else {
            (0x201e2b, 0xf7f6fc, 0xc6afff)
        };
        let control = |label: &'static str, action: Action| {
            div()
                .px_2()
                .cursor_pointer()
                .rounded_md()
                .hover(|v| v.bg(rgb(0x7659d9)).text_color(rgb(0xffffff)))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        let _ = p.player.update(cx, |player, cx| player.act(action, cx));
                    }),
                )
        };
        let mut view = column()
            .size_full()
            .p_3()
            .gap_1()
            .justify_center()
            .bg(rgba(
                bg << 8
                    | if self.lyrics {
                        d.style.background_alpha(self.hovered)
                    } else {
                        255
                    },
            ))
            .text_color(rgb(fg))
            .text_center()
            .when(!self.lyrics || self.hovered || d.style.track, |v| {
                v.child(
                    row()
                        .text_sm()
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(if self.lyrics && !d.style.track {
                                    "⋯".into()
                                } else if d.title.is_empty() {
                                    "NeriPlayer".into()
                                } else {
                                    d.title.clone()
                                })
                                .on_mouse_down(MouseButton::Left, |_, win, _| {
                                    win.start_window_move()
                                }),
                        )
                        .when(!self.lyrics || self.hovered, |bar| {
                            bar.child(div().px_2().cursor_pointer().child("×").on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|panel, _, win, cx| {
                                    let _ = panel.player.update(cx, |p, cx| {
                                        p.shell.as_mut().unwrap().panels.windows
                                            [panel.lyrics as usize] = None;
                                        cx.notify();
                                    });
                                    win.remove_window()
                                }),
                            ))
                        }),
                )
            });
        if self.lyrics && !d.text.is_empty() {
            view = view.child(
                d.stage(f32::from(win.viewport_size().height) - 84.)
                    .on_mouse_down(MouseButton::Left, |_, win, _| win.start_window_move()),
            );
        } else if !d.text.is_empty() {
            view = view.child(
                div()
                    .truncate()
                    .text_color(rgb(accent))
                    .text_size(px(17.))
                    .child(d.text.clone()),
            );
        }
        view.when(!self.lyrics || self.hovered, |v| {
            v.child(
                row()
                    .justify_center()
                    .child(time(d.seconds * 1000))
                    .child(control("上一首", Action::Next(false)))
                    .child(control(
                        if d.playing { "暂停" } else { "播放" },
                        Action::Toggle,
                    ))
                    .child(control("下一首", Action::Next(true))),
            )
        })
        .id("panel-root")
        .on_hover(cx.listener(|panel, over: &bool, _, cx| {
            if panel.lyrics && panel.hovered != *over {
                panel.hovered = *over;
                cx.notify();
            }
        }))
    }
}
