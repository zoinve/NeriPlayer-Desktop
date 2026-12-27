use super::Action::*;
use super::*;
use std::{collections::BTreeMap, time::Instant};

// Keep action ids and sparse overrides compatible with modules/shortcuts/bindings.ts.
type Entry = (&'static str, &'static str, u8, &'static str, &'static str);
const KEYS: [Entry; 17] = [
    (
        "toggle_play",
        "播放 / 暂停",
        55,
        "Mod+Shift+P",
        "Mod+Shift+P",
    ),
    (
        "previous",
        "上一首",
        12,
        "Mod+Shift+ArrowLeft",
        "Mod+Shift+ArrowLeft",
    ),
    (
        "next",
        "下一首",
        13,
        "Mod+Shift+ArrowRight",
        "Mod+Shift+ArrowRight",
    ),
    ("seek_back", "快退 5 秒", 56, "ArrowLeft", ""),
    ("seek_forward", "快进 5 秒", 57, "ArrowRight", ""),
    ("seek_back_large", "快退 30 秒", 58, "Shift+ArrowLeft", ""),
    (
        "seek_forward_large",
        "快进 30 秒",
        59,
        "Shift+ArrowRight",
        "",
    ),
    (
        "volume_up",
        "音量 +",
        19,
        "Mod+Shift+ArrowUp",
        "Mod+Shift+ArrowUp",
    ),
    (
        "volume_down",
        "音量 -",
        60,
        "Mod+Shift+ArrowDown",
        "Mod+Shift+ArrowDown",
    ),
    ("mute", "静音 / 取消静音", 20, "M", ""),
    ("shuffle", "随机播放", 18, "S", ""),
    ("repeat", "循环模式", 16, "R", ""),
    ("like", "喜欢 / 取消喜欢当前歌曲", 7, "L", "Mod+Alt+L"),
    (
        "desktop_lyrics",
        "打开 / 关闭桌面歌词",
        61,
        "D",
        "Mod+Alt+D",
    ),
    ("now_playing", "展开 / 收起播放页", 31, "Mod+P", ""),
    ("search", "跳转并聚焦搜索", 27, "Mod+F", ""),
    ("show_window", "显示主窗口", 30, "", "Mod+Alt+N"),
];
fn allowed(id: &str, global: bool) -> bool {
    if global {
        !matches!(id, "search" | "now_playing")
    } else {
        id != "show_window"
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Bindings {
    local: BTreeMap<String, String>,
    global: BTreeMap<String, String>,
}
#[derive(Clone, Copy)]
pub(super) enum Op {
    Record(usize, bool),
    Reset(usize),
    All,
}
#[derive(Default)]
pub(super) struct Recorder {
    pub target: Option<(usize, bool)>,
    start: Option<Instant>,
    error_since: Option<Instant>,
    note: String,
    pub probe: bool,
    fired: bool,
}
fn combo(key: &str, m: Modifiers) -> String {
    let mut out = String::new();
    let mac = cfg!(target_os = "macos");
    for (on, name) in [
        (if mac { m.platform } else { m.control }, "Mod+"),
        (mac && m.control, "Ctrl+"),
        (m.alt, "Alt+"),
        (m.shift, "Shift+"),
        (!mac && m.platform, "Meta+"),
    ] {
        if on {
            out.push_str(name)
        }
    }
    let name = match key {
        "escape" | "tab" | "shift" | "alt" | "control" | "ctrl" | "meta" | "super" | "capslock"
        | "" => return String::new(),
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "space" | " " => "Space",
        "enter" => "Enter",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "home" => "Home",
        "end" => "End",
        "insert" => "Insert",
        "MouseMiddle" | "MouseBack" | "MouseForward" => key,
        _ => {
            out.push_str(&key.to_uppercase());
            return out;
        }
    };
    out.push_str(name);
    out
}
fn trigger(value: &str) -> Option<String> {
    let mut parts = value.split('+').collect::<Vec<_>>();
    let key = parts.pop()?;
    let function = key
        .strip_prefix('F')
        .and_then(|v| v.parse::<u8>().ok())
        .is_some_and(|n| (1..=24).contains(&n));
    if parts.is_empty() && !function {
        return None;
    }
    let mut out = String::new();
    for m in parts {
        out.push_str(match m {
            "Mod" | "Ctrl" => "CTRL+",
            "Alt" => "ALT+",
            "Shift" => "SHIFT+",
            "Meta" => "LOGO+",
            _ => return None,
        });
    }
    let name = match key {
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "Enter" => "Return",
        "Space" => "space",
        "Backspace" => "BackSpace",
        "PageUp" => "Page_Up",
        "PageDown" => "Page_Down",
        "Home" | "End" | "Delete" | "Insert" => key,
        "=" => "equal",
        "-" => "minus",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        ";" => "semicolon",
        "'" => "apostrophe",
        "[" => "bracketleft",
        "]" => "bracketright",
        "\\" => "backslash",
        "`" => "grave",
        _ if function => key,
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => {
            return Some(out + &key.to_ascii_lowercase());
        }
        _ => return None,
    };
    Some(out + name)
}
impl Bindings {
    pub(super) fn search_label(&self) -> String {
        self.value(KEYS.iter().position(|k| k.0 == "search").unwrap(), false)
            .split('+')
            .map(keycap)
            .collect::<Vec<_>>()
            .join(" ")
    }
    fn value(&self, i: usize, g: bool) -> &str {
        let (id, _, _, local, global) = KEYS[i];
        if !allowed(id, g) {
            return "";
        }
        (if g { &self.global } else { &self.local })
            .get(id)
            .map(String::as_str)
            .unwrap_or(if g { global } else { local })
    }
    fn assign(&mut self, i: usize, g: bool, key: &str) -> Option<&'static str> {
        let old = (0..KEYS.len()).find(|&j| j != i && !key.is_empty() && self.value(j, g) == key);
        let map = if g { &mut self.global } else { &mut self.local };
        for (j, k) in old.map(|j| (j, "")).into_iter().chain([(i, key)]) {
            let (id, _, _, local, global) = KEYS[j];
            if k == if g { global } else { local } {
                map.remove(id);
            } else {
                map.insert(id.into(), k.into());
            }
        }
        old.map(|j| KEYS[j].1)
    }
    #[cfg(any(windows, target_os = "linux"))]
    pub(super) fn triggers(&self) -> Vec<desktop::Trigger> {
        KEYS.iter()
            .enumerate()
            .filter_map(|(i, &(id, _, _, _, _))| {
                let key = trigger(self.value(i, true))?;
                Some(desktop::Trigger {
                    id,
                    #[cfg(target_os = "linux")]
                    label: KEYS[i].1,
                    #[cfg(target_os = "linux")]
                    token: format!("{}_{}", id, key.replace('+', "_")),
                    key,
                })
            })
            .collect()
    }
}
impl Shell {
    fn save_keys(&mut self, global: bool) {
        self.save();
        #[cfg(any(windows, target_os = "linux"))]
        if global && self.state.shortcuts && !self.smoke {
            self.desktop
                .configure(true, self.state.bindings.triggers(), true);
        }
    }
    pub(super) fn binding(&mut self, op: Op) {
        let previous = self.recorder.target;
        self.recorder = Default::default();
        self.field = Default::default();
        let b = &mut self.state.bindings;
        match op {
            Op::Record(i, g) => {
                if allowed(KEYS[i].0, g) && previous != Some((i, g)) {
                    self.recorder.target = Some((i, g));
                    self.recorder.start = Some(Instant::now());
                }
            }
            Op::Reset(i) => {
                let changed = b.value(i, true) != KEYS[i].4;
                b.assign(i, false, KEYS[i].3);
                b.assign(i, true, KEYS[i].4);
                self.save_keys(changed);
            }
            Op::All => {
                let changed = !b.global.is_empty();
                *b = Default::default();
                self.save_keys(changed);
            }
        }
    }
    fn record(&mut self, i: usize, g: bool, key: &str) {
        if g && !key.is_empty() && !key.contains("Mouse") && trigger(key).is_none() {
            self.recorder.error_since.get_or_insert_with(Instant::now);
            self.recorder.note = if key.contains('+')
                || key
                    .strip_prefix('F')
                    .is_some_and(|n| n.parse::<u32>().is_ok())
            {
                "这个按键不能用作全局快捷键"
            } else {
                "全局快捷键至少需要一个修饰键（Ctrl / Alt / Shift）"
            }
            .into();
            return;
        }
        let old = self.state.bindings.assign(i, g, key);
        self.recorder = Default::default();
        if let Some(label) = old {
            self.recorder.note = format!("已从「{label}」上移除这个组合键")
        }
        self.save_keys(g);
    }
}
impl Player {
    pub(crate) fn mouse_key(&mut self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let s = self.shell.as_ref().unwrap();
        let key = match e.button {
            MouseButton::Middle if !(s.editing() || s.field.kind.is_some()) => "MouseMiddle",
            MouseButton::Navigate(NavigationDirection::Back) => "MouseBack",
            MouseButton::Navigate(NavigationDirection::Forward) => "MouseForward",
            _ => return,
        };
        if self.shortcut(key, e.modifiers, false, cx) {
            cx.stop_propagation()
        }
    }
    pub(super) fn shortcut(
        &mut self,
        key: &str,
        m: Modifiers,
        held: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let s = self.shell.as_mut().unwrap();
        let combo = combo(key, m);
        if let Some((i, g)) = s.recorder.target {
            if held {
                return true;
            }
            if key == "escape" {
                s.recorder = Default::default()
            } else if matches!(combo.as_str(), "Backspace" | "Delete") {
                s.record(i, g, "")
            } else if !combo.is_empty() {
                s.record(i, g, &combo)
            }
            cx.notify();
            return true;
        }
        if combo.is_empty() {
            return false;
        }
        let Some(i) = (0..KEYS.len()).find(|&i| s.state.bindings.value(i, false) == combo) else {
            return false;
        };
        let id = KEYS[i].0;
        if held
            && !matches!(
                id,
                "volume_up" | "volume_down" | "seek_forward" | "seek_back"
            )
        {
            return true;
        }
        if (s.queue_panel.blocks_input() || s.menu.is_some() || s.expanded && s.sheet.open)
            && id != "toggle_play"
        {
            return false;
        }
        let before = self.audio.as_ref().is_some_and(|a| a.engine.is_playing);
        self.run_shortcut(id, cx);
        if self.phase == 13
            && id == "toggle_play"
            && combo == "M"
            && self.shell.as_ref().unwrap().smoke
        {
            assert_ne!(before, self.audio.as_ref().unwrap().engine.is_playing);
            self.shell.as_mut().unwrap().recorder.fired = true;
        }
        true
    }
    pub(super) fn run_shortcut(&mut self, id: &str, cx: &mut Context<Self>) {
        use input::Kind;
        let s = self.shell.as_ref().unwrap();
        if s.recorder.target.is_some() {
            return;
        }
        let action = match id {
            "toggle_play" => Toggle,
            "previous" | "next" => Next(id == "next"),
            "volume_up" | "volume_down" => Volume(if id == "volume_up" { 5 } else { -5 }),
            "mute" => Mute,
            "shuffle" => Shuffle,
            "repeat" => Repeat,
            "like" => CurrentLike,
            "desktop_lyrics" => Panel(true),
            "now_playing" => Expand,
            "search" => {
                let kind = match s.page {
                    Page::Home if s.home.full.is_some() => Kind::PlaylistFilter,
                    Page::Netease if s.cloud.playlist() => Kind::PlaylistFilter,
                    Page::Home | Page::Netease => Kind::Cloud,
                    Page::Explore if s.explore.detail_page() => Kind::PlaylistFilter,
                    Page::Explore => Kind::Explore,
                    Page::Recent | Page::Downloads => Kind::RecentFilter,
                    Page::Stats => Kind::PlaylistFilter,
                    Page::Lists if s.selected.is_some() => Kind::PlaylistFilter,
                    Page::Server => Kind::ServerSearch,
                    Page::Settings => Kind::Settings,
                    _ => Kind::Local,
                };
                if s.expanded {
                    self.act(Expand, cx)
                }
                Edit(kind)
            }
            "seek_back" | "seek_forward" | "seek_back_large" | "seek_forward_large" => {
                if let Some(a) = &mut self.audio {
                    let step = if id.ends_with("large") { 30000 } else { 5000 };
                    let pos = a
                        .engine
                        .position_ms()
                        .saturating_add_signed(if id.contains("back") { -step } else { step });
                    let end = a.engine.duration_ms;
                    a.seek(if end == 0 { pos } else { pos.min(end) });
                    cx.notify()
                }
                return;
            }
            _ => return,
        };
        self.act(action, cx)
    }
    pub(super) fn verify_keys(&mut self, cx: &mut Context<Self>) {
        assert!(settings::results("全局 快捷键").next().unwrap().0 == settings::Tab::Keys);
        self.act(Preferences(settings::Tab::Keys), cx);
        let mut b = Bindings::default();
        assert_eq!(b.assign(1, true, "Mod+Shift+P"), Some("播放 / 暂停"));
        assert_eq!(b.value(0, true), "");
        assert_eq!(b.value(0, false), "Mod+Shift+P");
        assert_eq!(
            trigger("Mod+Shift+ArrowLeft").as_deref(),
            Some("CTRL+SHIFT+Left")
        );
        assert_eq!(trigger("F12").as_deref(), Some("F12"));
        assert_eq!(trigger("M"), None);
        assert_eq!(trigger("Mod+MouseBack"), None);
        self.act(Bind(Op::Record(2, true)), cx);
        self.shortcut("m", Default::default(), false, cx);
        assert!(self.shell.as_ref().unwrap().recorder.target.is_some());
        self.shortcut("escape", Default::default(), false, cx);
        self.act(Bind(Op::Record(2, false)), cx);
        self.shortcut("delete", Default::default(), false, cx);
        assert_eq!(
            self.shell.as_ref().unwrap().state.bindings.value(2, false),
            ""
        );
        self.act(Bind(Op::Reset(2)), cx);
        assert_eq!(
            self.shell.as_ref().unwrap().state.bindings.value(2, false),
            "Mod+Shift+ArrowRight"
        );
        self.act(Bind(Op::All), cx);
        self.act(Bind(Op::Record(1, true)), cx);
        self.shortcut("f9", Default::default(), false, cx);
        self.act(Bind(Op::Record(2, false)), cx);
        self.shortcut("MouseBack", Default::default(), false, cx);
        let b = &self.shell.as_ref().unwrap().state.bindings;
        assert_eq!(b.value(2, false), "MouseBack");
        assert_eq!(b.value(1, true), "F9");
        #[cfg(target_os = "linux")]
        assert!(
            b.triggers()
                .iter()
                .any(|t| t.id == "previous" && t.key == "F9")
        );
        self.act(Bind(Op::All), cx);
        #[cfg(windows)]
        {
            let s = self.shell.as_mut().unwrap();
            let invalid = desktop::Trigger {
                id: "previous",
                key: "Unsupported".into(),
            };
            s.desktop.configure(true, vec![invalid], false);
            assert_eq!(s.desktop.failed_keys, ["previous"]);
            s.desktop.configure(false, vec![], false);
            assert!(s.desktop.failed_keys.is_empty());
            s.desktop
                .configure(s.state.shortcuts, s.state.bindings.triggers(), false);
            println!("PASS Windows shortcut failure isolated to one action and cleared on disable");
        }
        println!(
            "PASS shortcut scope isolation, global validation, escape, delete, reset and Portal accelerators"
        );
    }
}
fn keycap(key: &str) -> &str {
    match key {
        "Mod" => {
            if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            }
        }
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "MouseMiddle" => "中键",
        "MouseBack" => "鼠标侧键 1",
        "MouseForward" => "鼠标侧键 2",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "Delete" => "Del",
        "Backspace" => "⌫",
        _ => key,
    }
}
#[derive(gpui::IntoElement)]
struct ShortcutRow(usize, u32, Div);

impl gpui::RenderOnce for ShortcutRow {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(("shortcut-hover", self.0), cx, |_, _| {
            (
                false,
                std::cell::RefCell::new(chrome::Transition::default()),
            )
        });
        let (over, motion) = state.read(cx);
        let t = motion
            .borrow_mut()
            .sample(*over, 140., [0.2, 0., 0., 1.], win);
        self.2
            .id(("shortcut-row", self.0))
            .bg(rgba(self.1 << 8 | (13. * t).round() as u32))
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh();
            })
    }
}

impl Shell {
    pub(super) fn keys_verified(&self) -> bool {
        if !self.recorder.fired {
            return false;
        }
        let state: State = serde_json::from_slice(
            &std::fs::read(
                PathBuf::from(std::env::var_os("NERI_DRAG_TEST").unwrap())
                    .join("drag-fixture.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(state.bindings.value(0, false), "M");
        assert_eq!(state.bindings.value(9, false), "");
        assert_eq!(state.bindings.value(0, true), "Mod+Shift+P");
        println!(
            "PASS Wayland M toggled actual engine, conflict transferred from mute, disk reload preserved global"
        );
        true
    }
    pub(super) fn key_table(&self, win: &mut Window, cx: &mut Context<Player>) -> Div {
        let b = &self.state.bindings;
        let rec = &self.recorder;
        let accent = self.state.accent();
        let (ink, muted, error) = if self.state.light {
            (0x1d1d1f, 0x64636e, 0xba1a1a)
        } else {
            (0xf2f2f5, 0xaaa9b5, 0xffb4ab)
        };
        let mut root = column()
            .flex_none()
            .gap(px(10.))
            .text_size(px(12.))
            .text_color(rgb(muted));
        let reset = row()
            .flex_none()
            .gap(px(4.))
            .px(px(12.))
            .py(px(4.))
            .rounded_full()
            .border_1()
            .border_color(rgba(ink << 8 | 0x15))
            .bg(rgba(ink << 8 | 0x0d))
            .font_weight(FontWeight::MEDIUM)
            .child(symbol(38, 16.))
            .child("全部恢复默认");
        let reset = if b.local.is_empty() && b.global.is_empty() {
            reset.opacity(0.45)
        } else {
            reset
                .cursor_pointer()
                .hover(move |d| d.bg(rgba(ink << 8 | 0x18)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Bind(Op::All), cx)),
                )
        };
        root = root.child(
            row()
                .px(px(4.))
                .pt(px(4.))
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child("点击按键框后按下新的组合键或鼠标键，Esc 取消，Backspace 清除"),
                )
                .child(reset),
        );
        let line = || row().gap(px(8.)).px(px(10.)).py(px(6.)).flex_none();
        let cell = || row().flex_1().min_w_0().gap(px(4.));
        let name = || cell().flex_grow(1.3).gap(px(10.));
        let mut table = column()
            .flex_none()
            .p(px(6.))
            .rounded(px(16.))
            .bg(rgba(0x9999aa18))
            .child(
                line()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(11.))
                    .child(name().child("操作"))
                    .child(cell().child("应用内"))
                    .child(cell().child("全局"))
                    .child(div().flex_none().w(px(32.))),
            );
        for (i, &(id, label, icon, _, _)) in KEYS.iter().enumerate() {
            let mut r = line().rounded(px(12.)).child(
                name()
                    .text_size(px(13.))
                    .child(symbol(icon, 18.))
                    .child(div().min_w_0().truncate().text_color(rgb(ink)).child(label)),
            );
            for g in [false, true] {
                if !allowed(id, g) {
                    r = r.child(cell().opacity(0.7).child(if g {
                        "仅应用内"
                    } else {
                        "仅全局"
                    }));
                    continue;
                }
                let key = b.value(i, g);
                let active = rec.target == Some((i, g));
                let mut chip = row()
                    .min_w_0()
                    .flex_wrap()
                    .text_color(rgb(ink))
                    .gap(px(4.))
                    .min_h(px(30.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(8.))
                    .bg(rgba(0x9999ac20))
                    .border_1()
                    .border_color(rgba(0))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Bind(Op::Record(i, g)), cx)),
                    );
                if active {
                    win.request_animation_frame();
                    let t = rec.start.unwrap().elapsed().as_secs_f32() / 1.2;
                    let pulse = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
                    chip = chip
                        .border_color(rgb(accent))
                        .text_color(rgb(accent))
                        .bg(rgba(accent << 8 | 36))
                        .shadow(vec![BoxShadow {
                            inset: false,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(3. * pulse),
                            color: rgba(accent << 8 | (56. * pulse) as u32).into(),
                        }])
                        .on_mouse_down_out(cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                            if e.button == MouseButton::Left
                                && p.shell.as_ref().unwrap().recorder.target == Some((i, g))
                            {
                                p.act(Bind(Op::Record(i, g)), cx);
                            }
                        }))
                        .child("请按下组合键或鼠标键…");
                } else {
                    chip = chip.hover(|d| d.border_color(rgba(0x9999ac70)));
                    if key.is_empty() {
                        chip = chip.text_color(rgb(muted)).italic().child("未设置");
                    }
                    for part in key.split_terminator('+') {
                        chip = chip.child(
                            div()
                                .flex_none()
                                .min_w(px(20.))
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(5.))
                                .border_1()
                                .border_b_2()
                                .border_color(rgba(0x9999ac36))
                                .when(cfg!(windows) && !part.starts_with("Mouse"), |d| {
                                    d.font_family("Consolas")
                                })
                                .text_size(px(11.))
                                .line_height(px(18.))
                                .text_center()
                                .bg(rgba(0x9999ac20))
                                .child(keycap(part).to_owned()),
                        );
                    }
                }
                if g && !self.state.shortcuts && !active {
                    chip = chip.opacity(0.55)
                }
                #[cfg(windows)]
                if g && self.state.shortcuts && !active && self.desktop.failed_keys.contains(&id) {
                    chip = chip.border_color(rgb(0xe57373)).child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(0xe57373))
                            .child("注册失败：可能已被其它程序占用"),
                    );
                }
                if rec.probe && i == 0 && !g {
                    chip = chip
                        .relative()
                        .child(
                            canvas(
                                |_, _, _| (),
                                |b: Bounds<Pixels>, _, _, _| {
                                    println!(
                                        "DRAG_READY {} {}",
                                        f32::from(b.origin.x) + 14.,
                                        f32::from(b.origin.y) + 14.
                                    )
                                },
                            )
                            .absolute()
                            .inset_0()
                            .size_full(),
                        )
                        .on_mouse_move(|_, _, _| println!("DRAG_HOVER"));
                }
                r = r.child(
                    cell()
                        .flex_wrap()
                        .child(chip)
                        .when(key.contains("Mouse"), |d| {
                            d.child(div().opacity(0.7).child("仅鼠标"))
                        }),
                );
            }
            table = table.child(ShortcutRow(
                i,
                ink,
                r.child(row().flex_none().w(px(32.)).justify_center().when(
                    b.local.contains_key(id) || b.global.contains_key(id),
                    |d| {
                        d.child(
                            row()
                                .size(px(28.))
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .hover(move |d| d.bg(rgba(ink << 8 | 0x12)).text_color(rgb(ink)))
                                .child(symbol(62, 18.))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, _, _, cx| p.act(Bind(Op::Reset(i)), cx)),
                                ),
                        )
                    },
                )),
            ));
        }
        root = root
            .child(table)
            .when(!rec.note.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(4.))
                        .when_some(rec.error_since, |d, start| {
                            let t = (start.elapsed().as_secs_f32() / 0.15).min(1.);
                            if t < 1. {
                                win.request_animation_frame();
                            }
                            d.text_color(rgb(error)).opacity(t)
                        })
                        .child(rec.note.clone()),
                )
            })
            .child(div().px(px(4.)).child(
                "输入框聚焦时应用内快捷键自动让位；全局快捷键在窗口最小化或位于托盘时同样有效",
            ));
        #[cfg(any(windows, target_os = "linux"))]
        if self.state.shortcuts {
            root = root.child(
                row()
                    .px(px(4.))
                    .child(format!("系统绑定 · {}", self.desktop.label))
                    .child(button(
                        if cfg!(windows) {
                            "重新注册"
                        } else {
                            "请求系统授权"
                        },
                        false,
                        Shortcuts(true),
                        cx,
                    )),
            );
        }
        root
    }
}
