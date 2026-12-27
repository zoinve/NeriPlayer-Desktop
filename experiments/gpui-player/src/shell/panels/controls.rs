use super::super::Action::DesktopStyle as Set;
use super::*;
use std::{cell::Cell, rc::Rc};

pub(super) fn card(label: &'static str, control: Div) -> Div {
    row()
        .flex_none()
        .min_h(px(72.))
        .gap_3()
        .px_4()
        .rounded(px(16.))
        .bg(rgba(0x88889914))
        .child(div().flex_1().child(preferences::tr(label)))
        .child(control)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Slider {
    Size,
    Width,
    Spacing,
    Secondary,
    Stroke,
    Shadow,
    Opacity,
    Alpha,
    Channel(usize, u32),
}

impl Slider {
    // Slider coordinates are integral ticks, including half-pixel values.
    fn spec(self, s: &Style, accent: u32) -> (&'static str, f32, f32, f32, f32, &'static str) {
        match self {
            Self::Size => ("字号", s.size as f32, 16., 96., 2., "px"),
            Self::Width => ("最大宽度", s.width as f32, 360., 4080., 20., "px"),
            Self::Spacing => ("字距", s.spacing, -2., 12., 0.5, "px"),
            Self::Secondary => ("副行字号", s.secondary as f32, 40., 100., 5., "%"),
            Self::Stroke => ("描边宽度", s.stroke, 0.5, 4., 0.5, "px"),
            Self::Shadow => ("阴影模糊", s.shadow as f32, 0., 24., 1., "px"),
            Self::Opacity => ("歌词不透明度", s.opacity as f32, 30., 100., 5., "%"),
            Self::Alpha => ("背景不透明度", s.alpha as f32, 0., 100., 5., "%"),
            Self::Channel(i, shift) => (
                match shift {
                    16 => "红",
                    8 => "绿",
                    _ => "蓝",
                },
                ((s.palette(accent)[i] >> shift) & 255) as f32,
                0.,
                255.,
                1.,
                "",
            ),
        }
    }

    fn set(self, s: &mut Style, value: f32, accent: u32) {
        match self {
            Self::Size => s.size = value as i16,
            Self::Width => s.width = value as i16,
            Self::Spacing => s.spacing = value,
            Self::Secondary => s.secondary = value as i16,
            Self::Stroke => s.stroke = value,
            Self::Shadow => {
                s.shadow_enabled = Some(true);
                s.shadow = value as i16;
            }
            Self::Opacity => s.opacity = value as i16,
            Self::Alpha => s.alpha = value as i16,
            Self::Channel(i, shift) => {
                let mut colors = s.palette(accent);
                colors[i] = (colors[i] & !(255 << shift)) | ((value as u32) << shift);
                s.colors = Some(colors);
            }
        }
    }

    fn view(self, s: &Style, cx: &Context<Player>) -> Div {
        let accent = appearance::button_colors(cx).0;
        let (name, raw, min, max, step, unit) = self.spec(s, accent);
        let ticks = (max - min) / step;
        let tick = ((raw.clamp(min, max) - min) / step).round();
        let fraction = tick / ticks;
        let value = min + tick * step;
        let bounds = Rc::new(Cell::new((0f32, 1f32)));
        let probe = bounds.clone();
        let adjust = move |p: &mut Player, x: Pixels, cx: &mut Context<Player>| {
            let shell = p.shell.as_mut().unwrap();
            if shell.panels.dragging != Some(self) {
                return;
            }
            let (left, width) = bounds.get();
            let v = min + (((f32::from(x) - left) / width).clamp(0., 1.) * ticks).round() * step;
            if self.spec(&shell.state.desktop, accent).1 != v {
                self.set(&mut shell.state.desktop, v, accent);
                cx.notify();
            }
        };
        let click = adjust.clone();
        let release =
            move |p: &mut Player, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Player>| {
                let shell = p.shell.as_mut().unwrap();
                if shell.panels.dragging == Some(self) {
                    shell.panels.dragging = None;
                    shell.save();
                }
            };
        card(
            name,
            row()
                .w(relative(0.58))
                .gap_3()
                .child(
                    row()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(32.))
                        .gap_0()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                                p.shell.as_mut().unwrap().panels.dragging = Some(self);
                                click(p, e.position.x, cx);
                            }),
                        )
                        .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
                            if e.dragging() {
                                adjust(p, e.position.x, cx);
                            }
                        }))
                        .on_mouse_up(MouseButton::Left, cx.listener(release))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(release))
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |b: Bounds<Pixels>, _, _, _| {
                                    probe.set((b.origin.x.into(), f32::from(b.size.width).max(1.)));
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
                                        .h_full()
                                        .w(relative(fraction))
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
                .child(
                    div()
                        .w(px(60.))
                        .text_right()
                        .text_sm()
                        .child(format!("{value}{unit}")),
                ),
        )
    }
}

impl Style {
    pub(in crate::shell) fn view(&self, cx: &mut Context<Player>) -> Div {
        let accent = appearance::button_colors(cx).0;
        let colors = self.palette(accent);
        let chips = |name, labels: [&'static str; 3], current: usize, op: fn(usize) -> Edit| {
            card(
                name,
                row().flex_wrap().children(
                    labels
                        .into_iter()
                        .enumerate()
                        .map(|(i, text)| button(text, current % 3 == i, Set(op(i)), cx)),
                ),
            )
        };
        let switch =
            |name: &'static str, on, op| card(name, settings::toggle(name, on, Set(op), cx));
        let dot = |color| {
            div()
                .size(px(16.))
                .rounded_full()
                .bg(rgb(color))
                .border_1()
                .border_color(rgba(0x88888899))
        };
        let mut out = column()
            .gap_1()
            .child(self.preview(accent))
            .child(card(
                "主题",
                row()
                    .w(relative(0.8))
                    .flex_wrap()
                    .children(THEMES.iter().enumerate().map(|(i, (label, palette))| {
                        row()
                            .gap_1()
                            .child(dot(if i == 7 { accent } else { palette[1] }))
                            .child(button(
                                *label,
                                self.colors.is_none() && self.theme == i,
                                Set(Edit::Theme(i)),
                                cx,
                            ))
                    }))
                    .when(self.colors.is_some(), |d| d.child("自定义")),
            ))
            .child(chips(
                "布局",
                ["单句", "双句交替", "前后句"],
                self.layout,
                Edit::Layout,
            ))
            .when(self.layout % 3 == 1, |d| {
                d.child(
                    div()
                        .px_4()
                        .text_sm()
                        .opacity(0.7)
                        .child("双句交替时，两行均显示原文，第二行设置暂不生效。"),
                )
            })
            .child(chips(
                "对齐",
                ["左对齐", "居中", "右对齐"],
                self.align,
                Edit::Align,
            ))
            .child(chips(
                "卡拉 OK",
                ["逐字", "整行扫过", "整句高亮"],
                self.sweep,
                Edit::Sweep,
            ))
            .child(self.font_controls(cx));
        for slider in [
            Slider::Size,
            Slider::Width,
            Slider::Spacing,
            Slider::Secondary,
        ] {
            out = out.child(slider.view(self, cx));
        }
        let visible = |i| match i {
            5 => self.has_stroke(),
            6 => self.has_shadow(),
            _ => true,
        };
        out = out.child(
            column()
                .p_4()
                .gap_2()
                .rounded(px(16.))
                .bg(rgba(0x88889914))
                .child(
                    row().flex_wrap().children(
                        [
                            "已唱·起点",
                            "已唱·终点",
                            "未唱·起点",
                            "未唱·终点",
                            "副行",
                            "描边",
                            "阴影",
                        ]
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| visible(*i))
                        .map(|(i, label)| {
                            row().gap_1().child(dot(colors[i])).child(button(
                                label,
                                self.editing_color == Some(i),
                                Set(Edit::PickColor(i)),
                                cx,
                            ))
                        }),
                    ),
                )
                .when_some(self.editing_color.filter(|&i| visible(i)), |d, i| {
                    d.child(format!("#{:06X}", colors[i]))
                        .children([16, 8, 0].map(|shift| Slider::Channel(i, shift).view(self, cx)))
                }),
        );
        out.child(switch("描边", self.has_stroke(), Edit::Stroke))
            .child(settings::Reveal(
                "desktop-stroke",
                self.has_stroke(),
                vec![Slider::Stroke.view(self, cx)],
            ))
            .child(switch("阴影", self.has_shadow(), Edit::Shadow))
            .child(settings::Reveal(
                "desktop-shadow",
                self.has_shadow(),
                vec![Slider::Shadow.view(self, cx)],
            ))
            .child(switch("发光", self.glow > 0, Edit::Glow))
            .child(Slider::Opacity.view(self, cx))
            .child(chips(
                "背景",
                ["悬停显示", "始终显示", "从不显示"],
                self.background,
                Edit::Background,
            ))
            .child(settings::Reveal(
                "desktop-alpha",
                self.background % 3 != 2,
                vec![Slider::Alpha.view(self, cx)],
            ))
            .child(switch("曲目信息", self.track, Edit::Track))
            .child(
                row()
                    .justify_end()
                    .child(button("重置样式", false, Set(Edit::Reset), cx)),
            )
    }
}
