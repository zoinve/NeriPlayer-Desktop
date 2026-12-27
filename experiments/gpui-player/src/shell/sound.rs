use super::*;
use neri_playback::player::{AudioOutputDevice, active_output_format, list_audio_output_devices};

#[derive(Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Preferences {
    pitch: i32,
    balance: i32,
    gain: i32,
    normalize: bool,
    vinyl: bool,
    quality: usize,
    bili_level: usize,
    yt_level: usize,
    pub(super) output: Option<String>,
}
const LEVELS: [(&str, &str); 8] = [
    ("标准", "standard"),
    ("较高", "higher"),
    ("极高", "exhigh"),
    ("无损", "lossless"),
    ("Hi-Res", "hires"),
    ("高清环绕声", "jyeffect"),
    ("沉浸环绕声", "sky"),
    ("超清母带", "jymaster"),
];
impl Preferences {
    pub(super) fn levels(
        &self,
        source: &neri_model::TrackSource,
    ) -> &'static [(&'static str, &'static str)] {
        use neri_model::TrackSource::*;
        match source {
            Netease => &LEVELS,
            Bilibili | Youtube => &[
                ("最高可用", "best"),
                ("标准 · 约 128 kbps", "128"),
                ("节省流量", "low"),
            ],
            _ => &[],
        }
    }
    pub(super) fn level(&self, source: &neri_model::TrackSource) -> usize {
        use neri_model::TrackSource::*;
        match source {
            Bilibili => self.bili_level % 3,
            Youtube => self.yt_level % 3,
            _ => self.quality % LEVELS.len(),
        }
    }
    pub(super) fn commit_level(&mut self, source: &neri_model::TrackSource, i: usize) {
        use neri_model::TrackSource::*;
        match source {
            Bilibili => self.bili_level = i,
            Youtube => self.yt_level = i,
            Netease => self.quality = i,
            _ => {}
        }
    }
    pub(super) fn quality(&self) -> &'static str {
        LEVELS[self.quality % LEVELS.len()].1
    }
    pub(super) fn apply(&self, a: &Audio) {
        a.engine
            .set_pitch(2f32.powf(self.pitch.clamp(-12, 12) as f32 / 12.));
        a.engine.set_balance(self.balance.clamp(-100, 100));
        a.engine.set_loudness_gain(self.gain.clamp(0, 15) * 100);
        a.engine.set_normalize_volume(self.normalize);
        a.engine.set_vinyl_effect(self.vinyl);
    }
}
#[derive(Default)]
pub(super) struct Devices {
    rows: Vec<AudioOutputDevice>,
    busy: bool,
    switching: bool,
    dragging_balance: bool,
    balance_edit: Option<(FocusHandle, String)>,
}
impl Devices {
    pub(super) fn refresh(&mut self, cx: &mut Context<Player>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let rows = cx
                .background_executor()
                .spawn(async { list_audio_output_devices() })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                s.devices.busy = false;
                match rows {
                    Ok(rows) => {
                        if s.smoke {
                            println!(
                                "PASS output enumeration {} devices, format={:?}",
                                rows.len(),
                                active_output_format().map(|f| (
                                    f.sample_rate_hz,
                                    f.channels,
                                    f.bit_depth
                                ))
                            );
                        }
                        s.devices.rows = rows
                    }
                    Err(_) => s.status = "无法枚举音频设备".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
#[derive(Clone, Copy)]
pub(super) enum Change {
    Pitch(i32),
    Balance(i32),
    Gain(i32),
    Normalize,
    Vinyl,
    Reset,
    Quality(usize),
    RefreshDevices,
    Output(Option<usize>),
}
use super::Action::Sound;
use Change::*;
pub(super) fn sources() -> [neri_model::TrackSource; 3] {
    use neri_model::TrackSource::*;
    [Netease, Youtube, Bilibili]
}
impl Shell {
    fn balance_control(&self, cx: &Context<Player>) -> Div {
        let value = self.state.sound.balance.clamp(-100, 100);
        let accent = self.state.accent();
        let fraction = (value + 100) as f32 / 200.;
        let mut number = row()
            .w(px(88.))
            .h(px(30.))
            .justify_center()
            .text_size(px(13.))
            .rounded_lg()
            .text_color(rgb(accent))
            .cursor_text()
            .hover(move |d| d.bg(rgba(accent << 8 | 0x18)));
        if let Some((focus, draft)) = &self.devices.balance_edit {
            number = number
                .track_focus(focus)
                .border_1()
                .border_color(rgb(accent))
                .child(if draft.is_empty() {
                    format!("{value}%")
                } else {
                    format!("{draft}│%")
                })
                .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                    cx.stop_propagation();
                    let s = p.shell.as_mut().unwrap();
                    let Some((_, text)) = &mut s.devices.balance_edit else {
                        return;
                    };
                    match e.keystroke.key.as_str() {
                        "enter" | "tab" => p.finish_balance(true, w, cx),
                        "escape" => p.finish_balance(false, w, cx),
                        "backspace" => {
                            text.pop();
                        }
                        "-" if text.is_empty() => text.push('-'),
                        k if k.len() == 1
                            && k.as_bytes()[0].is_ascii_digit()
                            && text.trim_start_matches('-').len() < 3 =>
                        {
                            text.push_str(k)
                        }
                        _ => return,
                    }
                    cx.notify();
                }))
                .on_mouse_down_out(cx.listener(|p, _, w, cx| p.finish_balance(true, w, cx)));
        } else {
            number = number
                .child(match value {
                    0 => "居中".to_owned(),
                    v if v < 0 => format!("偏左 {}%", -v),
                    v => format!("偏右 {v}%"),
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, w, cx| {
                        let focus = cx.focus_handle();
                        w.focus(&focus, cx);
                        p.shell.as_mut().unwrap().devices.balance_edit =
                            Some((focus, String::new()));
                        cx.notify();
                    }),
                );
        }

        let bounds = std::rc::Rc::new(std::cell::Cell::new((0_f32, 1_f32)));
        let measure = bounds.clone();
        let change = move |p: &mut Player, x: Pixels, cx: &mut Context<Player>| {
            let (left, width) = bounds.get();
            let t = ((f32::from(x) - left) / width).clamp(0., 1.);
            let next = (t * 40.).round() as i32 * 5 - 100;
            let s = p.shell.as_mut().unwrap();
            if s.devices.dragging_balance && s.state.sound.balance != next {
                s.state.sound.balance = next;
                if let Some(audio) = &p.audio {
                    audio.engine.set_balance(next);
                }
                cx.notify();
            }
        };
        let down = change.clone();
        // Preview through the engine during drag; avoid writing settings on every move.
        let release =
            |p: &mut Player, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Player>| {
                let s = p.shell.as_mut().unwrap();
                if std::mem::take(&mut s.devices.dragging_balance) {
                    s.save();
                }
            };
        let slider = row()
            .relative()
            .w(px(160.))
            .h(px(30.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                    p.shell.as_mut().unwrap().devices.dragging_balance = true;
                    down(p, e.position.x, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
                if e.dragging() {
                    change(p, e.position.x, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b: Bounds<Pixels>, _, _, _| {
                        measure.set((b.origin.x.into(), f32::from(b.size.width).max(1.)));
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.))
                    .rounded_full()
                    .bg(rgba(accent << 8 | 0x30))
                    .child(
                        div()
                            .w(relative(fraction))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(accent)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .w(px(1.))
                    .h(px(12.))
                    .bg(rgb(accent)),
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
            );
        row().child(number).child(slider)
    }
    pub(super) fn quality_view(&self, cx: &mut Context<Player>) -> Div {
        let p = &self.state.sound;
        let mut view = column().gap_1();
        for (n, source) in sources().iter().enumerate() {
            view = view.child(self.system_card(
                [28, 14, 2][n],
                ["网易云音乐", "YouTube Music", "哔哩哔哩"][n],
                "播放音质".into(),
                if self.resolving {
                    div()
                        .text_sm()
                        .opacity(0.5)
                        .child(p.levels(source)[p.level(source)].0)
                } else {
                    select::trigger(
                        p.levels(source).iter().map(|v| v.0),
                        p.level(source),
                        |i| super::Action::DefaultLevel(n, i),
                        cx,
                    )
                },
            ));
        }
        view.child(div().text_sm().opacity(0.7).child(if self.resolving {
            "正在解析音源…"
        } else {
            "切换当前平台音质时保留播放进度，其他平台在下次播放时生效。"
        }))
    }
    pub(super) fn sound_view(&self, cx: &mut Context<Player>) -> Div {
        let p = &self.state.sound;
        let mut view = column()
            .gap_1()
            .child(self.output_card(cx))
            .child(self.system_card(
                19,
                "音量均衡",
                "自动调整不同曲目音量".into(),
                settings::toggle("音量均衡", p.normalize, Sound(Normalize), cx),
            ))
            .child(self.system_card(
                19,
                "声道平衡",
                "点击数值输入百分比，负值偏左，正值偏右".into(),
                self.balance_control(cx),
            ))
            .child(self.system_card(
                19,
                "黑胶音效",
                "模拟黑胶唱片的播放效果".into(),
                settings::toggle("黑胶音效", p.vinyl, Sound(Vinyl), cx),
            ));
        for (label, text, down, up) in [
            ("音调", format!("{:+} 半音", p.pitch), Pitch(-1), Pitch(1)),
            ("增益", format!("{:+} dB", p.gain), Gain(-1), Gain(1)),
        ] {
            view = view.child(
                self.system_card(
                    19,
                    label,
                    text,
                    row()
                        .child(button("−", false, Sound(down), cx))
                        .child(button("+", false, Sound(up), cx)),
                ),
            );
        }
        view.child(
            row()
                .justify_end()
                .child(button("重置音效", false, Sound(Reset), cx)),
        )
    }
    fn output_card(&self, cx: &Context<Player>) -> Div {
        let p = &self.state.sound;
        let rows = &self.devices.rows;
        let mut labels = vec!["跟随系统默认设备".to_owned()];
        let mut counts = std::collections::HashMap::new();
        for d in rows {
            let label = if d.label.is_empty() {
                &d.name
            } else {
                &d.label
            };
            let hint = if d.kind == "sink" {
                "设为系统默认 · "
            } else {
                ""
            };
            let suffix = if d.kind == "sink" && d.is_default {
                "（系统默认）"
            } else {
                ""
            };
            let text = format!("{hint}{label}{suffix}");
            *counts.entry(text.clone()).or_insert(0) += 1;
            labels.push(text);
        }
        for (label, d) in labels[1..].iter_mut().zip(rows) {
            if counts[&*label] > 1 {
                label.push_str(&format!(" ({})", d.name));
            }
        }
        let selected = match &p.output {
            None => 0,
            Some(name) => match rows.iter().position(|d| &d.name == name) {
                Some(i) => i + 1,
                None => {
                    labels.push(format!("{name}（不可用）"));
                    labels.len() - 1
                }
            },
        };
        let controls = if self.devices.busy {
            column()
                .max_w(px(260.))
                .text_sm()
                .opacity(0.65)
                .child(div().truncate().child(labels[selected].clone()))
                .child(if self.devices.switching {
                    "正在切换设备…"
                } else {
                    "正在刷新设备…"
                })
        } else {
            row()
                .gap_1()
                .child(
                    select::trigger(labels, selected, |i| Sound(Output(i.checked_sub(1))), cx)
                        .max_w(px(240.))
                        .overflow_hidden(),
                )
                .child(button("刷新", false, Sound(RefreshDevices), cx))
        };
        let mut card = self.system_card(
            19,
            "音频输出设备",
            "切换设备时保留播放位置；默认选项自动跟随系统变化".into(),
            controls,
        );
        if let Some(v) = active_output_format() {
            let fallback = v.exclusive_requested && !v.exclusive;
            let mode = if v.exclusive {
                "独占输出"
            } else if fallback {
                "独占未生效，当前以共享模式输出"
            } else {
                "当前输出"
            };
            let kind = if v.float { " 浮点" } else { "" };
            let text = format!(
                "{mode}：{} kHz · {} bit{kind} · {} 声道",
                v.sample_rate_hz as f64 / 1000.,
                v.bit_depth,
                v.channels
            );
            let id = SharedString::from(format!("output-format-{text}"));
            card = card.flex_wrap().child(
                div()
                    .w_full()
                    .pl(px(34.))
                    .text_size(px(13.))
                    .text_color(rgb(if fallback {
                        0xd97706
                    } else {
                        self.state.accent()
                    }))
                    .child(text)
                    .with_animation(id, Animation::new(Duration::from_millis(180)), |d, t| {
                        d.opacity(t)
                    }),
            );
        }
        card
    }
}
impl Player {
    fn finish_balance(&mut self, commit: bool, w: &mut Window, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let Some((focus, text)) = s.devices.balance_edit.take() else {
            return;
        };
        if focus.is_focused(w) {
            w.focus(&s.focus, cx);
        }
        if commit && let Ok(next) = text.parse::<i32>() {
            let delta = next.clamp(-100, 100).saturating_sub(s.state.sound.balance);
            self.change_sound(Balance(delta), cx);
        }
        cx.notify();
    }
    pub(super) fn change_sound(&mut self, change: Change, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let p = &mut s.state.sound;
        match change {
            Pitch(d) => p.pitch = (p.pitch.saturating_add(d)).clamp(-12, 12),
            Gain(d) => p.gain = (p.gain.saturating_add(d)).clamp(0, 15),
            Balance(d) => p.balance = (p.balance.saturating_add(d)).clamp(-100, 100),
            Normalize => p.normalize = !p.normalize,
            Vinyl => p.vinyl = !p.vinyl,
            Quality(i) => p.quality = i % LEVELS.len(),
            Reset => {
                *p = Preferences {
                    quality: p.quality,
                    bili_level: p.bili_level,
                    yt_level: p.yt_level,
                    output: p.output.take(),
                    ..Default::default()
                };
                s.state.bands = [0; 5];
                s.state.speed = 100;
            }
            RefreshDevices => {
                s.devices.refresh(cx);
                return;
            }
            Output(index) => {
                if s.devices.busy {
                    return;
                }
                let (name, sink) = match index {
                    None => (None, false),
                    Some(i) => {
                        let Some(d) = s.devices.rows.get(i) else {
                            return;
                        };
                        (Some(d.name.clone()), d.kind == "sink")
                    }
                };
                s.devices.busy = true;
                s.devices.switching = true;
                cx.spawn(async move |this, cx| {
                    let selected = if sink { None } else { name.clone() };
                    #[cfg(target_os = "linux")]
                    let ok = if sink {
                        let target = name.clone().unwrap();
                        cx.background_executor()
                            .spawn(async move {
                                neri_playback::system_sinks::set_default(&target).is_ok()
                            })
                            .await
                    } else {
                        true
                    };
                    #[cfg(not(target_os = "linux"))]
                    let ok = true;
                    let Ok((generation, request)) = this.update(cx, |p, _| {
                        (
                            p.shell.as_ref().unwrap().generation,
                            p.audio.as_ref().filter(|_| ok).map(|a| {
                                a.engine.request_output_device_force(selected.clone(), name)
                            }),
                        )
                    }) else {
                        return;
                    };
                    let switched = ok
                        && match request {
                            None => true,
                            Some(Err(_)) => false,
                            Some(Ok(r)) => {
                                cx.background_executor()
                                    .spawn(async move { r.wait().is_ok() })
                                    .await
                            }
                        };
                    let _ = this.update(cx, |p, cx| {
                        let s = p.shell.as_mut().unwrap();
                        s.devices.busy = false;
                        s.devices.switching = false;
                        if switched && generation == s.generation {
                            s.state.sound.output = selected;
                            if let Some(a) = &mut p.audio {
                                s.apply(a);
                            }
                            s.save();
                            s.devices.refresh(cx);
                            s.status = "音频输出已更新".into();
                        } else {
                            s.status = "输出切换未完成，请重新选择".into()
                        }
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
        }
        if let Some(a) = &mut self.audio {
            s.apply(a)
        }
        s.save();
    }
    pub(super) fn verify_sound(&mut self, cx: &mut Context<Self>) {
        for c in [Pitch(1), Balance(-5), Gain(1), Normalize, Vinyl, Quality(3)] {
            self.act(Sound(c), cx)
        }
        let p = &self.shell.as_ref().unwrap().state.sound;
        assert!(
            p.pitch == 1 && p.balance == -5 && p.normalize && p.vinyl && p.quality() == "lossless"
        );
        for (i, level) in [(5, "jyeffect"), (6, "sky"), (7, "jymaster")] {
            self.act(Sound(Quality(i)), cx);
            let p = &self.shell.as_ref().unwrap().state.sound;
            let saved: Preferences =
                serde_json::from_value(serde_json::to_value(p).unwrap()).unwrap();
            assert_eq!(saved.quality(), level);
            assert_eq!(saved.level(&neri_model::TrackSource::Netease), i);
        }
        println!("PASS NetEase surround, immersive and master quality selection roundtrip");
        self.act(Sound(Reset), cx);
        self.act(Sound(Quality(0)), cx);
        assert!(self.shell.as_ref().unwrap().state.sound == Preferences::default());
        self.act(Action::Go(Page::Settings), cx);
        println!("PASS audio preferences and reset, quality master -> standard");
    }
}
