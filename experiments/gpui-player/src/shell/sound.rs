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
const LEVELS: [(&str, &str); 5] = [
    ("标准", "standard"),
    ("较高", "higher"),
    ("极高", "exhigh"),
    ("无损", "lossless"),
    ("Hi-Res", "hires"),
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
    open: bool,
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
    DevicesList,
    Output(Option<usize>),
}
use super::Action::Sound;
use Change::*;
pub(super) fn sources() -> [neri_model::TrackSource; 3] {
    use neri_model::TrackSource::*;
    [Netease, Youtube, Bilibili]
}
impl Shell {
    pub(super) fn quality_view(&self, cx: &mut Context<Player>) -> Div {
        let p = &self.state.sound;
        let mut view = column().gap_3();
        for (n, source) in sources().iter().enumerate() {
            view = view.child(
                row()
                    .items_start()
                    .rounded_xl()
                    .bg(rgba(0x9999ac14))
                    .p_4()
                    .child(symbol([28, 14, 2][n], 22.))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .child(["网易云音乐", "YouTube Music", "哔哩哔哩"][n])
                            .child(
                                row()
                                    .flex_wrap()
                                    .gap_2()
                                    .when(self.resolving, |r| r.opacity(0.5))
                                    .children(p.levels(source).iter().enumerate().map(
                                        |(i, (name, _))| {
                                            button(
                                                *name,
                                                i == p.level(source),
                                                super::Action::DefaultLevel(n, i),
                                                cx,
                                            )
                                        },
                                    )),
                            ),
                    ),
            );
        }
        view.child(div().text_sm().opacity(0.7).child(if self.resolving {
            "正在解析音源…"
        } else {
            "切换当前平台音质时保留播放进度，其他平台在下次播放时生效。"
        }))
    }
    pub(super) fn sound_view(&self, cx: &mut Context<Player>) -> Div {
        let p = &self.state.sound;
        let mut view = column().gap_3().child(
            row()
                .flex_wrap()
                .child(settings::labeled(
                    "音量均衡",
                    p.normalize,
                    Sound(Normalize),
                    cx,
                ))
                .child(settings::labeled("黑胶音效", p.vinyl, Sound(Vinyl), cx))
                .child(button("重置音效", false, Sound(Reset), cx)),
        );
        for (text, down, up) in [
            (format!("音调 {:+} 半音", p.pitch), Pitch(-1), Pitch(1)),
            (format!("声道平衡 {:+}", p.balance), Balance(-5), Balance(5)),
            (format!("增益 {:+} dB", p.gain), Gain(-1), Gain(1)),
        ] {
            view = view.child(
                row()
                    .child(div().w(px(150.)).child(text))
                    .child(button("−", false, Sound(down), cx))
                    .child(button("+", false, Sound(up), cx)),
            );
        }
        let format = active_output_format()
            .map(|v| {
                format!(
                    "{} Hz · {} bit · {} 声道",
                    v.sample_rate_hz, v.bit_depth, v.channels
                )
            })
            .unwrap_or_default();
        view = view.child(
            row()
                .child(button(
                    if self.devices.busy {
                        "正在读取设备…"
                    } else {
                        "选择输出设备"
                    },
                    self.devices.open,
                    Sound(DevicesList),
                    cx,
                ))
                .child(format),
        );
        if self.devices.open {
            view = view.child(button(
                "跟随系统默认",
                p.output.is_none(),
                Sound(Output(None)),
                cx,
            ));
            for (i, d) in self.devices.rows.iter().enumerate() {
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
                view = view.child(button(
                    format!("{hint}{label}"),
                    p.output.as_ref() == Some(&d.name) || (d.is_default && p.output.is_none()),
                    Sound(Output(Some(i))),
                    cx,
                ));
            }
        }
        view
    }
}
impl Player {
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
                    output: p.output.take(),
                    ..Default::default()
                };
                s.state.bands = [0; 5];
                s.state.speed = 100;
            }
            DevicesList => {
                s.devices.open = !s.devices.open;
                if s.devices.open {
                    s.devices.refresh(cx)
                }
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
        self.act(Sound(Reset), cx);
        self.act(Sound(Quality(0)), cx);
        assert!(self.shell.as_ref().unwrap().state.sound == Preferences::default());
        self.act(Action::Go(Page::Settings), cx);
        println!("PASS audio preferences and reset, quality lossless -> standard");
    }
}
