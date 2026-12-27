use super::*;
use std::f32::consts::TAU;

fn number(n: f64) -> String {
    if n.fract() == 0. && n.abs() < 1e9 {
        format!("{n:.0}")
    } else {
        format!("{n:.1}")
    }
}
fn series(b: &Value) -> Vec<f64> {
    b["values"]
        .as_array()
        .into_iter()
        .flatten()
        .take(400)
        .map(|n| n.as_f64().unwrap_or(0.).clamp(-1e30, 1e30))
        .collect()
}
pub(super) fn plot(b: &Value, accent: u32, probe: bool) -> Div {
    let ring = b["kind"] == "donut";
    let area = b["kind"] == "area";
    let h = num(&b["height"], 180., 480.).max(80.);
    let unit: String = text(b, &["unit"]).chars().take(16).collect();
    let mut legend = div()
        .flex()
        .flex_wrap()
        .gap_x(px(16.))
        .gap_y(px(6.))
        .when(ring, |d| d.flex_col());
    let mut count = 0;
    let mut data = vec![];
    for (i, item) in b[if ring { "items" } else { "series" }]
        .as_array()
        .into_iter()
        .flatten()
        .take(if ring { 24 } else { 6 })
        .enumerate()
    {
        let role = ["primary", "tertiary", "secondary", "primary/0.45"][i % 4];
        let mut ink = color(item["color"].as_str().unwrap_or(role), accent);
        if i >= 4 && item["color"].is_null() {
            ink = (ink & !255) | ((ink & 255) * 3 / 5)
        }
        let n = item["value"].as_f64().unwrap_or(0.).clamp(0., 1e30);
        let title = text(item, &["title"]);
        if i < 8 && !title.is_empty() {
            let mut label = row()
                .gap(px(7.))
                .min_w_0()
                .child(div().flex_none().size(px(9.)).rounded_full().bg(rgba(ink)))
                .child(div().min_w_0().when(ring, |d| d.flex_1()).child(title));
            if ring {
                let custom = text(item, &["label"]);
                label = label.child(if custom.is_empty() {
                    format!("{}{unit}", number(n))
                } else {
                    custom
                })
            }
            legend = legend.child(label);
            count += 1;
        }
        data.push((ink, if ring { vec![n] } else { series(item) }));
    }
    let show = b["legend"] != false && count > if ring { 0 } else { 1 };
    let wrap = if ring {
        row().gap_x(px(24.)).gap_y(px(16.)).flex_wrap()
    } else {
        column().gap_2()
    };
    let wrap = wrap.px_4().py(px(14.)).text_size(px(12.)).min_w_0();
    if ring {
        let side = h.min(168.);
        let total = data.iter().map(|(_, v)| v[0]).sum::<f64>();
        let circle = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, win, _| {
                let center = bounds.center();
                let side = f32::from(bounds.size.width.min(bounds.size.height));
                let r = side * 0.43;
                let arc = |from: f32, len: f32, win: &Window| {
                    let mut path = PathBuilder::stroke(px(side * 0.14));
                    let steps = (len * 180.).ceil().max(1.) as usize;
                    for i in 0..=steps {
                        let a = (from + len * i as f32 / steps as f32) * TAU;
                        let p = point(center.x + px(r * a.sin()), center.y - px(r * a.cos()));
                        if i == 0 {
                            path.move_to(p)
                        } else {
                            path.line_to(p)
                        }
                    }
                    win.visual_path(&mut path);
                    path.build()
                };
                if let Ok(p) = arc(0., 1., win) {
                    win.paint_path(p, rgba(0x88888818))
                }
                let mut start = 0.;
                if total > 0. {
                    for (ink, v) in data {
                        let part = (v[0] / total) as f32;
                        let gap = if (0.02..=0.98).contains(&part) {
                            2.5 / 360.
                        } else {
                            0.
                        };
                        if part > gap
                            && let Ok(p) = arc(start + gap / 2., part - gap, win)
                        {
                            win.paint_path(p, rgba(ink))
                        }
                        start += part
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        return wrap
            .child(
                row()
                    .relative()
                    .w(px(side))
                    .max_w_full()
                    .aspect_ratio(1.)
                    .flex_none()
                    .justify_center()
                    .child(circle)
                    .child(
                        div()
                            .max_w(relative(0.48))
                            .text_center()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(text(b, &["center"])),
                    ),
            )
            .when(show, |d| {
                d.child(legend.flex_1().flex_basis(px(140.)).min_w_0())
            });
    }
    let values = data.iter().flat_map(|(_, v)| v.iter().copied());
    let low = b["min"]
        .as_f64()
        .unwrap_or_else(|| values.clone().fold(0., f64::min))
        .clamp(-1e30, 1e30);
    let high = b["max"]
        .as_f64()
        .or_else(|| values.reduce(f64::max))
        .unwrap_or(1.)
        .clamp(-1e30, 1e30);
    let span = if high > low { high - low } else { 1. };
    let mut ticks = column()
        .flex_none()
        .h(px(h + 16.))
        .justify_between()
        .opacity(0.72);
    for i in 0..4 {
        ticks = ticks.child(div().line_height(px(16.)).child(format!(
            "{}{unit}",
            number(low + span * (1. - i as f64 / 3.))
        )))
    }
    let graph = canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, win, _| {
            let w = f32::from(bounds.size.width);
            if w < 1. {
                return;
            }
            let pos = |x, y| point(bounds.origin.x + px(x), bounds.origin.y + px(8. + y));
            for i in 0..4 {
                let y = h * i as f32 / 3.;
                let mut grid = PathBuilder::stroke(px(1.));
                grid.move_to(pos(0., y));
                grid.line_to(pos(w, y));
                win.visual_path(&mut grid);
                if let Ok(p) = grid.build() {
                    win.paint_path(p, rgba(0x90909038))
                }
            }
            for (ink, values) in data {
                let n = values.len();
                if n == 0 {
                    continue;
                }
                let points: Vec<_> = values
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| {
                        pos(
                            if n == 1 {
                                w / 2.
                            } else {
                                w * i as f32 / (n - 1) as f32
                            },
                            h * (1. - ((v - low) / span).clamp(0., 1.) as f32),
                        )
                    })
                    .collect();
                let trace = |mut path: PathBuilder| {
                    path.move_to(points[0]);
                    for pair in points.windows(2) {
                        let (a, b) = (pair[0], pair[1]);
                        let x = (a.x + b.x) / 2.;
                        path.cubic_bezier_to(b, point(x, a.y), point(x, b.y))
                    }
                    path
                };
                if area && n > 1 {
                    let mut fill = trace(PathBuilder::fill());
                    fill.line_to(pos(w, h));
                    fill.line_to(pos(0., h));
                    fill.close();
                    win.visual_path(&mut fill);
                    if let Ok(p) = fill.build() {
                        win.paint_path(
                            p,
                            linear_gradient(
                                180.,
                                linear_color_stop(
                                    rgba((ink & !255) | ((ink & 255) * 36 / 100)),
                                    0.,
                                ),
                                linear_color_stop(rgba(ink & !255), 1.),
                            ),
                        )
                    }
                }
                let mut stroke = trace(PathBuilder::stroke(px(2.5)));
                win.visual_path(&mut stroke);
                if n > 1
                    && let Ok(p) = stroke.build()
                {
                    win.paint_path(p, rgba(ink))
                }
                if n <= 14 {
                    for pt in points {
                        let mut dot = PathBuilder::fill();
                        for i in 0..16 {
                            let a = i as f32 * TAU / 16.;
                            let p = point(pt.x + px(3. * a.cos()), pt.y + px(3. * a.sin()));
                            if i == 0 {
                                dot.move_to(p)
                            } else {
                                dot.line_to(p)
                            }
                        }
                        dot.close();
                        win.visual_path(&mut dot);
                        if let Ok(p) = dot.build() {
                            win.paint_path(p, rgba(ink))
                        }
                    }
                }
            }
        },
    )
    .w_full()
    .h(px(h + 16.));
    let labels: Vec<String> = b["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .take(400)
        .map(|v| {
            v.as_str()
                .unwrap_or("")
                .chars()
                .take(128)
                .collect::<String>()
                .replace(['\n', '\r'], " ")
        })
        .collect();
    let axis = canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, win, cx| {
            let w = f32::from(bounds.size.width);
            let n = labels.len();
            if n == 0 || w < 1. {
                return;
            }
            // BlockChart.vue: stride backwards from the last point, never re-space the data.
            let each = labels
                .iter()
                .map(|s| s.encode_utf16().count())
                .max()
                .unwrap_or(0) as f32
                * 11.
                + 12.;
            let step = (each * (n - 1) as f32 / w).ceil().max(1.) as usize;
            let first = (n - 1) % step;
            if probe {
                println!("FORM_READY axis{n} {w} {step}")
            }
            let style = win.text_style();
            for i in (first..n).step_by(step) {
                let text = &labels[i];
                let line = win.text_system().shape_line(
                    text.clone().into(),
                    px(12.),
                    &[style.to_run(text.len())],
                    None,
                );
                let width = f32::from(line.width());
                let anchor = if n == 1 {
                    w * 0.5
                } else {
                    w * i as f32 / (n - 1) as f32
                };
                let shift = if i == first {
                    0.
                } else if i == n - 1 {
                    width
                } else {
                    width * 0.5
                };
                let origin = bounds.origin
                    + point(px((anchor - shift).clamp(0., (w - width).max(0.))), px(2.));
                let _ = line.paint(origin, px(16.), TextAlign::Left, None, win, cx);
            }
        },
    )
    .w_full()
    .h(px(20.));
    let plot = column()
        .min_w_0()
        .flex_1()
        .child(graph)
        .child(div().opacity(0.75).overflow_hidden().child(axis));
    wrap.child(div().flex().gap(px(10.)).child(plot).child(ticks))
        .when(show, |d| d.child(legend))
}
