use super::*;

const THEMES: [(&str, u32, u32); 7] = [
    ("极光", 0xa8f0ff, 0x26478d),
    ("经典", 0x5ad1ff, 0x125ab0),
    ("樱花", 0xffd6ea, 0x9d235d),
    ("落日", 0xffe29a, 0x953809),
    ("薄荷", 0x90ffd8, 0x046344),
    ("霓虹", 0xf7a8ff, 0x712da7),
    ("单色", 0xffffff, 0x151515),
];

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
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
}
impl Default for Style {
    fn default() -> Self {
        Self {
            size: 36,
            theme: 0,
            layout: 0,
            align: 1,
            sweep: 0,
            detail: 0,
            track: true,
            bold: true,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Edit {
    Size(i16),
    Theme(usize),
    Layout,
    Align,
    Sweep,
    Detail,
    Track,
    Bold,
    Reset,
}
impl Style {
    pub(super) fn edit(&mut self, op: Edit) {
        use Edit::*;
        match op {
            Size(d) => self.size = self.size.saturating_add(d).clamp(16, 96),
            Theme(i) => self.theme = i % THEMES.len(),
            Layout => self.layout = (self.layout % 3 + 1) % 3,
            Align => self.align = (self.align % 3 + 1) % 3,
            Sweep => self.sweep = (self.sweep % 3 + 1) % 3,
            Detail => self.detail = (self.detail % 5 + 1) % 5,
            Track => self.track = !self.track,
            Bold => self.bold = !self.bold,
            Reset => *self = Self::default(),
        }
    }
    pub(super) fn view(&self, cx: &mut Context<Player>) -> Div {
        use super::Action::DesktopStyle as Set;
        use Edit::*;
        column()
            .gap_2()
            .child(
                row()
                    .child(button("桌面歌词", false, Action::Panel(true), cx))
                    .child(button("−", false, Set(Size(-2)), cx))
                    .child(format!("{} px", self.size.clamp(16, 96)))
                    .child(button("+", false, Set(Size(2)), cx))
                    .child(button("粗体", self.bold, Set(Bold), cx))
                    .child(button("曲目信息", self.track, Set(Track), cx))
                    .child(button("重置样式", false, Set(Reset), cx)),
            )
            .child(
                row()
                    .child(button(
                        ["单句", "双句交替", "前后句"][self.layout % 3],
                        false,
                        Set(Layout),
                        cx,
                    ))
                    .child(button(
                        ["左对齐", "居中", "右对齐"][self.align % 3],
                        false,
                        Set(Align),
                        cx,
                    ))
                    .child(button(
                        ["逐字", "整行扫过", "整句高亮"][self.sweep % 3],
                        false,
                        Set(Sweep),
                        cx,
                    ))
                    .when(self.layout % 3 == 0, |v| {
                        v.child(button(
                            ["翻译与注音", "仅翻译", "仅注音", "下一句", "隐藏副行"]
                                [self.detail % 5],
                            false,
                            Set(Detail),
                            cx,
                        ))
                    }),
            )
            .child(
                row().children(
                    THEMES
                        .iter()
                        .enumerate()
                        .map(|(i, t)| button(t.0, self.theme == i, Set(Theme(i)), cx)),
                ),
            )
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
    windows: [Option<WindowHandle<Panel>>; 2],
    opening: [bool; 2],
}
#[derive(Default, PartialEq, Clone)]
struct Display {
    title: String,
    playing: bool,
    text: String,
    translation: String,
    roman: String,
    style: Style,
    previous: String,
    next: String,
    odd: bool,
    lit: usize,
    seconds: u64,
    light: bool,
}
impl Display {
    fn sample(audio: Option<&Audio>, state: &State) -> Self {
        let mut d = Self {
            light: state.light,
            style: state.desktop,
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
            d.lit = highlight(line, ms, next.map(|l| l.start_ms), d.style.sweep % 3);
            d.text = line.text.clone();
            if state.translation {
                d.translation = line.translation.clone().unwrap_or_default();
            }
            if state.roman {
                d.roman = line.roman.clone().unwrap_or_default();
            }
        }
        d
    }
}
struct Panel {
    player: WeakEntity<Player>,
    lyrics: bool,
    display: Display,
    rendered: bool,
}
impl Panels {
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
            window_min_size: Some(size(px(350.), px(124.))),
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
        let (bg, fg, accent) = if d.light {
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
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .text_center()
            .child(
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
                            .on_mouse_down(MouseButton::Left, |_, win, _| win.start_window_move()),
                    )
                    .child(
                        div()
                            .px_2()
                            .cursor_pointer()
                            .child("×")
                            .on_mouse_down(MouseButton::Left, |_, win, _| win.remove_window()),
                    ),
            );
        if self.lyrics && !d.text.is_empty() {
            let style = &d.style;
            let theme = THEMES[style.theme % THEMES.len()];
            let ink = if d.light { theme.2 } else { theme.1 };
            let layout = style.layout % 3;
            let mut before = Vec::new();
            let mut after = Vec::new();
            match layout {
                1 if d.odd => before.push(&d.next),
                1 => after.push(&d.next),
                2 => {
                    before.push(&d.previous);
                    after.push(&d.next);
                }
                _ => match style.detail % 5 {
                    0 => after.extend([&d.translation, &d.roman]),
                    1 => after.push(&d.translation),
                    2 => after.push(&d.roman),
                    3 => after.push(&d.next),
                    _ => {}
                },
            }
            let scale = if layout == 1 { 1. } else { 0.55 };
            let lines = before
                .iter()
                .chain(&after)
                .filter(|text| !text.is_empty())
                .count();
            let available = (f32::from(win.viewport_size().height) - 92.).max(24.);
            let font = (style.size.clamp(16, 96) as f32)
                .min(available / (1.25 * (1. + scale * lines as f32)))
                .max(13.);
            let aligned = |v: Div| match style.align % 3 {
                0 => v.text_left(),
                2 => v.text_right(),
                _ => v.text_center(),
            };
            let secondary = |text: &String| {
                aligned(
                    div()
                        .w_full()
                        .truncate()
                        .opacity(0.74)
                        .text_size(px(font * scale))
                        .line_height(px(font * scale * 1.25))
                        .child(text.clone()),
                )
            };
            let text = StyledText::new(d.text.clone()).with_highlights((d.lit > 0).then_some((
                0..d.lit,
                HighlightStyle {
                    color: Some(rgb(ink).into()),
                    ..Default::default()
                },
            )));
            view = view
                .children(before.into_iter().filter(|t| !t.is_empty()).map(secondary))
                .child(aligned(
                    div()
                        .w_full()
                        .truncate()
                        .text_color(rgb(if d.light { 0x898597 } else { 0xaba6ba }))
                        .text_size(px(font))
                        .line_height(px(font * 1.25))
                        .when(style.bold, |v| v.font_weight(FontWeight::BOLD))
                        .child(text),
                ))
                .children(after.into_iter().filter(|t| !t.is_empty()).map(secondary));
        } else if !d.text.is_empty() {
            view = view.child(
                div()
                    .truncate()
                    .text_color(rgb(accent))
                    .text_size(px(17.))
                    .child(d.text.clone()),
            );
        }
        view.child(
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
    }
}
