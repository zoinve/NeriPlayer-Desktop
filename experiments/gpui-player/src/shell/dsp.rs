use super::Action::Dsp as Set;
use super::*;
use neri_playback::dsp_settings::{
    AudioEffectsProfile, AudioEffectsSettings, AudioEffectsUserPreset,
};

#[derive(Clone, Copy)]
pub(super) enum Edit {
    Change(fn(&mut AudioEffectsSettings, &str)),
    Value(fn(&mut AudioEffectsProfile, usize, f32), usize, f32),
    Load(usize),
    Remove(usize),
    Save,
}
fn profile<'a>(d: &'a mut AudioEffectsSettings, out: &str) -> &'a mut AudioEffectsProfile {
    if d.per_output_enabled && !out.is_empty() {
        d.output_profiles
            .entry(out.to_owned())
            .or_insert_with(|| d.main.clone())
    } else {
        &mut d.main
    }
}
fn cycle(value: &mut String, list: &[&str]) {
    *value = list[(list.iter().position(|s| *s == value).unwrap_or(0) + 1) % list.len()].into()
}
impl Player {
    pub(super) fn edit_dsp(&mut self, op: Edit, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let out = s.state.sound.output.as_deref().unwrap_or("");
        let d = &mut s.state.prefs.dsp;
        match op {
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
                    d.user_presets.remove(i);
                }
            }
            Edit::Save => {
                let sound = profile(d, out).sound.clone();
                let n = (1..)
                    .find(|n| !d.user_presets.iter().any(|p| p.id == format!("native-{n}")))
                    .unwrap();
                d.user_presets.push(AudioEffectsUserPreset {
                    id: format!("native-{n}"),
                    name: format!("自定义 {n}"),
                    sound,
                });
            }
        }
        *d = std::mem::take(d).normalized();
        if let Some(a) = &self.audio {
            s.apply_dsp(a)
        }
        s.save();
        cx.notify();
    }
}
impl Shell {
    pub(super) fn apply_dsp(&self, a: &Audio) {
        let out = self.state.sound.output.as_deref().unwrap_or("");
        let d = &self.state.prefs.dsp;
        a.engine.set_audio_effects(d.clone(), out);
        let p = d
            .output_profiles
            .get(out)
            .filter(|_| d.per_output_enabled)
            .unwrap_or(&d.main);
        if !p.enabled && self.state.bands != [0; 5] {
            a.engine.set_equalizer(true, &self.state.bands)
        }
    }
    pub(super) fn dsp_view(&self, cx: &Context<Player>) -> Div {
        use Edit::*;
        let d = &self.state.prefs.dsp;
        let out = self.state.sound.output.as_deref().unwrap_or("");
        let p = d
            .output_profiles
            .get(out)
            .filter(|_| d.per_output_enabled)
            .unwrap_or(&d.main);
        let a = &p.sound;
        let mut v = column()
            .gap_2()
            .child(
                row()
                    .flex_wrap()
                    .child(settings::labeled(
                        "启用音效",
                        p.enabled,
                        Set(Change(|d, o| {
                            let p = profile(d, o);
                            p.enabled = !p.enabled
                        })),
                        cx,
                    ))
                    .child(settings::labeled(
                        "自动预留余量",
                        d.auto_headroom,
                        Set(Change(|d, _| d.auto_headroom = !d.auto_headroom)),
                        cx,
                    ))
                    .child(button(
                        format!("功耗 · {}", d.power_mode),
                        false,
                        Set(Change(|d, _| {
                            cycle(&mut d.power_mode, &["eco", "balanced", "high"])
                        })),
                        cx,
                    ))
                    .child(settings::labeled(
                        "按输出设备保存",
                        d.per_output_enabled,
                        Set(Change(|d, _| d.per_output_enabled = !d.per_output_enabled)),
                        cx,
                    ))
                    .child(button("保存预设", false, Set(Save), cx))
                    .child(button(
                        "重置当前配置",
                        false,
                        Set(Change(|d, o| *profile(d, o) = Default::default())),
                        cx,
                    )),
            )
            .children(d.user_presets.iter().enumerate().map(|(i, x)| {
                row()
                    .child(button(
                        x.name.clone(),
                        x.id == p.preset_id,
                        Set(Load(i)),
                        cx,
                    ))
                    .child(button("删除", false, Set(Remove(i)), cx))
            }));
        let control = |name: String, x: f32, op: fn(f32) -> Edit, step: f32| {
            row()
                .child(div().flex_1().child(name))
                .child(button("−", false, Set(op(-step)), cx))
                .child(format!("{x:.2}"))
                .child(button("+", false, Set(op(step)), cx))
        };
        macro_rules! values{($($key:ident:$name:literal,$step:expr);*$(;)?)=>{$(
            v=v.child(control($name.into(),a.$key,|x|Value(|p,_,x|p.sound.$key+=x,0,x),$step));
        )*}}
        macro_rules! flag {
            ($key:ident,$name:literal) => {
                v = v.child(settings::labeled(
                    $name,
                    a.$key,
                    Set(Value(|p, _, _| p.sound.$key = !p.sound.$key, 0, 0.)),
                    cx,
                ))
            };
        }
        values!(preamp_db:"前置增益 · dB",0.5);
        flag!(equalizer_enabled, "图形均衡器");
        if a.equalizer_enabled {
            flag!(equalizer_accurate, "精确频响补偿");
            for (i, (hz, gain)) in [
                31.25, 62.5, 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
            ]
            .into_iter()
            .zip(&a.equalizer_bands_db)
            .enumerate()
            {
                let adjust = |x| Set(Value(|p, i, x| p.sound.equalizer_bands_db[i] += x, i, x));
                v = v.child(
                    row()
                        .child(div().flex_1().child(format!("{hz} Hz")))
                        .child(button("−", false, adjust(-0.5), cx))
                        .child(format!("{gain:+.1} dB"))
                        .child(button("+", false, adjust(0.5), cx)),
                );
            }
        }
        flag!(parametric_enabled, "参数均衡器");
        if a.parametric_enabled {
            for (i, b) in a.parametric_bands.iter().enumerate() {
                let mut r = row().flex_wrap().child(button(
                    b.r#type.clone(),
                    b.enabled,
                    Set(Value(
                        |p, i, _| {
                            cycle(
                                &mut p.sound.parametric_bands[i].r#type,
                                &[
                                    "peak",
                                    "low_shelf",
                                    "high_shelf",
                                    "low_pass",
                                    "high_pass",
                                    "notch",
                                    "band_pass",
                                ],
                            )
                        },
                        i,
                        0.,
                    )),
                    cx,
                ));
                macro_rules! band {
                    ($key:ident,$step:expr,$unit:literal) => {{
                        let op =
                            |x| Set(Value(|p, i, x| p.sound.parametric_bands[i].$key += x, i, x));
                        r = r
                            .child(button("−", false, op(-$step), cx))
                            .child(format!("{:.2} {}", b.$key, $unit))
                            .child(button("+", false, op($step), cx));
                    }};
                }
                band!(frequency_hz, 10., "Hz");
                band!(gain_db, 0.5, "dB");
                band!(q, 0.1, "Q");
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
            v = v.child(button(
                "添加频段",
                false,
                Set(Value(
                    |p, _, _| p.sound.parametric_bands.push(Default::default()),
                    0,
                    0.,
                )),
                cx,
            ));
        }
        flag!(tone_enabled, "音色");
        values!(bass_db:"低音 · dB",0.5;bass_frequency_hz:"低音频率 · Hz",10.;treble_db:"高音 · dB",0.5;treble_frequency_hz:"高音频率 · Hz",500.;loudness_compensation:"等响补偿",0.05;virtual_bass:"虚拟低音",0.05;virtual_bass_frequency_hz:"虚拟低音频率 · Hz",10.;warmth:"温暖度",0.05;clarity:"清晰度",0.05;clarity_frequency_hz:"清晰度频率 · Hz",250.;vocal:"人声增强",0.05;vocal_removal:"人声消除",0.05);
        flag!(space_enabled, "空间");
        flag!(mono, "单声道");
        flag!(swap_channels, "左右声道互换");
        values!(stereo_width:"立体声宽度",0.05;mono_bass_hz:"低频单声道 · Hz",10.;crossfeed:"交叉馈送",0.05;surround:"环绕",0.05;reverb:"混响",0.05;reverb_room:"房间大小",0.05;reverb_damping:"阻尼",0.05;reverb_pre_delay_ms:"预延迟 · ms",1.);
        flag!(dynamics_enabled, "动态处理");
        flag!(compressor_enabled, "压缩器");
        values!(compressor_threshold_db:"阈值 · dB",1.;compressor_ratio:"压缩比",0.5;compressor_attack_ms:"启动 · ms",1.;compressor_release_ms:"释放 · ms",10.;compressor_knee_db:"拐点 · dB",0.5;compressor_makeup_db:"增益补偿 · dB",0.5;output_gain_db:"输出增益 · dB",0.5);
        flag!(limiter_enabled, "限幅器");
        values!(limiter_ceiling_db:"上限 · dB",0.1;limiter_release_ms:"释放 · ms",5.);
        v = v.child(
            row()
                .child(settings::labeled(
                    "扬声器优化",
                    d.speaker.enabled,
                    Set(Change(|d, _| d.speaker.enabled = !d.speaker.enabled)),
                    cx,
                ))
                .child(button(
                    d.speaker.size.clone(),
                    false,
                    Set(Change(|d, _| {
                        cycle(&mut d.speaker.size, &["phone", "tablet", "large"])
                    })),
                    cx,
                )),
        );
        macro_rules! speaker {
            ($key:ident,$name:literal,$step:expr) => {{
                let op = |x| Set(Change(x));
                v = v.child(
                    row()
                        .child(div().flex_1().child($name))
                        .child(button("−", false, op(|d, _| d.speaker.$key -= $step), cx))
                        .child(format!("{:.2}", d.speaker.$key))
                        .child(button("+", false, op(|d, _| d.speaker.$key += $step), cx)),
                );
            }};
        }
        speaker!(protection_hz, "保护频率 · Hz", 10.);
        speaker!(bass_harmonics, "低音谐波", 0.05);
        speaker!(loudness, "响度", 0.05);
        speaker!(clarity, "清晰度", 0.05);
        speaker!(stereo_expand, "声场扩展", 0.05);
        v
    }
}
