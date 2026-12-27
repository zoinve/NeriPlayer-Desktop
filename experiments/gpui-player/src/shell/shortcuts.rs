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
        "增大音量",
        19,
        "Mod+Shift+ArrowUp",
        "Mod+Shift+ArrowUp",
    ),
    (
        "volume_down",
        "减小音量",
        60,
        "Mod+Shift+ArrowDown",
        "Mod+Shift+ArrowDown",
    ),
    ("mute", "静音", 20, "M", ""),
    ("shuffle", "随机播放", 18, "S", ""),
    ("repeat", "循环模式", 16, "R", ""),
    ("like", "喜欢当前歌曲", 7, "L", "Mod+Alt+L"),
    ("desktop_lyrics", "桌面歌词", 61, "D", "Mod+Alt+D"),
    ("now_playing", "正在播放", 31, "Mod+P", ""),
    ("search", "搜索", 27, "Mod+F", ""),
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
            self.recorder.note = "全局键需搭配修饰键，或使用 F1–F24".into();
            return;
        }
        let old = self.state.bindings.assign(i, g, key);
        self.recorder = Default::default();
        if let Some(label) = old {
            self.recorder.note = format!("已从「{label}」转移快捷键")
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
        if (s.menu.is_some() || s.expanded && s.sheet.open) && id != "toggle_play" {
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
        "MouseBack" => "后退侧键",
        "MouseForward" => "前进侧键",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "Delete" => "Del",
        "Backspace" => "⌫",
        _ => key,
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
        let mut root = column().gap(px(10.)).text_size(px(12.));
        #[cfg(any(windows, target_os = "linux"))]
        {
            root = root.child(
                row()
                    .child(format!("系统绑定 · {}", self.desktop.label))
                    .when(self.state.shortcuts, |r| {
                        r.child(button(
                            if cfg!(windows) {
                                "重新注册"
                            } else {
                                "请求系统授权"
                            },
                            false,
                            Shortcuts(true),
                            cx,
                        ))
                    }),
            );
        }
        let note = if rec.note.is_empty() {
            "点击录制键盘、中键或侧键 · Esc 取消 · 删除键清除"
        } else {
            &rec.note
        };
        root = root.child(
            row().child(div().flex_1().child(note.to_owned())).child(
                button("全部重置", false, Bind(Op::All), cx)
                    .when(b.local.is_empty() && b.global.is_empty(), |d| {
                        d.opacity(0.45)
                    }),
            ),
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
                    .opacity(0.7)
                    .text_size(px(11.))
                    .child(name().child("操作"))
                    .child(cell().child("应用内"))
                    .child(cell().child("系统全局"))
                    .child(div().w(px(32.))),
            );
        for (i, &(id, label, icon, _, _)) in KEYS.iter().enumerate() {
            let mut r = line()
                .rounded(px(12.))
                .hover(|d| d.bg(rgba(0x9999aa20)))
                .child(
                    name()
                        .text_size(px(13.))
                        .child(symbol(icon, 18.))
                        .child(div().truncate().child(label)),
                );
            for g in [false, true] {
                if !allowed(id, g) {
                    r = r.child(cell().opacity(0.55).child("—"));
                    continue;
                }
                let key = b.value(i, g);
                let active = rec.target == Some((i, g));
                let mut chip = row()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(4.))
                    .min_h(px(30.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(8.))
                    .bg(rgba(0x9999ac20))
                    .border_1()
                    .border_color(rgba(0))
                    .cursor_pointer()
                    .hover(|d| d.border_color(rgba(0x9999ac70)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Bind(Op::Record(i, g)), cx)),
                    );
                if active {
                    win.request_animation_frame();
                    let t = rec.start.unwrap().elapsed().as_secs_f32() / 1.2;
                    chip = chip
                        .border_color(rgb(0x9977ee))
                        .bg(rgba(0x9977ee33))
                        .opacity(0.83 + 0.17 * (t * std::f32::consts::TAU).cos())
                        .child("请按快捷键…");
                } else if key.is_empty() {
                    chip = chip.opacity(0.6).child("未绑定");
                } else {
                    for part in key.split('+') {
                        chip = chip.child(
                            div()
                                .flex_none()
                                .min_w(px(20.))
                                .px(px(5.))
                                .rounded(px(5.))
                                .border_1()
                                .border_b_2()
                                .border_color(rgba(0x9999ac36))
                                .text_size(px(11.))
                                .line_height(px(18.))
                                .text_center()
                                .bg(rgba(0x9999ac20))
                                .child(keycap(part).to_owned()),
                        );
                    }
                    if g && key.contains("Mouse") {
                        chip = chip.border_color(rgb(0xdc7777))
                    }
                }
                if g && !self.state.shortcuts && !active {
                    chip = chip.opacity(0.55)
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
                r = r.child(cell().child(chip));
            }
            table = table.child(
                r.child(
                    row()
                        .w(px(32.))
                        .justify_center()
                        .when(b.local.contains_key(id) || b.global.contains_key(id), |d| {
                            d.child(icon_button(62, false, Bind(Op::Reset(i)), cx))
                        }),
                ),
            );
        }
        root.child(table).child(
            div()
                .opacity(0.7)
                .child("相同作用域的重复键位会转移给新操作。全局鼠标键仅 Windows 支持。"),
        )
    }
}
