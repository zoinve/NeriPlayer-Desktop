use super::*;

fn protect(p: &mut AudioEffectsProfile) {
    p.enabled = true;
    let a = &mut p.sound;
    if !a.dynamics_enabled {
        reset_dynamics(a);
    }
    a.limiter_enabled = true;
    a.limiter_ceiling_db = a.limiter_ceiling_db.min(-0.5);
}

pub(super) fn speaker(d: &mut AudioEffectsSettings, out: &str) {
    d.speaker.enabled = !d.speaker.enabled;
    if d.speaker.enabled {
        d.auto_headroom = true;
        protect(profile(d, out));
    }
}

// Inverse pair from listening.ts: preserve fine control around neutral.
fn position(x: f32) -> f32 {
    x.signum() * ((0.16 + 2.4 * x.abs().min(1.)).sqrt() - 0.4) / 1.2 * 100.
}
pub(super) fn apply(p: &mut AudioEffectsProfile, i: usize, x: f32) {
    protect(p);
    p.preset_id = "custom".into();
    let a = &mut p.sound;
    let t = x / 100.;
    let strength = t * (0.4 + 0.6 * t.abs());
    if i == 4 {
        if !a.space_enabled {
            reset_space(a);
        }
        a.mono = false;
        a.stereo_width = 1. + strength;
    } else {
        if !a.tone_enabled {
            reset_tone(a);
        }
        match i {
            0 => a.bass_db = 12. * strength,
            1 => {
                a.vocal = strength;
                if x > 0. {
                    a.vocal_removal = 0.;
                }
            }
            2 => a.treble_db = 12. * strength,
            _ => a.warmth = strength,
        }
    }
}

pub(super) fn view(a: &AudioEffectsSound, cx: &Context<Player>) -> Div {
    let reset = Edit::Value(
        |p, _, _| {
            let a = &mut p.sound;
            a.bass_db = 0.;
            a.treble_db = 0.;
            a.warmth = 0.;
            a.vocal = 0.;
            a.stereo_width = 1.;
        },
        0,
        0.,
    );
    let mut controls = row().flex_wrap().gap_2();
    for (i, (name, raw, min)) in [
        ("低音 · 轻盈 / 饱满", a.bass_db / 12., -100.),
        ("人声 · 自然 / 突出", a.vocal, 0.),
        ("明亮度 · 柔和 / 明亮", a.treble_db / 12., -100.),
        ("温暖感 · 自然 / 温暖", a.warmth, 0.),
        ("空间感 · 集中 / 开阔", a.stereo_width - 1., -100.),
    ]
    .into_iter()
    .enumerate()
    {
        let enabled = if i == 4 {
            a.space_enabled
        } else {
            a.tone_enabled
        };
        controls = controls.child(slider(
            name,
            if enabled { position(raw) } else { 0. },
            [min, 100., 1.],
            "听感",
            move |x| Edit::Listen(i, x),
            cx,
        ));
    }
    column()
        .gap_2()
        .child(
            row()
                .child(div().flex_1().child("按听感微调"))
                .child(button("五项归零", false, Set(reset), cx)),
        )
        .child(
            div()
                .text_xs()
                .opacity(0.75)
                .child("先选喜欢的音色，再调整下面五项。已关闭的分区会从自然音色重新起步。"),
        )
        .child(controls)
        .child(
            div()
                .text_xs()
                .opacity(0.75)
                .child("调节时自动预留增益余量并开启峰值保护；保留耳机校正。"),
        )
}
