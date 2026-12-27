use super::Action::*;
use super::*;
use std::time::Instant;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    #[default]
    Main,
    Timing,
    Typography,
    Effects,
    Karaoke,
    Detail,
    InfoEdit,
    LyricEdit,
    Quality,
}

#[derive(Default)]
pub(super) struct Sheet {
    pub view: View,
    switched: Option<Instant>,
    pub mini_left: f32,
    image: Option<std::sync::Arc<RenderImage>>,
    landed: Option<Instant>,
    pub open: bool,
    pub copied: bool,
    changed: Option<Instant>,
    slide: chrome::Transition,
    pub progress: f32,
}
impl Sheet {
    pub fn flying(&self) -> bool {
        self.image.is_some() && self.landed.is_none()
    }
    pub fn navigate(&mut self, view: View) {
        self.view = view;
        self.switched = Some(Instant::now());
    }
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.view = View::Main;
            self.switched = None;
        }
        self.copied = false;
        self.changed = Some(Instant::now());
    }
    pub fn settled(&self) -> bool {
        self.changed.is_none_or(|i| i.elapsed().as_millis() >= 380)
            && self.switched.is_none_or(|i| i.elapsed().as_millis() >= 200)
    }
}
impl Shell {
    pub(crate) fn reduced_refresh(&self) -> bool {
        !self.smoke && (self.state.system.economy || self.state.prefs.lightweight)
    }
    pub(crate) fn needs_player_frame(&self, playing: bool) -> bool {
        self.smoke || !self.sheet.settled() || (playing && !self.reduced_refresh())
    }
    pub(crate) fn cover_flying(&self) -> bool {
        self.sheet.flying()
    }
    // The flying image is a snapshot in window coordinates, independent of the page clip.
    pub(crate) fn flight(&mut self, a: Option<&Audio>, win: &mut Window) -> Option<Div> {
        let s = &mut self.sheet;
        let p = s.progress;
        let moving = p > 0. && p < 1.;
        let alpha = if moving {
            s.landed = None;
            if s.image.is_none() {
                s.image = Some(a?.cover.as_ref()?.image.clone());
            }
            1.
        } else {
            s.image.as_ref()?;
            let t = s
                .landed
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f32()
                / 0.2;
            if t >= 1. {
                s.image = None;
                s.landed = None;
                return None;
            }
            win.request_animation_frame();
            1. - chrome::ease(t, [0.42, 0., 0.58, 1.])
        };
        let w = f32::from(win.viewport_size().width);
        let h = f32::from(win.viewport_size().height);
        let (center, base) = crate::controls::geometry(w, h);
        let size = crate::controls::cover_size(w, h);
        let disc = self.state.player_ui.disc;
        let end = if disc { size * 0.7 } else { size };
        let mix = |from: f32, to: f32| from + (to - from) * p;
        let side = mix(50., end);
        let left = mix(s.mini_left, center - end / 2.);
        let top = mix(h - 61.5, base - (size + end) / 2.);
        let radius = side * mix(13. / 50., if disc { 0.5 } else { 24. / end });
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .size(px(side))
                .opacity(alpha)
                .child(img(s.image.clone()?).size_full().rounded(px(radius))),
        )
    }
    pub(crate) fn slide(&mut self, win: &mut Window) -> f32 {
        if !self.expanded {
            self.sheet.open = false;
            self.sheet.changed = None;
        }
        self.sheet.progress =
            self.sheet
                .slide
                .sample(self.expanded, 480., [0.34, 0.06, 0.1, 1.], win);
        self.sheet.progress
    }
    pub(crate) fn more_sheet(
        &self,
        audio: &Audio,
        w: f32,
        h: f32,
        cx: &mut Context<Player>,
    ) -> Option<Div> {
        let sheet = &self.sheet;
        let track = audio.queue.current();
        let ms = sheet.changed?.elapsed().as_secs_f32() * 1000.;
        if !sheet.open && ms >= 130. {
            return None;
        }
        let tween = |duration: f32, curve| chrome::ease((ms / duration).min(1.), curve);
        let (alpha, scale) = if sheet.open {
            (
                tween(140., [0., 0., 0.58, 1.]),
                0.86 + 0.14 * tween(380., [0.43, 1.53, 0.04, 0.96]),
            )
        } else {
            (
                1. - tween(120., [0.42, 0., 1., 1.]),
                1. - 0.05 * tween(130., [0.42, 0., 1., 1.]),
            )
        };
        let click = |action| {
            cx.listener(move |p: &mut Player, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if p.shell.as_ref().unwrap().sheet.open {
                    p.act(action, cx)
                }
            })
        };
        let quick = |icon, name: &'static str, action| {
            column()
                .flex_1()
                .items_center()
                .gap_1()
                .py_2()
                .rounded_xl()
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0xffffff18)))
                .child(symbol(icon, 21.))
                .child(name)
                .on_mouse_down(MouseButton::Left, click(action))
        };
        let entry = |icon, name: &'static str, action| {
            row()
                .flex_none()
                .px_3()
                .h(px(42. * scale))
                .rounded_xl()
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0xffffff18)))
                .child(symbol(icon, 19.))
                .child(div().flex_1().child(name))
                .child(symbol(41, 16.))
                .on_mouse_down(MouseButton::Left, click(action))
        };
        let step = |text: String, action| {
            div()
                .px_2()
                .py_1()
                .rounded_lg()
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0xffffff22)))
                .child(text)
                .on_mouse_down(MouseButton::Left, click(action))
        };
        let adjust = |title: &'static str, value: String, minus, reset, plus| {
            row()
                .gap_1()
                .flex_none()
                .px_3()
                .h(px(44. * scale))
                .child(div().flex_1().child(title))
                .child(step("−".into(), minus))
                .child(step(value, reset))
                .child(step("+".into(), plus))
        };
        let line = || {
            div()
                .flex_none()
                .mx_3()
                .my_1()
                .h(px(1.))
                .bg(rgba(0xffffff19))
        };
        let comments = track.is_some_and(|t| {
            matches!(
                t.source,
                neri_model::TrackSource::Bilibili | neri_model::TrackSource::Netease
            )
        });
        let mut panel = column()
            .id("np-more")
            .absolute()
            .right(px(16.))
            .top(px(50.))
            .w(px((if sheet.view == View::LyricEdit {
                440.
            } else {
                292.
            } * scale)
                .min(w - 30.)))
            .max_h(px(h - 64.))
            .overflow_y_scroll()
            .p(px(6.))
            .rounded(px(20.))
            .shadow_xl()
            .border_1()
            .border_color(rgba(0xffffff18))
            .bg(rgba(0x25232af9))
            .opacity(alpha)
            .text_size(px(14. * scale))
            .font_family("MiSans")
            .text_color(white())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if let Some(start) = sheet.switched {
            let t = (start.elapsed().as_secs_f32() / 0.2).min(1.);
            let f = chrome::ease(t, [0.2, 0., 0., 1.]);
            panel = panel.opacity(alpha * f).right(px(
                16. + (1. - f) * if sheet.view == View::Main { 14. } else { -14. }
            ));
        }
        if sheet.view != View::Main {
            let title = match sheet.view {
                View::Timing => "歌词偏移",
                View::Typography => "歌词排版",
                View::Effects => "播放与音效",
                View::Karaoke => "卡拉 OK",
                View::Detail => "歌曲详情",
                View::InfoEdit => "编辑歌曲信息",
                View::LyricEdit => "歌词编辑器",
                View::Quality => "切换音质",
                View::Main => unreachable!(),
            };
            panel = panel
                .child(
                    row()
                        .px_3()
                        .h(px(42.))
                        .flex_none()
                        .cursor_pointer()
                        .child(symbol(42, 18.))
                        .child(title)
                        .on_mouse_down(MouseButton::Left, click(Subpage(View::Main))),
                )
                .child(line());
        }
        let state = &self.state;
        let panel =
            match sheet.view {
                View::LyricEdit | View::InfoEdit => {
                    panel.child(self.editor.view(self.focus.clone(), h, cx))
                }
                View::Quality => {
                    if let Some(t) = track {
                        for (i, (label, _)) in state.sound.levels(&t.source).iter().enumerate() {
                            let active = state.sound.level(&t.source) == i;
                            panel = panel.child(
                                row()
                                    .flex_none()
                                    .rounded_xl()
                                    .h(px(44.))
                                    .px_3()
                                    .cursor_pointer()
                                    .when(active, |r| r.bg(rgba(0x9977ff40)))
                                    .hover(|r| r.bg(rgba(0xffffff20)))
                                    .child(div().flex_1().child(*label))
                                    .child(if active { "✓" } else { "" })
                                    .on_mouse_down(MouseButton::Left, click(StreamLevel(i))),
                            );
                        }
                    }
                    panel.child(div().p_3().text_size(px(12.)).opacity(0.75).child(
                        if self.resolving {
                            "切换中…".into()
                        } else if self.status.is_empty() {
                            "实际音质取决于音源和账号权限".to_string()
                        } else {
                            self.status.clone()
                        },
                    ))
                }
                View::Detail => {
                    if let Some(t) = track {
                        for (label, value) in [
                            ("歌曲", t.title.clone()),
                            ("歌手", t.artist.clone()),
                            ("专辑", t.album.clone()),
                            ("歌曲情绪", self.insights.label.clone()),
                            (
                                "时长",
                                format!(
                                    "{}:{:02}",
                                    audio.engine.duration_ms / 60000,
                                    audio.engine.duration_ms / 1000 % 60
                                ),
                            ),
                            (
                                "音频",
                                crate::controls::Visibility {
                                    info: [true; 5],
                                    ..Default::default()
                                }
                                .description(audio),
                            ),
                        ] {
                            if !value.is_empty() {
                                panel = panel.child(
                                    column()
                                        .flex_none()
                                        .px_3()
                                        .py_2()
                                        .child(div().opacity(0.65).text_size(px(12.)).child(label))
                                        .child(value),
                                );
                            }
                        }
                    }
                    panel
                }
                View::Timing => panel
                    .child(adjust(
                        "全局",
                        format!("{:+} ms", state.offset),
                        Offset(-100),
                        Offset(0),
                        Offset(100),
                    ))
                    .child(adjust(
                        "平台",
                        format!("{:+} ms", state.timing.base(audio)),
                        Timing(false, -100),
                        Timing(false, 0),
                        Timing(false, 100),
                    ))
                    .child(adjust(
                        "当前歌曲",
                        format!("{:+} ms", state.timing.song(audio)),
                        Timing(true, -100),
                        Timing(true, 0),
                        Timing(true, 100),
                    ))
                    .child(line())
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .child(format!("实际偏移 {:+} ms", state.lyric_offset(audio))),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .opacity(0.7)
                            .text_size(px(12.))
                            .child("点击数值重置。单曲重置后使用平台偏移。"),
                    ),
                View::Typography => {
                    panel = panel
                        .child(adjust(
                            "字号",
                            format!("{} px", state.lyric_size),
                            LyricSize(-2),
                            LyricSize(0),
                            LyricSize(2),
                        ))
                        .child(adjust(
                            "行距",
                            format!("{} px", state.lyric_spacing),
                            LyricSpacing(-5),
                            LyricSpacing(0),
                            LyricSpacing(5),
                        ));
                    for (label, on, action) in [
                        ("逐字高亮", state.words, Words),
                        ("翻译", state.translation, Translation),
                        ("注音", state.roman, Roman),
                        ("居中对齐", state.lyric_center, LyricCenter),
                        ("歌词模糊", state.blur, Blur),
                    ] {
                        panel = panel.child(
                            row()
                                .px_3()
                                .h(px(40.))
                                .flex_none()
                                .cursor_pointer()
                                .child(div().flex_1().child(label))
                                .child(settings::Switch(label.into(), on))
                                .on_mouse_down(MouseButton::Left, click(action)),
                        );
                    }
                    panel.child(entry(
                        11,
                        "全部歌词设置",
                        Preferences(settings::Tab::Lyrics),
                    ))
                }
                View::Effects => {
                    panel = panel
                        .child(adjust(
                            "播放速度",
                            format!("{:.2}×", state.speed as f32 / 100.),
                            Speed(-5),
                            Speed(100 - state.speed as i16),
                            Speed(5),
                        ))
                        .child(line());
                    for (i, hz) in ["60 Hz", "230 Hz", "910 Hz", "3.6 kHz", "14 kHz"]
                        .into_iter()
                        .enumerate()
                    {
                        let gain = state.bands[i];
                        panel = panel.child(adjust(
                            hz,
                            format!("{:+} dB", gain / 100),
                            Band(i, -100),
                            Band(i, -gain),
                            Band(i, 100),
                        ));
                    }
                    panel.child(entry(
                        11,
                        "全部播放设置",
                        Preferences(settings::Tab::Playback),
                    ))
                }
                View::Karaoke => {
                    use karaoke::Op;
                    let k = &state.karaoke;
                    panel
                        .child(
                            row()
                                .px_3()
                                .h(px(40.))
                                .flex_none()
                                .cursor_pointer()
                                .child(div().flex_1().child("卡拉 OK"))
                                .child(settings::Switch("sheet-karaoke".into(), k.enabled))
                                .on_mouse_down(MouseButton::Left, click(Vocal(Op::Toggle))),
                        )
                        .child(state.slider(
                            "人声",
                            appearance::Range::Mixer(true),
                            k.vocals.clamp(0, 150) as u16,
                            0,
                            150,
                            cx,
                        ))
                        .child(state.slider(
                            "伴奏",
                            appearance::Range::Mixer(false),
                            k.backing.clamp(0, 150) as u16,
                            0,
                            150,
                            cx,
                        ))
                        .child(
                            row().justify_center().children(
                                [("原声", 100, 100), ("纯伴奏", 0, 100), ("纯人声", 100, 0)]
                                    .into_iter()
                                    .map(|(label, v, b)| {
                                        button(
                                            label,
                                            (k.vocals, k.backing) == (v, b),
                                            Vocal(Op::Mix(v, b)),
                                            cx,
                                        )
                                    }),
                            ),
                        )
                        .child(entry(
                            11,
                            "模型与性能设置",
                            Preferences(settings::Tab::Vocal),
                        ))
                }
                View::Main => panel
                    .child(
                        row()
                            .flex_none()
                            .text_size(px(12.))
                            .when(comments, |r| r.child(quick(34, "评论", CurrentComments)))
                            .child(quick(
                                30,
                                if sheet.copied { "已复制" } else { "分享" },
                                ShareCurrent,
                            ))
                            .child(quick(36, "一起听", Go(Page::Together))),
                    )
                    .child(line())
                    .child(entry(1, "歌曲详情", Subpage(View::Detail)))
                    .child(entry(39, "编辑歌曲信息", Editor(editor::Op::Open(false))))
                    .when(
                        !state.prefs.hide_quality
                            && track.is_some_and(|t| !state.sound.levels(&t.source).is_empty()),
                        |p| p.child(entry(9, "切换音质", Subpage(View::Quality))),
                    )
                    .child(entry(9, "播放统计", Go(Page::Stats)))
                    .child(entry(
                        20,
                        if track.and_then(|t| self.state.heart_id(&t.url)).is_some() {
                            "收藏到网易云歌单"
                        } else {
                            "添加到歌单"
                        },
                        Add(None),
                    ))
                    .child(line())
                    .child(adjust(
                        "歌词偏移",
                        format!("{:+} ms", self.state.offset),
                        Offset(-100),
                        Offset(0),
                        Offset(100),
                    ))
                    .child(adjust(
                        "歌词字号",
                        format!("{} px", self.state.lyric_size),
                        LyricSize(-2),
                        LyricSize(0),
                        LyricSize(2),
                    ))
                    .child(entry(32, "校准歌词偏移", Subpage(View::Timing)))
                    .child(entry(32, "歌词设置", Subpage(View::Typography)))
                    .child(entry(32, "歌词编辑器", Editor(editor::Op::Open(true))))
                    .child(line())
                    .child(entry(39, "播放与音效", Subpage(View::Effects)))
                    .child(entry(1, "卡拉 OK", Subpage(View::Karaoke)))
                    .child(entry(11, "播放页设置", Preferences(settings::Tab::Player))),
            };
        Some(
            div()
                .absolute()
                .inset_0()
                .on_mouse_down(MouseButton::Left, click(More))
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(panel),
        )
    }
}
