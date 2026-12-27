use super::*;
use appearance::mix;

// Played pair, unplayed pair, secondary line, stroke, shadow.
pub(super) type Palette = [u32; 7];
pub(super) const THEMES: [(&str, Palette); 8] = [
    (
        "极光",
        [
            0xa8f0ff, 0x7c9cff, 0xffffff, 0xe4e9ff, 0xe8ecff, 0x0b1020, 0,
        ],
    ),
    (
        "经典",
        [0x5ad1ff, 0x1e88ff, 0xffffff, 0xffffff, 0xffffff, 0, 0],
    ),
    (
        "樱花",
        [
            0xffd6ea, 0xff7eb6, 0xffffff, 0xffeef6, 0xffe3f0, 0x2a0f1c, 0x1a0610,
        ],
    ),
    (
        "落日",
        [
            0xffe29a, 0xff8a4c, 0xffffff, 0xfff3e4, 0xfff0dc, 0x2a1408, 0x140802,
        ],
    ),
    (
        "薄荷",
        [
            0xd0fff0, 0x2fd6a3, 0xffffff, 0xeafff7, 0xe3fff5, 0x062018, 0x02100b,
        ],
    ),
    (
        "霓虹",
        [
            0xf7a8ff, 0x7c4dff, 0xe3f8ff, 0xb8e6fb, 0xe9ddff, 0x12002b, 0x0a0018,
        ],
    ),
    (
        "单色",
        [0xffffff, 0xffffff, 0xa3a3a3, 0xc2c2c2, 0xd6d6d6, 0, 0],
    ),
    ("主题色", [0; 7]),
];

impl Style {
    pub(super) fn palette(&self, accent: u32) -> Palette {
        if let Some(colors) = self.colors {
            return colors;
        }
        if self.theme == 7 {
            let tint = |t| mix(accent, 0xffffff, t);
            [
                tint(0.55),
                accent,
                0xffffff,
                tint(0.88),
                tint(0.8),
                0x0b1020,
                0,
            ]
        } else {
            THEMES[self.theme % THEMES.len()].1
        }
    }

    pub(super) fn background_alpha(&self, hovered: bool) -> u32 {
        match self.background % 3 {
            2 => 0,
            0 if !hovered => 0,
            _ => self.alpha.clamp(0, 100) as u32 * 255 / 100,
        }
    }

    pub(super) fn preview(&self, accent: u32) -> Div {
        let font = self.font % FONTS.len();
        let d = Display {
            style: self.clone(),
            accent,
            family: self.custom_font.clone().unwrap_or_else(|| {
                if font == APP_FONT {
                    String::new()
                } else {
                    FONTS[font].into()
                }
            }),
            previous: "上一句歌词".into(),
            text: "桌面歌词预览".into(),
            translation: "Desktop lyrics preview".into(),
            roman: "zhuō miàn gē cí yù lǎn".into(),
            next: "下一句歌词".into(),
            following: "后续歌词".into(),
            lit: if self.sweep % 3 == 2 {
                "桌面歌词预览".len()
            } else {
                "桌面歌".len()
            },
            ..Default::default()
        };
        column()
            .flex_none()
            .rounded(px(16.))
            .bg(rgb(mix(0x353548, accent, 0.25)))
            .p_2()
            .child(
                column()
                    .h(px(156.))
                    .rounded(px(12.))
                    .justify_center()
                    .bg(rgba(0x201e2b00 | self.background_alpha(false)))
                    .hover(|v| v.bg(rgba(0x201e2b00 | self.background_alpha(true))))
                    .child(d.stage(148.)),
            )
    }
}

impl Display {
    pub(super) fn stage(&self, height: f32) -> Div {
        let s = &self.style;
        let double = s.layout % 3 == 1;
        let triple = s.layout % 3 == 2;
        let mut before = Vec::new();
        let mut after = Vec::new();
        if double {
            if self.odd {
                before.push(&self.next);
            } else {
                after.push(&self.next);
            }
        } else {
            if triple {
                before.push(&self.previous);
            }
            match s.detail % DETAILS.len() {
                0 => after.extend([&self.translation, &self.roman]),
                1 => after.push(&self.translation),
                2 => after.push(&self.roman),
                3 => after.push(&self.next),
                _ => {}
            }
            if triple {
                after.push(if s.detail == 3 {
                    &self.following
                } else {
                    &self.next
                });
            }
        }
        before.retain(|t| !t.is_empty());
        after.retain(|t| !t.is_empty());
        let scale = if double {
            1.
        } else {
            s.secondary.clamp(40, 100) as f32 / 100.
        };
        let font = (s.size.clamp(16, 96) as f32)
            .min(height.max(24.) / (1.25 * (1. + scale * (before.len() + after.len()) as f32)))
            .max(10.);
        let colors = s.palette(self.accent);
        let secondary = |text: &String| s.line(text, font * scale, None, colors);
        row().w_full().justify_center().child(
            column()
                .w_full()
                .max_w(px(s.width.clamp(360, 4080) as f32))
                .when(!self.family.is_empty(), |v| {
                    v.font_family(self.family.clone())
                })
                .opacity(s.opacity.clamp(30, 100) as f32 / 100.)
                .children(before.into_iter().map(secondary))
                .child(s.line(&self.text, font, Some(self.lit), colors))
                .children(after.into_iter().map(secondary)),
        )
    }
}

impl Style {
    fn line(&self, text: &str, font: f32, lit: Option<usize>, colors: Palette) -> Div {
        let text = SharedString::from(text.to_owned());
        let align = self.align % 3;
        let spacing = self.spacing.clamp(-2., 12.);
        let stroke = if self.has_stroke() {
            self.stroke.clamp(0.5, 4.)
        } else {
            0.
        };
        let shadow = self.has_shadow().then_some(self.shadow.clamp(0, 24) as f32);
        let glow = self.glow > 0 && lit.is_some();
        let weight = if lit.is_some() || self.layout % 3 == 1 {
            self.weight()
        } else {
            600
        };
        div()
            .w_full()
            .h(px(font * 1.25))
            .overflow_hidden()
            .font_weight(FontWeight(weight as f32))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b: Bounds<Pixels>, _, win, _| {
                        let line = win.text_system().shape_line(
                            text.clone(),
                            px(font),
                            &[win.text_style().to_run(text.len())],
                            None,
                        );
                        // Position shaped clusters, not Unicode scalars: combining marks stay
                        // attached and the timed highlight remains a UTF-8 byte index.
                        let mut last = None;
                        let mut extra = 0.;
                        let mut glyphs = Vec::new();
                        for run in &line.runs {
                            for glyph in run.glyphs.iter() {
                                if last.is_some() && last != Some(glyph.index) {
                                    extra += spacing;
                                }
                                last = Some(glyph.index);
                                glyphs.push((
                                    run.font_id,
                                    glyph,
                                    glyph.position + point(px(extra), px(0.)),
                                ));
                            }
                        }
                        let free = (b.size.width - line.width() - px(extra)).max(px(0.));
                        let origin = b.origin
                            + point(
                                free * (align as f32 / 2.),
                                (b.size.height + line.ascent - line.descent) / 2.,
                            );
                        let paint =
                            |win: &mut Window, dx: f32, dy: f32, color: Option<u32>, t: f32| {
                                for &(id, g, pos) in &glyphs {
                                    let p = origin + pos + point(px(dx), px(dy));
                                    if p.x + px(font * 2.) < b.origin.x
                                        || p.x > b.origin.x + b.size.width
                                    {
                                        continue;
                                    }
                                    if g.is_emoji {
                                        if color.is_none() {
                                            let _ = win.paint_emoji(p, id, g.id, px(font));
                                        }
                                        continue;
                                    }
                                    let ink = match color {
                                        Some(c) => rgba(c),
                                        None => rgb(match lit {
                                            None => colors[4],
                                            Some(n) if g.index < n => mix(colors[0], colors[1], t),
                                            _ => mix(colors[2], colors[3], t),
                                        }),
                                    };
                                    let _ = win.paint_glyph(p, id, g.id, px(font), ink.into());
                                }
                            };
                        if shadow == Some(0.) {
                            paint(win, 0., 2., Some(colors[6] << 8 | 0xaa), 0.);
                        }
                        for (r, dy, c, a) in [
                            (shadow.unwrap_or(0.), 2., colors[6], 32u32),
                            (if glow { 8. } else { 0. }, 0., colors[0], 24),
                            (stroke, 0., colors[5], 255),
                        ] {
                            if r <= 0. {
                                continue;
                            }
                            for j in 0..8 {
                                let angle = j as f32 * std::f32::consts::FRAC_PI_4;
                                let radius = if a == 255 {
                                    r
                                } else {
                                    r * (0.25 + 0.25 * (j % 3) as f32)
                                };
                                paint(
                                    win,
                                    radius * angle.cos(),
                                    dy + radius * angle.sin(),
                                    Some(c << 8 | a),
                                    0.,
                                );
                            }
                        }
                        if lit.is_none() {
                            paint(win, 0., 0., None, 0.);
                            return;
                        }
                        // Clip each colour band to the same glyph positions, so both
                        // gradients stay stable as the karaoke boundary advances.
                        let h = b.size.height / 8.;
                        for i in 0..8 {
                            let bounds = Bounds::new(
                                b.origin + point(px(0.), h * i as f32),
                                size(b.size.width, h),
                            );
                            win.with_content_mask(Some(ContentMask { bounds }), |win| {
                                paint(win, 0., 0., None, i as f32 / 7.)
                            });
                        }
                    },
                )
                .size_full(),
            )
    }
}
