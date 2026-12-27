use super::*;
use neri_playback::dsp_settings::{graphic_eq_design_gains, loudness_compensation_db};
use std::f64::consts::TAU;

// 48 kHz reference response, matching DspFrequencyGraph (before dynamics).
struct Biquad([f64; 3], [f64; 3]);
impl Biquad {
    fn new(kind: &str, hz: f32, gain: f32, q: f32) -> Self {
        let (sin, c) = (TAU * f64::from(hz.clamp(5., 21600.)) / 48000.).sin_cos();
        let alpha = sin / (2. * f64::from(q.clamp(0.1, 24.)));
        let a = 10f64.powf(f64::from(gain) / 40.);
        let root = 2. * a.sqrt() * alpha;
        let plus = a + 1.;
        let minus = a - 1.;
        let den = [1. + alpha, -2. * c, 1. - alpha];
        match kind {
            "low_shelf" | "high_shelf" => {
                let sign = if kind == "low_shelf" { 1. } else { -1. };
                let b = plus - sign * minus * c;
                let d = plus + sign * minus * c;
                Self(
                    [
                        a * (b + root),
                        2. * a * (sign * minus - plus * c),
                        a * (b - root),
                    ],
                    [d + root, -2. * (sign * minus + plus * c), d - root],
                )
            }
            "low_pass" => Self([(1. - c) / 2., 1. - c, (1. - c) / 2.], den),
            "high_pass" => Self([(1. + c) / 2., -1. - c, (1. + c) / 2.], den),
            "notch" => Self([1., -2. * c, 1.], den),
            "band_pass" => Self([alpha, 0., -alpha], den),
            _ => Self(
                [1. + alpha * a, -2. * c, 1. - alpha * a],
                [1. + alpha / a, -2. * c, 1. - alpha / a],
            ),
        }
    }
    fn db(&self, sin: f64, cos: f64) -> f64 {
        let power = |[x, y, z]: [f64; 3]| ((x + z) * cos + y).powi(2) + ((x - z) * sin).powi(2);
        10. * (power(self.0) / power(self.1)).max(1e-12).log10()
    }
}
fn response(a: &AudioEffectsSound, volume: f32) -> [f32; 96] {
    let mut filters = Vec::new();
    let mut preamp = 0.;
    if a.equalizer_enabled {
        preamp = f64::from(a.preamp_db);
        let gains = graphic_eq_design_gains(&a.equalizer_bands_db, a.equalizer_accurate);
        for (hz, db) in FREQUENCIES.into_iter().zip(gains) {
            if db != 0. {
                filters.push(Biquad::new("peak", hz, db, 1.41));
            }
        }
        if a.parametric_enabled {
            for b in a.parametric_bands.iter().filter(|b| b.enabled) {
                filters.push(Biquad::new(&b.r#type, b.frequency_hz, b.gain_db, b.q));
            }
        }
    }
    if a.tone_enabled {
        let (low, high) = loudness_compensation_db(a.loudness_compensation, volume);
        for (kind, hz, db) in [
            ("low_shelf", a.bass_frequency_hz, a.bass_db),
            ("high_shelf", a.treble_frequency_hz, a.treble_db),
            ("low_shelf", 120., low),
            ("high_shelf", 10000., high),
        ] {
            if db != 0. {
                filters.push(Biquad::new(kind, hz, db, 0.707));
            }
        }
        if a.bass_db > 0. {
            let target = (a.bass_frequency_hz * 0.25).clamp(16., 30.);
            filters.push(Biquad::new(
                "high_pass",
                5. + (target - 5.) * (a.bass_db / 4.).min(1.),
                0.,
                0.707,
            ));
        }
    }
    std::array::from_fn(|i| {
        let hz = 20. * 1000f64.powf(i as f64 / 95.);
        let (sin, cos) = (TAU * hz / 48000.).sin_cos();
        filters.iter().fold(preamp, |v, f| v + f.db(sin, cos)) as f32
    })
}
pub(super) fn view(a: &AudioEffectsSound, volume: f32, cx: &Context<Player>) -> Div {
    let samples = response(a, volume);
    let peak = samples.iter().fold(0f32, |v, x| v.max(x.abs()));
    let limit = ((peak / 6.).ceil() * 6.).clamp(12., 60.);
    let accent = appearance::button_colors(cx).0;
    let plot = canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, w, _| {
            let at =
                |x: f32, y: f32| point(b.left() + b.size.width * x, b.top() + b.size.height * y);
            let mut grid = PathBuilder::stroke(px(1.));
            for x in [
                0.,
                5f32.log10() / 3.,
                50f32.log10() / 3.,
                500f32.log10() / 3.,
                1.,
            ] {
                grid.move_to(at(x, 0.));
                grid.line_to(at(x, 1.));
            }
            for y in [0., 0.5, 1.] {
                grid.move_to(at(0., y));
                grid.line_to(at(1., y));
            }
            w.visual_path(&mut grid);
            if let Ok(path) = grid.build() {
                w.paint_path(path, rgba(0x92929e55));
            }
            let mut line = PathBuilder::stroke(px(2.));
            for (i, gain) in samples.iter().enumerate() {
                let p = at(
                    i as f32 / 95.,
                    0.5 - gain.clamp(-limit, limit) / (2. * limit),
                );
                if i == 0 {
                    line.move_to(p);
                } else {
                    line.line_to(p);
                }
            }
            w.visual_path(&mut line);
            if let Ok(path) = line.build() {
                w.paint_path(path, rgb(accent));
            }
        },
    )
    .w_full()
    .h(px(105.));
    column()
        .p_3()
        .rounded_xl()
        .gap_2()
        .bg(rgba(0x92929e12))
        .child(format!("理论频率响应 · ±{limit} dB"))
        .child(plot)
        .child(
            div()
                .relative()
                .h(px(18.))
                .text_xs()
                .child(div().absolute().left_0().child("20"))
                .children([(5f32, "100"), (50., "1k"), (500., "10k")].into_iter().map(
                    |(ratio, text)| {
                        div()
                            .absolute()
                            .left(relative(ratio.log10() / 3.))
                            .ml(px(-10.))
                            .child(text)
                    },
                ))
                .child(div().absolute().right_0().child("20k")),
        )
}
