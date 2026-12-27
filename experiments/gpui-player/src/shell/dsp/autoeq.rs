use super::*;
use neri_playback::dsp_settings::ParametricEqBand;

fn number(token: &str) -> Result<f32, &'static str> {
    token
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or("AutoEQ 参数必须是有限数值")
}
fn graphic(data: &str) -> Result<Vec<f32>, &'static str> {
    let mut points = Vec::new();
    for entry in data.split(';').filter(|s| !s.trim().is_empty()) {
        let mut pair = entry.split_whitespace();
        let hz = number(pair.next().unwrap_or(""))?;
        let gain = number(pair.next().unwrap_or(""))?;
        if hz <= 0. || pair.next().is_some() {
            return Err("GraphicEQ 频率或增益格式无效");
        }
        points.push((hz, gain));
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    if points.len() < 2 || points.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err("GraphicEQ 至少需要两个点且频率不能重复");
    }
    Ok(FREQUENCIES
        .map(|hz| {
            let i = points.partition_point(|p| p.0 < hz);
            if i == 0 {
                return points[0].1;
            }
            if i == points.len() {
                return points[i - 1].1;
            }
            let (l, a) = points[i - 1];
            let (r, b) = points[i];
            let t = (hz.ln() - l.ln()) / (r.ln() - l.ln());
            a * (1. - t) + b * t
        })
        .to_vec())
}

pub(super) fn parse(text: &str, p: &mut AudioEffectsProfile) -> Result<String, &'static str> {
    let mut bands = Vec::new();
    let mut preamp = 0.;
    let mut curve = None;
    let mut skipped = 0;
    for line in text.lines() {
        let line = line
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if line.is_empty() {
            continue;
        }
        let Some((key, body)) = line.split_once(':') else {
            return Err("AutoEQ 指令缺少冒号");
        };
        match key.trim() {
            "preamp" => {
                preamp = number(
                    body.trim()
                        .strip_suffix("db")
                        .ok_or("前级增益缺少 dB")?
                        .trim(),
                )?
            }
            "graphiceq" => {
                if curve.is_some() {
                    return Err("仅支持一个 GraphicEQ 定义");
                }
                curve = Some(graphic(body)?);
            }
            k if k.starts_with("filter") => {
                let mut tokens = body.split_whitespace();
                let enabled = match tokens.next() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err("Filter 缺少 ON/OFF"),
                };
                let kind = match tokens.next().unwrap_or("") {
                    "pk" | "peq" => "peak",
                    "ls" | "lsc" | "lsq" => "low_shelf",
                    "hs" | "hsc" | "hsq" => "high_shelf",
                    "lp" | "lpq" => "low_pass",
                    "hp" | "hpq" => "high_pass",
                    "no" => "notch",
                    "bp" => "band_pass",
                    _ => {
                        skipped += 1;
                        continue;
                    }
                };
                let mut hz = None;
                let mut gain = None;
                let mut q = 0.707;
                while let Some(key) = tokens.next() {
                    let unit = match key {
                        "fc" => "hz",
                        "gain" => "db",
                        "q" => "",
                        _ => return Err("未知 Filter 参数"),
                    };
                    let token = tokens.next().ok_or("Filter 参数缺失")?;
                    let value = if let Some(v) = token.strip_suffix(unit) {
                        number(v)?
                    } else {
                        if tokens.next() != Some(unit) {
                            return Err("Filter 参数单位无效");
                        }
                        number(token)?
                    };
                    match key {
                        "fc" => hz = Some(value),
                        "gain" => gain = Some(value),
                        _ => q = value,
                    }
                }
                let frequency_hz = hz.filter(|h| *h > 0.).ok_or("Filter 缺少有效的 Fc")?;
                if gain.is_none() && matches!(kind, "peak" | "low_shelf" | "high_shelf") {
                    return Err("Filter 缺少 Gain");
                }
                if bands.len() == 10 {
                    skipped += 1;
                    continue;
                }
                bands.push(ParametricEqBand {
                    enabled,
                    r#type: kind.into(),
                    frequency_hz,
                    gain_db: gain.unwrap_or_default(),
                    q,
                });
            }
            _ => skipped += 1,
        }
    }
    let message = if let Some(curve) = curve {
        if !bands.is_empty() {
            return Err("不能同时导入 GraphicEQ 和 Filter");
        }
        p.sound.equalizer_bands_db = curve;
        "已映射至 10 段均衡".to_owned()
    } else {
        if bands.is_empty() {
            return Err("未找到有效的 AutoEQ 滤波器或 GraphicEQ");
        }
        p.sound.parametric_enabled = true;
        p.sound.parametric_bands = bands;
        format!("已应用 {} 个滤波器", p.sound.parametric_bands.len())
    };
    p.enabled = true;
    p.preset_id = "custom".into();
    p.sound.equalizer_enabled = true;
    p.sound.preamp_db = preamp;
    p.sound.normalize();
    Ok(format!("{message} · 已跳过 {skipped} 项"))
}
