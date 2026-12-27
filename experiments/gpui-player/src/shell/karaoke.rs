use super::Action::Vocal;
use super::*;
use neri_neural::{
    assets::{self, VOCAL_MODELS, VocalTier, vocal_model},
    karaoke::{Blocked, KaraokePhase, PerformanceMode},
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Options {
    pub(super) enabled: bool,
    tier: VocalTier,
    mode: PerformanceMode,
    pub(super) vocals: i16,
    pub(super) backing: i16,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: false,
            tier: VocalTier::default(),
            mode: PerformanceMode::Auto,
            vocals: 100,
            backing: 100,
        }
    }
}

#[derive(Default)]
pub(super) struct Models {
    installed: Vec<(VocalTier, PathBuf)>,
    importing: bool,
}

impl Models {
    fn directory() -> Option<PathBuf> {
        Some(dirs::data_dir()?.join("NeriPlayer-native").join("models"))
    }
    pub(super) fn load(smoke: bool) -> Self {
        if smoke {
            return Self::default();
        }
        let Some(root) = dirs::data_dir() else {
            return Self::default();
        };
        let dirs = [
            root.join("NeriPlayer-native").join("models"),
            root.join("moe.ouom.neriplayer.desktop").join("models"),
        ];
        let installed = VOCAL_MODELS
            .iter()
            .filter_map(|m| {
                let dir = dirs.iter().find(|p| m.file.is_installed(p))?;
                Some((m.tier, m.file.path_in(dir)))
            })
            .collect();
        Self {
            installed,
            importing: false,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Toggle,
    Tier(VocalTier),
    Mode(PerformanceMode),
    Gain(bool, i16),
    Level(bool, i16),
    Mix(i16, i16),
    Import,
}

impl Shell {
    pub(super) fn apply_karaoke(&self, audio: &Audio) {
        let cfg = &self.state.karaoke;
        let mixer = audio.engine.karaoke();
        mixer.configure(|setup| {
            setup.enabled = cfg.enabled;
            setup.tier = cfg.tier;
            setup.mode = cfg.mode;
            setup.installed.clone_from(&self.models.installed);
        });
        mixer.set_gains(
            cfg.vocals.clamp(0, 150) as f32 / 100.,
            cfg.backing.clamp(0, 150) as f32 / 100.,
        );
    }
    pub(super) fn vocal_view(&self, audio: Option<&Audio>, cx: &mut Context<Player>) -> Div {
        let cfg = &self.state.karaoke;
        let mut hint = if !cfg.enabled {
            ""
        } else if self.models.installed.is_empty() {
            "需导入模型"
        } else {
            "等待播放"
        }
        .to_string();
        if let Some(a) = audio.filter(|_| cfg.enabled) {
            let status = a.engine.karaoke().status();
            hint = match status.phase {
                KaraokePhase::Off => "已关闭",
                KaraokePhase::Idle => "等待播放",
                KaraokePhase::Preparing => "正在分离 · 暂放原声",
                KaraokePhase::Active => "正在混音",
                KaraokePhase::CatchingUp => "正在追赶 · 暂放原声",
                KaraokePhase::Blocked => match status.blocked {
                    Some(Blocked::Format) => "不支持该采样率或声道数",
                    Some(Blocked::LoadFailed) => "模型加载失败",
                    _ => "需导入模型",
                },
            }
            .into();
            if let Some(tier) = status.tier {
                hint.push_str(if tier == VocalTier::Standard {
                    " · 标准"
                } else {
                    " · 高精度"
                });
            }
            if let Some(speed) = status.speed {
                hint.push_str(&format!(
                    " · {:.1}× 实时 · 缓冲 {:.1}s",
                    speed, status.buffered_seconds
                ));
            }
        }
        let selected = VOCAL_MODELS
            .iter()
            .position(|m| m.tier == cfg.tier)
            .unwrap_or(0);
        let installed = self
            .models
            .installed
            .iter()
            .any(|(tier, _)| *tier == cfg.tier);
        let modes = [
            PerformanceMode::Auto,
            PerformanceMode::Efficient,
            PerformanceMode::Balanced,
            PerformanceMode::Quality,
        ];
        column()
            .gap_2()
            .child(self.system_card(
                39,
                "卡拉 OK",
                if hint.is_empty() {
                    "播放时分离人声与伴奏".into()
                } else {
                    hint
                },
                settings::toggle("karaoke", cfg.enabled, Vocal(Op::Toggle), cx),
            ))
            .child(self.system_card(
                39,
                "人声分离模型",
                format!("预计占用 {} MB 内存", VOCAL_MODELS[selected].memory_mb),
                select::trigger(
                    VOCAL_MODELS.iter().map(|m| {
                        if m.tier == VocalTier::Ultra {
                            "高精度"
                        } else {
                            "标准"
                        }
                    }),
                    selected,
                    |i| Vocal(Op::Tier(VOCAL_MODELS[i].tier)),
                    cx,
                ),
            ))
            .child(self.system_card(
                11,
                "模型文件",
                if installed { "已安装" } else { "未安装" }.into(),
                button(
                    if self.models.importing {
                        "校验中…"
                    } else {
                        "导入所选模型"
                    },
                    false,
                    Vocal(Op::Import),
                    cx,
                ),
            ))
            .child(self.system_card(
                11,
                "性能模式",
                "调节实时分离的音质和资源占用".into(),
                select::trigger(
                    ["自动", "节能", "平衡", "音质"],
                    modes.iter().position(|mode| *mode == cfg.mode).unwrap_or(0),
                    |i| Vocal(Op::Mode(modes[i])),
                    cx,
                ),
            ))
    }
}

impl Player {
    pub(super) fn verify_vocal(&mut self, cx: &mut Context<Self>) {
        for op in [
            Op::Toggle,
            Op::Mix(0, 100),
            Op::Gain(true, -5),
            Op::Gain(false, 100),
        ] {
            self.act(Vocal(op), cx);
        }
        let cfg = &self.shell.as_ref().unwrap().state.karaoke;
        assert!(cfg.enabled);
        assert_eq!((cfg.vocals, cfg.backing), (0, 150));
        assert!(self.shell.as_ref().unwrap().models.installed.is_empty());
        self.act(Vocal(Op::Mix(100, 100)), cx);
        self.act(Vocal(Op::Toggle), cx);
        println!("PASS vocal mixer controls: no model, gain limits and restore");
    }
    pub(super) fn vocal_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let cfg = &mut s.state.karaoke;
        match op {
            Op::Toggle => cfg.enabled = !cfg.enabled,
            Op::Tier(tier) => cfg.tier = tier,
            Op::Mode(mode) => cfg.mode = mode,
            Op::Mix(v, b) => (cfg.vocals, cfg.backing) = (v, b),
            Op::Gain(vocal, delta) | Op::Level(vocal, delta) => {
                let gain = if vocal {
                    &mut cfg.vocals
                } else {
                    &mut cfg.backing
                };
                *gain = if matches!(op, Op::Level(..)) {
                    delta
                } else {
                    gain.saturating_add(delta)
                }
                .clamp(0, 150);
            }
            Op::Import => {
                if s.models.importing || s.smoke {
                    return;
                }
                let Some(dir) = Models::directory() else {
                    s.status = "无法确定模型目录".into();
                    return;
                };
                let tier = cfg.tier;
                s.models.importing = true;
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("选择人声分离模型".into()),
                });
                cx.spawn(async move |this, cx| {
                    let result = match dialog.await {
                        Ok(Ok(Some(paths))) => Some(
                            cx.background_executor()
                                .spawn(async move {
                                    let files = std::slice::from_ref(&vocal_model(tier).file);
                                    assets::import(&paths, files, &dir)
                                        .ok()
                                        .map(|_| Models::load(false))
                                })
                                .await,
                        ),
                        Ok(Ok(None)) => None,
                        _ => Some(None),
                    };
                    let _ = this.update(cx, |p, cx| {
                        let s = p.shell.as_mut().unwrap();
                        s.models.importing = false;
                        match result {
                            Some(Some(models)) => {
                                s.models = models;
                                if let Some(audio) = &p.audio {
                                    s.apply_karaoke(audio)
                                }
                                s.status = "模型已校验并导入".into();
                            }
                            Some(None) => {
                                s.status = "导入失败，请检查文件与所选模型是否匹配".into()
                            }
                            None => {}
                        }
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
        }
        if let Some(a) = &self.audio {
            s.apply_karaoke(a)
        }
        s.save();
    }
}
