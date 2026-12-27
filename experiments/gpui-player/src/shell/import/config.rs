use super::*;
use serde_json::{Value, json};
use std::io::{Read, Write};

// Only these keys travel between devices. Apply the same filter to untrusted imports.
const FIELDS: &[&str] = &[
    "home_hidden",
    "home_order",
    "international",
    "light",
    "blur",
    "translation",
    "roman",
    "words",
    "lyric_size",
    "lyric_center",
    "lyric_spacing",
    "desktop",
    "offset",
    "speed",
    "bands",
    "dynamic",
    "player_ui",
    "download_parallelism",
];
const GROUPS: &[(&str, &str)] = &[
    (
        "prefs",
        "language page lightweight double restart fade crossfade durations forget_position forget_mode long_form static_audio cover_blur cover_radius cover_dim hide_quality local_fallback skip_sponsors mood local_mood drc yt_source content explicit videos translation advanced threshold lyric_face blur limit follow tags standard_lrc lyric_source prefer_lines dsp",
    ),
    (
        "appearance",
        "mode source color tint strength text zoom icon glass radius font blur opacity dim",
    ),
    (
        "sound",
        "pitch balance gain normalize vinyl quality bili_level yt_level",
    ),
];
fn transfer(src: &Value, dst: &mut Value) -> Result<(), String> {
    let get = |v: &Value, key: &str| {
        v.get(key)
            .cloned()
            .ok_or_else(|| format!("配置缺少字段：{key}"))
    };
    for &k in FIELDS {
        dst[k] = get(src, k)?;
    }
    for &(section, keys) in GROUPS {
        for k in keys.split_whitespace() {
            dst[section][k] = get(&src[section], k)?;
        }
    }
    Ok(())
}
fn export(state: &State) -> Result<Value, String> {
    let mut out = json!({"format":"neriplayer-native-settings-v1"});
    transfer(
        &serde_json::to_value(state).map_err(|e| e.to_string())?,
        &mut out,
    )?;
    Ok(out)
}
fn read(path: &Path) -> Result<Value, String> {
    let mut data = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(2_097_153).read_to_end(&mut data))
        .map_err(|_| "无法读取配置")?;
    if data.len() > 2_097_152 {
        return Err("配置文件过大".into());
    }
    let value: Value = serde_json::from_slice(&data).map_err(|_| "无效的配置文件")?;
    if value["format"] != "neriplayer-native-settings-v1" {
        return Err("不支持的配置版本".into());
    }
    Ok(value)
}
fn write(path: &Path, value: Value) -> Result<String, String> {
    let mut tmp = tempfile::NamedTempFile::new_in(path).map_err(|_| "无法创建配置文件")?;
    tmp.write_all(&serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?)
        .map_err(|_| "写入失败")?;
    let name = format!(
        "NeriPlayer-settings-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    tmp.persist_noclobber(path.join(&name))
        .map_err(|_| "保存失败，请检查目录权限或同名文件")?;
    Ok(format!("已导出 {name}"))
}
impl Player {
    fn restore_config(&mut self, value: Value, cx: &mut Context<Self>) -> Result<String, String> {
        let s = self.shell.as_mut().unwrap();
        let mut merged = serde_json::to_value(&s.state).map_err(|e| e.to_string())?;
        transfer(&value, &mut merged)?;
        let mut next: State = serde_json::from_value(merged).map_err(|_| "配置字段类型不正确")?;
        next.speed = next.speed.clamp(50, 200);
        next.download_parallelism = next.download_parallelism.clamp(1, 8);
        next.lyric_size = next.lyric_size.clamp(24, 56);
        next.lyric_spacing = next.lyric_spacing.clamp(60, 140);
        next.offset = next.offset.clamp(-30000, 30000);
        next.bands = next.bands.map(|b| b.clamp(-1200, 1200));
        next.prefs.initialize();
        if next.prefs.cover_blur {
            next.dynamic = false;
        }
        next.prefs.apply_content(next.international);
        if !s.smoke {
            next.prefs.configure_cache();
        }
        s.state.appearance.restore(next.appearance, next.light, cx);
        macro_rules! apply { ($($field:ident),*)=>{$(s.state.$field=next.$field;)*} }
        apply!(
            prefs,
            sound,
            home_hidden,
            home_order,
            international,
            light,
            blur,
            translation,
            roman,
            words,
            lyric_size,
            lyric_center,
            lyric_spacing,
            desktop,
            offset,
            speed,
            bands,
            dynamic,
            player_ui,
            download_parallelism
        );
        if let Some(a) = self.audio.as_mut() {
            s.apply(a)
        }
        s.save();
        Ok("已应用原生版配置".into())
    }
}
impl Shell {
    pub(in crate::shell) fn verify_config(&self) {
        let dir = tempfile::tempdir().unwrap();
        let snapshot = export(&self.state).unwrap();
        assert!(snapshot.get("system").is_none());
        assert!(snapshot["prefs"].get("room_id").is_none());
        assert!(snapshot["appearance"].get("image").is_none());
        write(dir.path(), snapshot.clone()).unwrap();
        let path = dir
            .path()
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut restored = read(&path).unwrap();
        assert_eq!(restored, snapshot);
        restored["prefs"]["room_id"] = json!("foreign");
        restored["prefs"]["lightweight"] = json!(true);
        restored["system"] = json!({"proxy":"foreign"});
        let mut dst = serde_json::to_value(&self.state).unwrap();
        let local = dst["system"].clone();
        transfer(&restored, &mut dst).unwrap();
        assert_eq!(dst["system"], local);
        let result: State = serde_json::from_value(dst).unwrap();
        assert_eq!(result.prefs.room_id, self.state.prefs.room_id);
        assert!(result.prefs.lightweight);
        println!("PASS configuration export, round-trip, local identity and proxy isolation");
    }
    pub(in crate::shell) fn config_backup(&mut self, save: bool, cx: &mut Context<Player>) {
        if self.import.loading {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: !save,
            directories: save,
            multiple: false,
            prompt: Some(
                if save {
                    "选择配置导出目录"
                } else {
                    "选择要应用的原生版配置"
                }
                .into(),
            ),
        });
        let snapshot = save.then(|| export(&self.state));
        self.import.loading = true;
        cx.spawn(async move |this, cx| {
            let path = dialog
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|v| v.into_iter().next());
            let result = cx
                .background_executor()
                .spawn(async move {
                    let path = path.ok_or("已取消".to_string())?;
                    match snapshot {
                        Some(v) => write(&path, v?).map(Ok),
                        None => read(&path).map(Err),
                    }
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let message = match result {
                    Ok(Err(value)) => p.restore_config(value, cx).unwrap_or_else(|e| e),
                    Ok(Ok(msg)) | Err(msg) => msg,
                };
                let preview = &mut p.shell.as_mut().unwrap().import;
                preview.loading = false;
                preview.message = message;
                cx.notify();
            });
        })
        .detach();
    }
}
