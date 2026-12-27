use super::*;
use serde_json::{Value, json};
use std::io::Read;

const FORMAT: &str = "neriplayer-audio-effects-profile";
const LIMIT: usize = 128 * 1024;

fn add(d: &mut AudioEffectsSettings, name: String, sound: AudioEffectsSound) -> String {
    let id = format!("user_{}", uuid::Uuid::new_v4());
    d.user_presets.push(AudioEffectsUserPreset {
        id: id.clone(),
        name,
        sound,
    });
    id
}

pub(super) fn verify_roundtrip(source: &AudioEffectsSettings, out: &str) {
    let code = share(source, out);
    let mut copy = AudioEffectsSettings::default();
    import(&mut copy, "", &code).unwrap();
    assert_eq!(&copy.main, active(source, out));
    let sound = copy.main.sound.clone();
    let id = add(&mut copy, "测试预设".into(), sound);
    copy.main.preset_id = id;
    let named = share(&copy, "");
    let mut target = AudioEffectsSettings::default();
    for _ in 0..2 {
        import(&mut target, "", &named).unwrap();
        assert_eq!(target.user_presets.len(), 1);
        assert_eq!(target.user_presets[0].name, "测试预设");
        assert_eq!(target.main.preset_id, target.user_presets[0].id);
        assert_eq!(target.main.sound, copy.main.sound);
    }
}

fn share(d: &AudioEffectsSettings, out: &str) -> String {
    let p = active(d, out);
    let name = d
        .user_presets
        .iter()
        .find(|u| u.id == p.preset_id)
        .map_or("", |u| u.name.as_str());
    json!({"format":FORMAT,"version":2,"displayName":name,
        "name":if name.is_empty(){"NeriPlayer PC"}else{name},
        "id":if p.preset_id=="custom"{"pc_custom"}else{p.preset_id.as_str()},
        "sound":p.sound,"profile":p})
    .to_string()
}

fn import(d: &mut AudioEffectsSettings, out: &str, text: &str) -> Result<String, &'static str> {
    let data: Value = serde_json::from_str(text).map_err(|_| "音效 JSON 格式无效")?;
    if data.get("format").is_some_and(|f| f != FORMAT)
        || data
            .get("version")
            .is_some_and(|v| !matches!(v.as_u64(), Some(1 | 2)))
    {
        return Err("不支持的音效分享格式或版本");
    }
    let raw = data.get("profile").unwrap_or(&data);
    if !raw["sound"].is_object() {
        return Err("分享码缺少 sound 对象");
    }
    let mut p: AudioEffectsProfile =
        serde_json::from_value(raw.clone()).map_err(|_| "音效参数格式无效")?;
    if p.sound.equalizer_bands_db.len() > 10
        || p.sound.parametric_bands.len() > 10
        || p.sound
            .parametric_bands
            .iter()
            .any(|b| !FILTERS.iter().any(|f| f.0 == b.r#type))
    {
        return Err("均衡器段数或滤波器类型无效");
    }
    p.sound.normalize();
    p.enabled = raw["enabled"].as_bool().unwrap_or(true);
    let name: String = data["displayName"]
        .as_str()
        .or_else(|| data["name"].as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(24)
        .collect();
    p.preset_id = "custom".into();
    let mut message = "已应用分享码";
    if !name.is_empty() {
        if let Some(u) = d
            .user_presets
            .iter()
            .find(|u| u.name == name && u.sound == p.sound)
        {
            p.preset_id = u.id.clone();
        } else if d.user_presets.len() < 50 {
            p.preset_id = add(d, name, p.sound.clone());
            message = "已导入并应用预设";
        } else {
            message = "已应用，预设已满，未另存";
        }
    }
    *profile(d, out) = p;
    Ok(message.into())
}

#[derive(Clone, Copy)]
enum Op {
    Save,
    Copy,
    Paste(bool),
    File(bool),
}

fn apply(
    player: &mut Player,
    layout: &Entity<Layout>,
    text: Result<String, &'static str>,
    eq: bool,
    cx: &mut Context<Player>,
) {
    let result = text.and_then(|text| {
        if text.len() > LIMIT {
            return Err("导入内容超过 128 KiB");
        }
        let text = text.trim().trim_start_matches('\u{feff}');
        let s = player.shell.as_mut().ok_or("播放器不可用")?;
        let out = s.state.sound.output.as_deref().unwrap_or("");
        let d = &mut s.state.prefs.dsp;
        if eq {
            let mut next = active(d, out).clone();
            let message = super::autoeq::parse(text, &mut next)?;
            *profile(d, out) = next;
            Ok(message)
        } else {
            import(d, out, text)
        }
    });
    if result.is_ok() {
        player.commit_dsp(true, cx);
    }
    layout
        .read(cx)
        .status
        .replace(result.unwrap_or_else(str::to_owned));
    cx.notify();
}

fn chip(label: &'static str, op: Op, layout: &Entity<Layout>, cx: &Context<Player>) -> Div {
    let layout = layout.clone();
    row()
        .px_3()
        .h(px(34.))
        .rounded_full()
        .bg(rgba(appearance::button_colors(cx).0 << 8 | 0x18))
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0x92929e30)))
        .child(preferences::tr(label))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |player, _, _, cx| {
                let Some(s) = player.shell.as_mut() else {
                    return;
                };
                let out = s.state.sound.output.as_deref().unwrap_or("");
                let d = &mut s.state.prefs.dsp;
                match op {
                    Op::Save => {
                        let name = layout.read(cx).name.borrow().trim().to_owned();
                        if name.is_empty() || d.user_presets.len() >= 50 {
                            layout
                                .read(cx)
                                .status
                                .replace("请输入预设名称，最多保存 50 个预设".into());
                        } else {
                            let sound = active(d, out).sound.clone();
                            let id = add(d, name, sound);
                            profile(d, out).preset_id = id;
                            layout.read(cx).category.set(6);
                            layout.read(cx).name.take();
                            layout.read(cx).status.replace("预设已保存".into());
                            player.commit_dsp(true, cx);
                        }
                    }
                    Op::Copy => {
                        cx.write_to_clipboard(ClipboardItem::new_string(share(d, out)));
                        layout.read(cx).status.replace("已复制分享码".into());
                    }
                    Op::Paste(eq) => {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|v| v.text())
                            .ok_or("剪贴板中没有文本");
                        apply(player, &layout, text, eq, cx);
                    }
                    Op::File(eq) => {
                        let layout = layout.clone();
                        let dialog = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some(label.into()),
                        });
                        cx.spawn(async move |this, cx| {
                            let Ok(Ok(Some(paths))) = dialog.await else {
                                return;
                            };
                            let Some(path) = paths.into_iter().next() else {
                                return;
                            };
                            let text = cx
                                .background_executor()
                                .spawn(async move {
                                    let mut buf = String::new();
                                    std::fs::File::open(path)
                                        .and_then(|f| {
                                            f.take((LIMIT + 1) as u64).read_to_string(&mut buf)
                                        })
                                        .map(|_| buf)
                                        .map_err(|_| "无法读取 UTF-8 文本文件")
                                })
                                .await;
                            let _ =
                                this.update(cx, |player, cx| apply(player, &layout, text, eq, cx));
                        })
                        .detach();
                    }
                }
                cx.notify();
            }),
        )
}
pub(super) fn toolbar(
    d: &AudioEffectsSettings,
    layout: Entity<Layout>,
    cx: &Context<Player>,
) -> Div {
    column()
        .gap_2()
        .child(
            row()
                .flex_wrap()
                .gap_2()
                .when(d.user_presets.len() < 50, |r| {
                    r.child(field::name(layout.clone(), cx)).child(chip(
                        "保存预设",
                        Op::Save,
                        &layout,
                        cx,
                    ))
                })
                .when(d.user_presets.len() >= 50, |r| {
                    r.child("已达到 50 个预设上限")
                })
                .child(chip("导入预设文件", Op::File(false), &layout, cx))
                .child(chip("粘贴并应用分享码", Op::Paste(false), &layout, cx))
                .child(chip("复制分享码", Op::Copy, &layout, cx)),
        )
        .when(!layout.read(cx).status.borrow().is_empty(), |d| {
            d.child(
                div()
                    .text_xs()
                    .child(layout.read(cx).status.borrow().clone()),
            )
        })
}
pub(super) fn autoeq(layout: Entity<Layout>, cx: &Context<Player>) -> Div {
    row()
        .flex_wrap()
        .gap_2()
        .child("AutoEQ 耳机校正")
        .child(chip("选择 AutoEQ 文件", Op::File(true), &layout, cx))
        .child(chip("粘贴并应用 AutoEQ", Op::Paste(true), &layout, cx))
        .child(
            div()
                .text_xs()
                .child(layout.read(cx).status.borrow().clone()),
        )
}
