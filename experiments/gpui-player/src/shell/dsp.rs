use super::Action::Dsp as Set;
use super::*;
use neri_playback::dsp_settings::output_key;
use neri_playback::dsp_settings::{
    AudioEffectsProfile, AudioEffectsSettings, AudioEffectsSound, AudioEffectsUserPreset,
};
use std::cell::{Cell, RefCell};
mod autoeq;
mod field;
mod graph;
mod listening;
mod presets;
mod transfer;
use presets::{CATEGORIES, PRESETS};
use std::sync::LazyLock;

static TEXT: LazyLock<serde_json::Value> = LazyLock::new(|| {
    let mut dict: serde_json::Value =
        serde_json::from_str(include_str!("../../../../src/i18n/zh-CN.json")).unwrap();
    dict["dsp"].take()
});

fn hint(text: &'static str) -> Div {
    div().text_xs().opacity(0.72).child(preferences::tr(text))
}

const FREQUENCIES: [f32; 10] = [
    31.25, 62.5, 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];

macro_rules! reset_section {
    ($name:ident,$($key:ident),+) => {
        fn $name(sound:&mut AudioEffectsSound){
            let defaults=AudioEffectsSound::default();
            $(sound.$key=defaults.$key;)+
        }
    };
}
reset_section!(
    reset_eq,
    preamp_db,
    equalizer_enabled,
    equalizer_accurate,
    equalizer_bands_db,
    parametric_enabled,
    parametric_bands
);
reset_section!(
    reset_tone,
    tone_enabled,
    bass_db,
    bass_frequency_hz,
    treble_db,
    treble_frequency_hz,
    loudness_compensation,
    virtual_bass,
    virtual_bass_frequency_hz,
    warmth,
    clarity,
    clarity_frequency_hz,
    vocal,
    vocal_removal
);
reset_section!(
    reset_space,
    space_enabled,
    mono,
    swap_channels,
    stereo_width,
    mono_bass_hz,
    crossfeed,
    surround,
    reverb,
    reverb_room,
    reverb_damping,
    reverb_pre_delay_ms
);
reset_section!(
    reset_dynamics,
    dynamics_enabled,
    compressor_enabled,
    limiter_enabled,
    compressor_threshold_db,
    compressor_ratio,
    compressor_attack_ms,
    compressor_release_ms,
    compressor_knee_db,
    compressor_makeup_db,
    output_gain_db,
    limiter_ceiling_db,
    limiter_release_ms
);

#[derive(Default)]
struct Layout {
    category: Cell<usize>,
    advanced: Cell<bool>,
    status: RefCell<String>,
    name: RefCell<String>,
}

#[derive(gpui::IntoElement)]
struct Editor(WeakEntity<Player>);

impl gpui::RenderOnce for Editor {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let layout = win.use_keyed_state("dsp-layout", cx, |_, _| Layout::default());
        self.0
            .update(cx, |player, cx| {
                let Some(shell) = &player.shell else {
                    return div();
                };
                if shell.smoke {
                    layout
                        .read(cx)
                        .advanced
                        .set(std::env::var_os("NERI_DSP_PRO").is_some());
                }
                let stats = player
                    .audio
                    .as_ref()
                    .map(|a| a.engine.audio_effects_stats());
                let runtime = stats.map_or_else(
                    || "暂无运行数据".to_owned(),
                    |s| {
                        let reason = match s.inactive_reason {
                            Some("disabled") => "音效已关闭",
                            Some("neutral") => "音色为原声",
                            Some("unsupported_format") => "格式不支持",
                            Some("native_unavailable") => "处理引擎不可用",
                            _ if s.active => "处理中",
                            _ => "已旁路",
                        };
                        format!(
                            "{reason} · CPU {:.2}% · {} Hz · 压缩衰减 {:.1} dB · 限幅衰减 {:.1} dB",
                            s.cpu_load_percent,
                            s.sample_rate,
                            s.compressor_reduction_db,
                            s.limiter_reduction_db
                        )
                    },
                );
                shell.dsp_editor(layout, runtime, cx)
            })
            .unwrap_or_else(|_| div())
    }
}

const POWER_MODES: [(&str, &str); 3] = [("eco", "节能"), ("balanced", "均衡"), ("high", "高质量")];

#[derive(gpui::IntoElement)]
struct Fold {
    title: &'static str,
    open: bool,
    extra: Option<Div>,
    content: Div,
}

impl gpui::RenderOnce for Fold {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(
            SharedString::from(format!("dsp-fold-{}", self.title)),
            cx,
            move |_, _| {
                (
                    Cell::new(self.open),
                    RefCell::new(chrome::Transition::default()),
                )
            },
        );
        let (expanded, motion) = state.read(cx);
        let open = expanded.get();
        let angle = motion
            .borrow_mut()
            .sample(open, 300., [0.2, 0., 0., 1.], win)
            * std::f32::consts::PI;
        let toggle = move |_: &MouseDownEvent, win: &mut Window, cx: &mut App| {
            state.read(cx).0.set(!open);
            win.refresh();
        };
        let accent = appearance::button_colors(cx).0;
        let arrow = canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, _, win, _| {
                let c = b.center();
                let (sin, cos) = angle.sin_cos();
                let pos = |x: f32, y: f32| {
                    point(c.x + px(x * cos - y * sin), c.y + px(x * sin + y * cos))
                };
                let mut path = PathBuilder::stroke(px(1.6));
                path.move_to(pos(-5., -2.));
                path.line_to(pos(0., 3.));
                path.line_to(pos(5., -2.));
                win.visual_path(&mut path);
                if let Ok(p) = path.build() {
                    win.paint_path(p, rgb(accent));
                }
            },
        )
        .size(px(22.));
        column()
            .flex_none()
            .rounded(px(16.))
            .bg(rgba(0x92929e14))
            .child(
                row()
                    .px(px(18.))
                    .gap_2()
                    .rounded(px(16.))
                    .hover(|r| r.bg(rgba(0x92929e10)))
                    .child(
                        row()
                            .flex_1()
                            .min_h(px(54.))
                            .cursor_pointer()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(preferences::tr(self.title))
                            .on_mouse_down(MouseButton::Left, toggle.clone()),
                    )
                    .children(self.extra)
                    .child(
                        row()
                            .h(px(44.))
                            .cursor_pointer()
                            .child(arrow)
                            .on_mouse_down(MouseButton::Left, toggle),
                    ),
            )
            .when(open, |d| {
                d.child(self.content.px(px(18.)).pt_1().pb(px(18.)))
            })
    }
}

#[derive(gpui::IntoElement)]
struct Slider {
    help: Option<&'static str>,
    name: SharedString,
    value: f32,
    range: [f32; 3],
    unit: &'static str,
    edit: std::rc::Rc<dyn Fn(f32) -> Edit>,
    player: WeakEntity<Player>,
}

fn slider(
    name: impl Into<SharedString>,
    value: f32,
    range: [f32; 3],
    unit: &'static str,
    edit: impl Fn(f32) -> Edit + 'static,
    cx: &Context<Player>,
) -> Slider {
    Slider {
        help: None,
        name: name.into(),
        value,
        range,
        unit,
        edit: std::rc::Rc::new(edit),
        player: cx.weak_entity(),
    }
}

impl Slider {
    fn described(mut self, key: &str, speaker: bool) -> Self {
        let mut camel = String::new();
        for (i, word) in key.split('_').enumerate() {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                camel.push(if i == 0 {
                    first
                } else {
                    first.to_ascii_uppercase()
                });
                camel.push_str(chars.as_str());
            }
        }
        let (labels, help) = if speaker {
            ("speaker_controls", "speaker_help_controls")
        } else {
            ("controls", "help")
        };
        if let Some(name) = TEXT[labels][camel.as_str()].as_str() {
            self.name = name.into();
        }
        self.help = TEXT[help][camel.as_str()].as_str();
        self
    }
}

impl gpui::RenderOnce for Slider {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let [min, max, step] = self.range;
        let value = self.value;
        let fraction = ((value - min) / (max - min)).clamp(0., 1.);
        let origin = if min < 0. && max > 0. {
            -min / (max - min)
        } else {
            0.
        };
        let accent = appearance::button_colors(cx).0;
        let display = match self.unit {
            "听感" if value.abs() < 0.5 => "自然".to_owned(),
            "听感" => format!("{value:+.0}%"),
            "%" => format!("{:.0}%", value * 100.),
            "x" => format!("{value:.2}x"),
            unit if step >= 1. => format!("{value:.0} {unit}"),
            unit => format!("{value:.1} {unit}"),
        };
        let field = field::number(
            self.name.to_string(),
            display,
            self.range,
            self.unit,
            self.edit.clone(),
            self.player.clone(),
        );
        let state = win.use_keyed_state(
            SharedString::from(format!("dsp-slider-{}", self.name)),
            cx,
            |_, _| (Cell::new((0_f32, 1_f32)), Cell::new(false)),
        );
        let record = state.clone();
        let player = self.player.clone();
        let release = move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| {
            if state.read(cx).1.replace(false) {
                let _ = player.update(cx, |p, _| {
                    if let Some(s) = &mut p.shell {
                        s.save()
                    }
                });
            }
        };
        // Preview through the audio engine while dragging; persist once on release.
        let drag = record.clone();
        let change = std::rc::Rc::new(move |x: Pixels, start: bool, cx: &mut App| {
            let (bounds, active) = drag.read(cx);
            if start {
                active.set(true)
            } else if !active.get() {
                return;
            }
            let (left, width) = bounds.get();
            let t = ((f32::from(x) - left) / width).clamp(0., 1.);
            let next = (min + (t * (max - min) / step).round() * step).clamp(min, max);
            if (next - value).abs() > 0.0001 {
                let _ = self
                    .player
                    .update(cx, |p, cx| p.update_dsp((self.edit)(next), false, cx));
            }
        });
        let down = change.clone();
        column()
            .flex_1()
            .flex_basis(px(214.))
            .min_w_0()
            .gap_1()
            .p_3()
            .rounded_xl()
            .bg(rgba(0x92929e12))
            .child(
                row()
                    .text_size(px(13.))
                    .child(div().flex_1().child(preferences::tr(self.name)))
                    .child(field),
            )
            .children(self.help.map(hint))
            .child(
                row()
                    .relative()
                    .mx_1()
                    .h(px(26.))
                    .gap_0()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                        down(e.position.x, true, cx)
                    })
                    .on_mouse_move(move |e, _, cx| {
                        if e.dragging() {
                            change(e.position.x, false, cx)
                        }
                    })
                    .on_mouse_up(MouseButton::Left, release.clone())
                    .on_mouse_up_out(MouseButton::Left, release)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |b: Bounds<Pixels>, _, _, cx| {
                                record
                                    .read(cx)
                                    .0
                                    .set((b.origin.x.into(), f32::from(b.size.width).max(1.)));
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgba(accent << 8 | 0x30))
                            .child(
                                div()
                                    .absolute()
                                    .left(relative(fraction.min(origin)))
                                    .w(relative((fraction - origin).abs()))
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(accent)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(relative(fraction))
                            .ml(px(-3.))
                            .w(px(6.))
                            .h(px(22.))
                            .rounded_full()
                            .bg(rgb(accent)),
                    ),
            )
    }
}
const FILTERS: [(&str, &str); 7] = [
    ("peak", "峰值"),
    ("low_shelf", "低架"),
    ("high_shelf", "高架"),
    ("low_pass", "低通"),
    ("high_pass", "高通"),
    ("notch", "陷波"),
    ("band_pass", "带通"),
];

#[derive(Clone, Copy)]
pub(super) enum Edit {
    PowerMode(&'static str),
    SpeakerSize(&'static str, bool),
    Builtin(usize),
    Listen(usize, f32),
    Speed(f32),
    Speaker(fn(&mut AudioEffectsSettings, f32), f32),
    Change(fn(&mut AudioEffectsSettings, &str)),
    Value(fn(&mut AudioEffectsProfile, usize, f32), usize, f32),
    Load(usize),
    Remove(usize),
}
fn active<'a>(d: &'a AudioEffectsSettings, out: &str) -> &'a AudioEffectsProfile {
    if d.per_output_enabled {
        d.output_profiles
            .get(&output_key(out))
            .or_else(|| d.output_profiles.get("system_default"))
            .unwrap_or(&d.main)
    } else {
        &d.main
    }
}
fn profile<'a>(d: &'a mut AudioEffectsSettings, out: &str) -> &'a mut AudioEffectsProfile {
    if d.per_output_enabled {
        let key = output_key(out);
        if !d.output_profiles.contains_key(&key) {
            let current = active(d, out).clone();
            if d.output_profiles.len() >= 64 {
                d.output_profiles.pop_first();
            }
            d.output_profiles.insert(key.clone(), current);
        }
        d.output_profiles.get_mut(&key).unwrap()
    } else {
        &mut d.main
    }
}
fn tune(d: &mut AudioEffectsSettings, out: &str, i: usize, x: f32) {
    d.auto_headroom = true;
    listening::apply(profile(d, out), i, x);
}

impl Player {
    pub(super) fn verify_effects(&mut self, cx: &mut Context<Self>) {
        // Exercise the same transformations as the editor, without committing to the player.
        let mut d = AudioEffectsSettings::default();
        d.per_output_enabled = true;
        let out = "smoke";
        let p = profile(&mut d, out);
        p.sound.parametric_enabled = true;
        p.sound.parametric_bands.push(Default::default());
        PRESETS.iter().find(|u| u.id == "pop").unwrap().apply(p);
        assert!(p.enabled && p.preset_id == "pop" && p.sound.parametric_enabled);
        assert_eq!(p.sound.parametric_bands.len(), 1);
        assert_eq!(p.sound.equalizer_bands_db[8], 2.5);
        p.enabled = false;
        p.sound.dynamics_enabled = false;
        p.sound.compressor_enabled = true;
        p.sound.limiter_enabled = false;
        p.sound.vocal_removal = 0.9;
        p.sound.mono = true;
        d.auto_headroom = false;
        tune(&mut d, out, 0, 50.);
        let p = active(&d, out);
        assert!(d.auto_headroom && p.enabled && p.preset_id == "custom");
        assert!((p.sound.bass_db - 4.2).abs() < 0.001);
        assert!(p.sound.dynamics_enabled && !p.sound.compressor_enabled && p.sound.limiter_enabled);
        assert!(p.sound.limiter_ceiling_db <= -0.5);
        tune(&mut d, out, 1, 100.);
        tune(&mut d, out, 4, -50.);
        let a = &active(&d, out).sound;
        assert_eq!((a.vocal, a.vocal_removal, a.mono), (1., 0., false));
        assert!((a.stereo_width - 0.65).abs() < 0.001);
        assert_eq!(d.main, AudioEffectsProfile::default());
        transfer::verify_roundtrip(&d, out);
        println!("PASS DSP presets, listening, protection, isolated output and share roundtrip");
        cx.notify();
    }

    pub(super) fn edit_dsp(&mut self, op: Edit, cx: &mut Context<Self>) {
        self.update_dsp(op, true, cx)
    }
    fn update_dsp(&mut self, op: Edit, commit: bool, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let out = s.state.sound.output.as_deref().unwrap_or("");
        let d = &mut s.state.prefs.dsp;
        match op {
            Edit::PowerMode(mode) => d.power_mode = mode.into(),
            Edit::SpeakerSize(size, simple) => {
                d.speaker.size = size.into();
                if simple {
                    d.speaker.protection_hz = 0.;
                }
            }
            Edit::Builtin(i) => PRESETS[i].apply(profile(d, out)),
            Edit::Listen(i, x) => tune(d, out, i, x),
            Edit::Speed(x) => {
                s.state.speed = (x * 100.).round().clamp(50., 200.) as u16;
                if let Some(a) = &mut self.audio {
                    a.engine.set_speed(s.state.speed as f32 / 100.);
                }
                if commit {
                    s.save();
                }
                cx.notify();
                return;
            }
            Edit::Speaker(f, x) => f(d, x),
            Edit::Change(f) => f(d, out),
            Edit::Value(f, i, x) => {
                let p = profile(d, out);
                f(p, i, x);
                p.preset_id = "custom".into();
            }
            Edit::Load(i) => {
                if let Some(v) = d.user_presets.get(i).cloned() {
                    *profile(d, out) = AudioEffectsProfile {
                        enabled: true,
                        preset_id: v.id,
                        sound: v.sound,
                    };
                }
            }
            Edit::Remove(i) => {
                if i < d.user_presets.len() {
                    let id = d.user_presets.remove(i).id;
                    for p in std::iter::once(&mut d.main).chain(d.output_profiles.values_mut()) {
                        if p.preset_id == id {
                            p.preset_id = "custom".into();
                        }
                    }
                }
            }
        }
        self.commit_dsp(commit, cx)
    }
    fn commit_dsp(&mut self, commit: bool, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let d = &mut s.state.prefs.dsp;
        *d = std::mem::take(d).normalized();
        if let Some(a) = &self.audio {
            s.apply_dsp(a)
        }
        if commit {
            s.save();
        }
        cx.notify();
    }
}
impl Shell {
    pub(super) fn apply_dsp(&self, a: &Audio) {
        let out = self.state.sound.output.as_deref().unwrap_or("");
        let d = &self.state.prefs.dsp;
        a.engine.set_audio_effects(d.clone(), out);
        let p = active(d, out);
        if !p.enabled && self.state.bands != [0; 5] {
            a.engine.set_equalizer(true, &self.state.bands)
        }
    }
    pub(super) fn dsp_view(&self, cx: &Context<Player>) -> Div {
        column().flex_none().child(Editor(cx.weak_entity()))
    }
    fn dsp_editor(&self, layout: Entity<Layout>, runtime: String, cx: &Context<Player>) -> Div {
        use Edit::*;
        let d = &self.state.prefs.dsp;
        let out = self.state.sound.output.as_deref().unwrap_or("");
        let p = active(d, out);
        let category = layout.read(cx).category.get();
        let advanced = layout.read(cx).advanced.get();
        let current = d
            .user_presets
            .iter()
            .find(|u| u.id == p.preset_id)
            .map(|u| u.name.as_str())
            .or_else(|| PRESETS.iter().find(|u| u.id == p.preset_id).map(|u| u.name))
            .unwrap_or("手动调节");
        let tabs = |labels: &[&'static str], index: usize, mode: bool| {
            row()
                .flex_wrap()
                .gap_1()
                .children(labels.iter().enumerate().map(|(i, &text)| {
                    let state = layout.clone();
                    div()
                        .rounded_full()
                        .px_3()
                        .py_2()
                        .cursor_pointer()
                        .when(index == i, |d| {
                            d.bg(rgba(appearance::button_colors(cx).0 << 8 | 0x28))
                        })
                        .hover(|d| d.bg(rgba(0x92929e20)))
                        .child(preferences::tr(text))
                        .on_mouse_down(MouseButton::Left, move |_, win, cx| {
                            if mode {
                                state.read(cx).advanced.set(i == 1)
                            } else {
                                state.read(cx).category.set(i)
                            }
                            win.refresh();
                        })
                }))
        };
        let a = &p.sound;
        let accent = appearance::button_colors(cx).0;
        let label = |text: &'static str| {
            div()
                .mt_2()
                .text_sm()
                .text_color(rgb(accent))
                .child(preferences::tr(text))
        };
        let mut page = column()
            .flex_none()
            .gap_3()
            .text_sm()
            .child(
                row()
                    .p_4()
                    .rounded_xl()
                    .bg(rgba(0x92929e14))
                    .child(symbol(39, 22.).text_color(rgb(accent)))
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child("启用音效")
                            .child(div().text_xs().opacity(0.7).child("关闭时保留你的调节")),
                    )
                    .child(settings::toggle(
                        "dsp-master",
                        p.enabled,
                        Set(Change(|d, o| {
                            let p = profile(d, o);
                            p.enabled = !p.enabled;
                        })),
                        cx,
                    )),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(label("音效预设"))
                    .child(format!("当前预设：{current}")),
            )
            .child(tabs(&CATEGORIES, category, false))
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .children(
                        PRESETS
                            .iter()
                            .enumerate()
                            .filter(|(_, u)| u.visible(category))
                            .map(|(i, u)| {
                                let selected = u.id == p.preset_id;
                                column()
                                    .flex_1()
                                    .flex_basis(px(170.))
                                    .min_w(px(145.))
                                    .gap_1()
                                    .p_3()
                                    .rounded_xl()
                                    .cursor_pointer()
                                    .bg(rgba(accent << 8 | if selected { 0x30 } else { 0x0c }))
                                    .hover(move |d| d.bg(rgba(accent << 8 | 0x24)))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .when(selected, |d| d.text_color(rgb(accent)))
                                            .child(preferences::tr(u.name)),
                                    )
                                    .children(TEXT["preset_notes"][u.id].as_str().map(hint))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| p.act(Set(Builtin(i)), cx)),
                                    )
                            }),
                    )
                    .when(category == 6 && d.user_presets.is_empty(), |r| {
                        r.child("还没有保存的预设")
                    })
                    .children(
                        d.user_presets
                            .iter()
                            .enumerate()
                            .filter(|_| matches!(category, 1 | 6))
                            .map(|(i, x)| {
                                row()
                                    .rounded_lg()
                                    .gap_1()
                                    .bg(rgba(0x92929e14))
                                    .child(button(
                                        x.name.clone(),
                                        x.id == p.preset_id,
                                        Set(Load(i)),
                                        cx,
                                    ))
                                    .child(button("删除", false, Set(Remove(i)), cx))
                            }),
                    ),
            )
            .child(label("管理预设"))
            .child(transfer::toolbar(d, layout.clone(), cx))
            .child(
                row()
                    .flex_wrap()
                    .child(div().flex_1().child("调节模式"))
                    .child(tabs(&["简单调节", "专业调节"], advanced as usize, true)),
            );
        let body = || column().gap(px(14.));
        let mut v = body();
        let grid = || row().gap_2().flex_wrap();
        let section = |title, open, content, reset| Fold {
            title,
            open,
            content,
            extra: Some(button("恢复此分区", false, Set(reset), cx).text_color(rgb(accent))),
        };
        macro_rules! values {
            ($($key:ident:$name:literal,$range:expr,$unit:literal);*$(;)?)=>{
                v=v.child(grid()$(.child(slider($name,a.$key,$range,$unit,|x|Value(|p,_,x|p.sound.$key=x,0,x),cx).described(stringify!($key),false)))*);
            }
        }
        macro_rules! finish {
            ($title:literal,$open:expr,$reset:ident) => {{
                let reset = Value(|p, _, _| $reset(&mut p.sound), 0, 0.);
                page = page.child(section($title, $open, v, reset));
                v = body();
            }};
        }
        macro_rules! flag {
            ($key:ident,$name:literal) => {
                v = v.child(
                    row()
                        .child(div().flex_1().child(preferences::tr($name)))
                        .child(settings::toggle(
                            stringify!($key),
                            a.$key,
                            Set(Value(
                                |p, _, _| {
                                    p.sound.$key = !p.sound.$key;
                                    if p.sound.$key {
                                        p.enabled = true;
                                        if stringify!($key) == "parametric_enabled" {
                                            p.sound.equalizer_enabled = true;
                                        }
                                    }
                                },
                                0,
                                0.,
                            )),
                            cx,
                        )),
                )
            };
        }
        if advanced {
            v = v.child(graph::view(a, self.state.volume as f32 / 100., cx));
            values!(preamp_db:"前置增益",[-24.,6.,0.5],"dB");
            flag!(equalizer_enabled, "均衡器分区（10 段 / 前级 / PEQ）");
            flag!(equalizer_accurate, "精确频响补偿");
            let mut bands = grid();
            let changed = a
                .equalizer_bands_db
                .iter()
                .filter(|g| g.abs() >= 0.05)
                .count();
            for (i, (hz, gain)) in FREQUENCIES
                .into_iter()
                .zip(&a.equalizer_bands_db)
                .enumerate()
            {
                bands = bands.child(slider(
                    format!("{hz} Hz"),
                    *gain,
                    [-12., 12., 0.1],
                    "dB",
                    move |x| Value(|p, i, x| p.sound.equalizer_bands_db[i] = x, i, x),
                    cx,
                ));
            }
            v = v.child(Fold {
                title: "10 段均衡",
                open: true,
                content: bands,
                extra: Some(div().text_xs().opacity(0.7).child(if changed == 0 {
                    "各段均为 0 dB".to_string()
                } else {
                    format!("{changed} 段已调整")
                })),
            });
            flag!(parametric_enabled, "参数均衡器");
            v = v.child(div().text_xs().opacity(0.7).child(
                "最多 10 个滤波器，支持 7 种类型。分区关闭时参数仍保存，Q 越大作用范围越窄",
            ));
            for (i, b) in a.parametric_bands.iter().enumerate() {
                let mut r = row()
                    .flex_wrap()
                    .gap_2()
                    .child(format!("#{}", i + 1))
                    .child(select::trigger(
                        FILTERS.iter().map(|f| f.1),
                        FILTERS.iter().position(|f| f.0 == b.r#type).unwrap_or(0),
                        |k| {
                            Set(Value(
                                |p, i, k| {
                                    p.sound.parametric_bands[i].r#type =
                                        FILTERS[k as usize].0.into()
                                },
                                i,
                                k as f32,
                            ))
                        },
                        cx,
                    ));
                macro_rules! band {
                    ($key:ident,$step:expr,$unit:literal) => {{
                        let op =
                            |x| Set(Value(|p, i, x| p.sound.parametric_bands[i].$key += x, i, x));
                        r = r
                            .child(button("−", false, op(-$step), cx))
                            .child(field::number(
                                format!("peq-{i}-{}", $unit),
                                format!(
                                    "{:.*} {}",
                                    if $unit == "Q" {
                                        3
                                    } else if $unit == "Hz" {
                                        0
                                    } else {
                                        1
                                    },
                                    b.$key,
                                    $unit
                                ),
                                match $unit {
                                    "Hz" => [20., 20000., 1.],
                                    "Q" => [0.1, 20., 0.001],
                                    _ => [-30., 24., 0.1],
                                },
                                $unit,
                                std::rc::Rc::new(move |x| {
                                    Value(|p, i, x| p.sound.parametric_bands[i].$key = x, i, x)
                                }),
                                cx.weak_entity(),
                            ))
                            .child(button("+", false, op($step), cx));
                    }};
                }
                band!(frequency_hz, 1., "Hz");
                if matches!(b.r#type.as_str(), "peak" | "low_shelf" | "high_shelf") {
                    band!(gain_db, 0.1, "dB");
                }
                band!(q, 0.001, "Q");
                v = v.child(
                    r.child(settings::toggle(
                        format!("dsp-band-{i}"),
                        b.enabled,
                        Set(Value(
                            |p, i, _| {
                                let b = &mut p.sound.parametric_bands[i];
                                b.enabled = !b.enabled
                            },
                            i,
                            0.,
                        )),
                        cx,
                    ))
                    .child(button(
                        "移除",
                        false,
                        Set(Value(
                            |p, i, _| {
                                p.sound.parametric_bands.remove(i);
                            },
                            i,
                            0.,
                        )),
                        cx,
                    )),
                );
            }
            let count = a.parametric_bands.len();
            let add = format!("添加滤波器 ({count}/10)");
            v = v.child(if count >= 10 {
                div().opacity(0.45).child(add)
            } else {
                button(
                    add,
                    false,
                    Set(Value(
                        |p, _, _| {
                            if p.sound.parametric_bands.len() < 10 {
                                p.enabled = true;
                                p.sound.equalizer_enabled = true;
                                p.sound.parametric_enabled = true;
                                p.sound.parametric_bands.push(Default::default());
                            }
                        },
                        0,
                        0.,
                    )),
                    cx,
                )
            });
            v = v.child(transfer::autoeq(layout.clone(), cx));
            finish!("均衡器与耳机校正", true, reset_eq);
            flag!(tone_enabled, "音色");
            const PERCENT: [f32; 3] = [0., 1., 0.05];
            values!(
                bass_db:"低音",[-12.,12.,0.5],"dB";
                bass_frequency_hz:"低音频率",[40.,250.,5.],"Hz";
                treble_db:"高音",[-12.,12.,0.5],"dB";
                treble_frequency_hz:"高音频率",[2000.,14000.,250.],"Hz";
                loudness_compensation:"等响补偿",PERCENT,"%";
                virtual_bass:"虚拟低音",PERCENT,"%";
                virtual_bass_frequency_hz:"虚拟低音频率",[50.,200.,5.],"Hz";
                warmth:"温暖度",PERCENT,"%";
                clarity:"清晰度",PERCENT,"%";
                clarity_frequency_hz:"清晰度频率",[2000.,10000.,250.],"Hz";
                vocal:"人声增强",PERCENT,"%";
                vocal_removal:"人声消除",PERCENT,"%";
            );
            finish!("音色与人声", false, reset_tone);
            flag!(space_enabled, "空间");
            flag!(mono, "单声道");
            flag!(swap_channels, "左右声道互换");
            values!(
                stereo_width:"立体声宽度",[0.,2.,0.05],"x";
                mono_bass_hz:"低频单声道",[0.,250.,10.],"Hz";
                crossfeed:"交叉馈送",PERCENT,"%";
                surround:"环绕",PERCENT,"%";
                reverb:"混响",PERCENT,"%";
                reverb_room:"房间大小",PERCENT,"%";
                reverb_damping:"阻尼",PERCENT,"%";
                reverb_pre_delay_ms:"预延迟",[0.,100.,1.],"ms";
            );
            finish!("声场与空间", false, reset_space);
            flag!(dynamics_enabled, "动态处理");
            flag!(compressor_enabled, "压缩器");
            flag!(limiter_enabled, "限幅器");
            values!(
                compressor_threshold_db:"阈值",[-50.,0.,0.5],"dB";
                compressor_ratio:"压缩比",[1.,20.,0.1],"x";
                compressor_attack_ms:"启动",[0.5,100.,0.5],"ms";
                compressor_release_ms:"压缩释放",[20.,1000.,10.],"ms";
                compressor_knee_db:"拐点",[0.,18.,0.5],"dB";
                compressor_makeup_db:"增益补偿",[0.,18.,0.5],"dB";
                output_gain_db:"输出增益",[-12.,12.,0.5],"dB";
                limiter_ceiling_db:"上限",[-6.,0.,0.1],"dB";
                limiter_release_ms:"限幅释放",[20.,500.,10.],"ms";
            );
            finish!("动态与保护", false, reset_dynamics);
        } else {
            page = page.child(listening::view(a, cx));
        }
        v = v
            .child(settings::labeled(
                "扬声器优化",
                d.speaker.enabled,
                Set(Change(if advanced {
                    |d, o| {
                        d.speaker.enabled = !d.speaker.enabled;
                        if d.speaker.enabled {
                            profile(d, o).enabled = true;
                        }
                    }
                } else {
                    listening::speaker
                })),
                cx,
            ))
            .child(
                row()
                    .flex_wrap()
                    .child(div().flex_1().child("扬声器尺寸"))
                    .children(
                        [("phone", "小型"), ("tablet", "中型"), ("large", "大型")]
                            .into_iter()
                            .map(|(key, name)| {
                                button(
                                    name,
                                    key == d.speaker.size,
                                    Set(SpeakerSize(key, !advanced)),
                                    cx,
                                )
                            }),
                    ),
            );
        let mut controls = grid();
        macro_rules! speaker {
            ($key:ident,$name:literal,$range:expr,$unit:literal) => {
                controls = controls.child(
                    slider(
                        $name,
                        d.speaker.$key,
                        $range,
                        $unit,
                        |x| Speaker(|d, x| d.speaker.$key = x, x),
                        cx,
                    )
                    .described(stringify!($key), true),
                );
            };
        }
        speaker!(protection_hz, "保护频率", [0., 400., 10.], "Hz");
        speaker!(bass_harmonics, "低音谐波", [0., 1., 0.01], "%");
        speaker!(loudness, "响度", [0., 1., 0.01], "%");
        speaker!(clarity, "扬声器清晰度", [0., 1., 0.01], "%");
        speaker!(stereo_expand, "声场扩展", [0., 1., 0.01], "%");
        page.child(label("输出与播放"))
            .child(section(
                "扬声器优化",
                false,
                v.when(advanced, |v| v.child(controls)),
                Change(|d, _| d.speaker = Default::default()),
            ))
            .child(section(
                "播放速度与音调",
                false,
                body()
                    .child(grid().child(slider(
                        "播放速度",
                        self.state.speed as f32 / 100.,
                        [0.5, 2., 0.05],
                        "x",
                        Speed,
                        cx,
                    )))
                    .child(
                        grid().children([50, 75, 95, 100, 105, 125, 150, 200].into_iter().map(
                            |n| {
                                let x = n as f32 / 100.;
                                button(format!("{x}x"), self.state.speed == n, Set(Speed(x)), cx)
                            },
                        )),
                    )
                    .child(button(
                        "黑胶音效、音调与增益 → 音频输出",
                        false,
                        Action::Preferences(settings::Tab::Audio),
                        cx,
                    )),
                Speed(1.),
            ))
            .child(Fold {
                title: "设备记忆与处理质量",
                open: false,
                extra: None,
                content: body()
                    .child(format!(
                        "当前输出：{}",
                        match out {
                            "" | "system_default" => "系统默认",
                            name => name,
                        }
                    ))
                    .child(settings::labeled(
                        "按输出设备记忆音色",
                        d.per_output_enabled,
                        Set(Change(|d, _| d.per_output_enabled = !d.per_output_enabled)),
                        cx,
                    ))
                    .child(settings::labeled(
                        "自动增益余量",
                        d.auto_headroom,
                        Set(Change(|d, _| d.auto_headroom = !d.auto_headroom)),
                        cx,
                    ))
                    .children(TEXT["auto_headroom_help"].as_str().map(hint))
                    .child(
                        row()
                            .flex_wrap()
                            .child("DSP 处理质量")
                            .child(select::trigger(
                                POWER_MODES.iter().map(|m| m.1),
                                POWER_MODES
                                    .iter()
                                    .position(|m| m.0 == d.power_mode)
                                    .unwrap_or(1),
                                |i| Set(PowerMode(POWER_MODES[i].0)),
                                cx,
                            )),
                    )
                    .children(TEXT["quality_help"].as_str().map(hint))
                    .child(label("运行状态"))
                    .child(div().text_xs().child(runtime))
                    .child(button(
                        "重置当前配置",
                        false,
                        Set(Change(|d, o| *profile(d, o) = Default::default())),
                        cx,
                    )),
            })
    }
}
