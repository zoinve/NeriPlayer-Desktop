//! Single-line CJK subset of vendor/applemusic-like-lyrics/packages/core/src.
use super::LINES;
use image::{GrayImage, Rgba, RgbaImage};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
};

pub fn atlas() -> Vec<u8> {
    let font =
        FontRef::from_index(include_bytes!(concat!(env!("NERI_ASSETS"), "/Bold.ttf")), 0).unwrap();
    let mut ctx = ScaleContext::new();
    let mut scaler = ctx.builder(font).size(80.).build();
    LINES
        .iter()
        .flat_map(|line| {
            let mut mask = GrayImage::new(896, 160);
            for (i, ch) in line.chars().enumerate() {
                let glyph = Render::new(&[Source::Outline])
                    .render(&mut scaler, font.charmap().map(ch))
                    .unwrap();
                let p = glyph.placement;
                for y in 0..p.height {
                    for x in 0..p.width {
                        // LyricsView.vue: 40px MiSans Bold, letter spacing -0.025em.
                        let dx = 40 + i as i32 * 78 + p.left + x as i32;
                        let dy = 110 - p.top + y as i32;
                        mask[(dx as u32, dy as u32)][0] = glyph.data[(y * p.width + x) as usize];
                    }
                }
            }
            let blurred = [6., 9., 10.].map(|sigma| image::imageops::blur(&mask, sigma));
            RgbaImage::from_fn(896, 160, |x, y| {
                Rgba([
                    mask[(x, y)][0],
                    blurred[0][(x, y)][0],
                    blurred[1][(x, y)][0],
                    blurred[2][(x, y)][0],
                ])
            })
            .into_raw()
        })
        .collect()
}

// utils/spring.ts: soft/overdamped position and underdamped scale, from rest.
fn position(t: f32) -> f32 {
    let u = t.max(0.) * (170_f32 / 0.9).sqrt();
    (1. + u) * (-u).exp()
}
fn scale(t: f32) -> f32 {
    let omega = (4_f32 * 2. * 100. - 25. * 25.).sqrt() / 4.;
    let t = t.max(0.);
    ((omega * t).cos() + 6.25 / omega * (omega * t).sin()) * (-6.25 * t).exp()
}
fn ease(x: f32, a: f32, b: f32) -> f32 {
    bezier(x, a, b, 0.58)
}
fn bezier(x: f32, a: f32, b: f32, c: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x.clamp(0., 1.);
    }
    let cubic = |t: f32, p: f32, q: f32| 3. * t * (1. - t) * ((1. - t) * p + t * q) + t * t * t;
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let t = (lo + hi) * 0.5;
        if cubic(t, a, c) < x { lo = t } else { hi = t }
    }
    cubic((lo + hi) * 0.5, b, 1.)
}
fn radius(n: i32) -> f32 {
    if n == 0 {
        0.
    } else {
        ((1 + n.abs() + i32::from(n < 0)) as f32 * 1.5).min(5.)
    }
}
pub fn layout(w: f32, h: f32, t: f32, blur: bool, mut lyrics: Option<&mut crate::local::Lyrics>) {
    let (current, age) = lyrics
        .as_mut()
        .map(|l| l.update(t))
        .unwrap_or(((t / 2.) as i32, t % 2.));
    let mut poses = gpui_renderer_wgpu::NERI_ROWS.lock().unwrap();
    poses.clear();
    let top = 136.;
    let height = h - 172.;
    let anchor = height * 0.35;
    let left = crate::controls::lyric_left(w);
    let spacing = lyrics.as_ref().map_or(85., |l| l.spacing);
    let browse = lyrics.as_ref().is_some_and(|l| l.browsing());
    let advanced = lyrics.as_ref().is_none_or(|l| l.advanced);
    let (origin, shift) = lyrics.as_ref().map_or((current, 0.), |l| l.anchor(current));
    let mut delay = 0.;
    let mut step = 0.05;
    let transition = bezier(age / 0.4, 0.25, 0.1, 0.25);
    // dom/lyric-line.ts applies a fast attack and slower release to the
    // scale-dependent alpha. Integrate at fixed steps, independent of display Hz.
    let mut incoming = 0.;
    let mut outgoing = 1.;
    let mut release = 1.;
    let mut time = 0_f32;
    while time < age.min(2.) {
        let dt = (age - time).min(1. / 120.);
        time += dt;
        let s = scale(time).clamp(0., 1.);
        incoming += (1. - s - incoming) * (1. - (-50. * dt).exp());
        release *= (-7. * dt).exp();
        outgoing += (s - outgoing) * (1. - (-7. * dt).exp());
    }
    for row in -8..=12 {
        let n = origin + row - current;
        let id = if let Some(lines) = lyrics.as_ref() {
            let Some(slot) = lines.slot(current + n) else {
                continue;
            };
            slot
        } else {
            (current + n).rem_euclid(12) as usize
        };
        let target = anchor + row as f32 * spacing + shift;
        let dt = age - delay;
        if target + 42.5 >= 0. {
            delay += step;
            if n >= 0 {
                step /= 1.05;
            }
        }
        let center = target
            + if browse || !advanced {
                0.
            } else {
                spacing * position(dt)
            };
        if center < -spacing * 0.5 || center > height + spacing * 0.5 {
            continue;
        }
        let factor = match n {
            0 => 1. - scale(age),
            -1 => scale(age),
            _ => 0.,
        }
        .clamp(0., 1.);
        let emphasis = if n == 0 && !browse {
            lyrics
                .as_ref()
                .map_or(0., |l| l.emphasis(current as usize, (t * 1000.) as u64))
        } else {
            0.
        };
        let zoom = (if advanced {
            0.97 + 0.03 * factor + 0.025 * emphasis
        } else {
            1.
        }) * if let Some(lines) = lyrics.as_ref() {
            // Fit ink, not the fixed GPU tile: short lines retain their native size.
            ((w - left - 32.) / lines.width(id)).clamp(0.3, lines.size / 40.)
        } else {
            1.
        };
        let y = top + center - 3. * emphasis;
        let x = if let Some(l) = lyrics.as_ref().filter(|l| l.centered) {
            left + (w - left - 32. - l.width(id) * zoom) * 0.5
        } else {
            left - 8. + 8. * zoom
        };
        let sigma = if blur && !browse {
            (radius(n + 1) + (radius(n) - radius(n + 1)) * transition)
                * lyrics.as_ref().map_or(1., |l| l.blur_strength)
        } else {
            0.
        };
        let mut emit = |x: f32, y: f32, src: f32, width: f32, z: f32, alpha: [f32; 4]| {
            poses.push([
                x / w,
                (y - 40. * z) / h,
                width * z / w,
                80. * z / h,
                src,
                id as f32 * 80.,
                width,
                80.,
                alpha[0],
                alpha[1],
                alpha[2],
                alpha[3],
                top / h,
                height / h,
                sigma,
                0.,
            ]);
        };
        if n != 0 || lyrics.is_some() {
            let a = if browse && n != 0 {
                0.65
            } else if n == 0 {
                (1. - 0.15 * transition) * (0.2 + 0.8 * incoming)
            } else if n == -1 {
                (0.2 + 0.2 * outgoing + 0.6 * release) * (0.85 + 0.15 * transition)
            } else {
                0.2
            };
            let mut alpha = [a, a, 0., 0.];
            let mut cutoff = 0.;
            if let Some(lines) = lyrics.as_mut() {
                let i = (current + n) as usize;
                lines.hits.push((y, lines.lines[i].start_ms));
                if n == 0
                    && let Some((cursor, end)) = lines.cursor(i, (t * 1000.) as u64)
                {
                    alpha = [
                        a,
                        (1. - 0.15 * transition) * (0.2 + 0.2 * incoming),
                        cursor,
                        0.,
                    ];
                    cutoff = end;
                }
            }
            emit(
                x - 20. * zoom,
                y,
                0.,
                lyrics
                    .as_ref()
                    .map_or(448., |l| (l.width(id) + 44.).min(832.)),
                zoom,
                alpha,
            );
            poses.last_mut().unwrap()[15] = cutoff;
            continue;
        }
        let count = LINES[id].chars().count();
        let bright = (1. - 0.15 * transition) * (0.2 + 0.8 * incoming);
        let dark = (1. - 0.15 * transition) * (0.2 + 0.2 * incoming);
        // Adjacent word masks travel together across the whole line.
        let last = (count - 1) as f32 * 0.16;
        let cursor = if age < last {
            age / 0.16 * 39.
        } else {
            (count - 1) as f32 * 39. + (age - last) / (2. - last) * 39.
        } + 26.5
            * (-0.5 + 1.5 * (age / 0.16).min(1.) + 0.5 * ((age - last) / (2. - last)).max(0.));
        for j in 0..count {
            let start = j as f32 * 0.16;
            let tail = j + 1 == count;
            let duration = if tail { 2. - last } else { 0.16 };
            let elapsed = age - start;
            let mut lift = 2. * ease(elapsed / duration.max(1.), 0., 0.);
            let mut amount = 0.;
            let mut glow = 0.;
            if duration >= 0.7 {
                let du = duration.max(1.);
                let time = du * 1.2;
                let u = elapsed / time;
                let peak = if u < 0.5 {
                    ease(u * 2., 0.2, 0.4)
                } else {
                    1. - ease(u * 2. - 1., 0.3, 0.)
                };
                amount = peak * (du / 2.).powi(3) * 0.6 * 1.6;
                glow = peak * (du / 3.).powi(3) * 0.5 * 1.5;
                lift += 2.
                    * (((elapsed + 0.4) / (time * 1.4)).clamp(0., 1.) * std::f32::consts::PI).sin()
                    + amount;
            }
            let offset = j as f32 * 39.;
            emit(
                x + (offset - 2.55 * amount) * zoom,
                y - lift * zoom,
                20. + offset,
                39.,
                zoom * (1. + amount * 0.1),
                [bright, dark, cursor - offset, glow],
            );
        }
    }
}
