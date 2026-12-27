use super::*;
use neri_mod::{
    LxMode,
    manifest::{ModSettingType as Kind, Risk},
};

const DOCS: &str = "https://github.com/cwuom/NeriPlayer/tree/master/docs/mod";
const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(in crate::shell) enum Command {
    Disable,
    Uninstall,
    Clear,
    ClearLogs,
    CopyLogs,
    Code,
    CopyCode,
    Export,
    Files,
    Docs,
    Homepage,
    Link,
    Update,
    Notice,
    PasteCode,
    Lx,
    HomeOwner(Option<usize>),
    Sync(&'static str),
    Restore(usize),
    Quality(bool, Option<usize>),
    Setting(usize, Option<usize>),
    Reload,
}
use self::Command::*;

pub(super) enum Origin {
    Path(PathBuf),
    Bytes(Vec<u8>),
    Link(String, Option<String>),
}

fn web_url(raw: &str) -> Result<reqwest::Url, String> {
    reqwest::Url::parse(raw.trim())
        .ok()
        .filter(|u| {
            matches!(u.scheme(), "https" | "http")
                && u.username().is_empty()
                && u.password().is_none()
        })
        .ok_or_else(|| "无效的网页地址".into())
}

fn download_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = web_url(raw)?;
    if url.scheme() != "https" {
        return Err("请使用 HTTPS 直链".into());
    }
    if let Some(ip) = url
        .host_str()
        .and_then(|s| s.trim_matches(['[', ']']).parse().ok())
    {
        neri_mod::refuse_local(ip).map_err(|e| e.to_string())?;
    }
    Ok(url)
}

pub(super) async fn download(raw: &str) -> Result<Vec<u8>, String> {
    let url = download_url(raw)?;
    let mut response = Bridge
        .client(false)?
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "下载失败：{}，请使用 HTTPS 直链",
            response.status()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if chunk.len() > LIMIT - bytes.len() {
            return Err("模组包超过 32 MB".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(super) fn stream_quality<'a>(installed: Option<&'a InstalledMod>, reason: &str) -> &'a str {
    installed
        .and_then(|v| {
            let source = v.contributions.source.as_ref()?;
            let level = if reason == "download" {
                &v.download_quality
            } else {
                &v.quality
            };
            level
                .as_ref()
                .filter(|q| source.qualities.contains(q))
                .map(String::as_str)
        })
        .unwrap_or("standard")
}

// No service, registry, clipboard or HTTP client is attached to this fixture.
pub(super) fn verify() {
    let mut panel = Panel::default();
    panel.ask_disable();
    let old = panel.question_id().unwrap();
    assert!(matches!(&panel.editor, Some((Disable, _))));
    assert!(panel.finish_editor(false).is_none());
    assert!(panel.question_id().is_none() && !panel.busy);

    panel.open_origin(Link, String::new());
    assert!(panel.typing() && !panel.edit_dialog(old, Edit::Default));
    panel.dialog_field().value = " https://example.invalid/mod.zip ".into();
    let (Link, answer) = panel.finish_editor(true).unwrap() else {
        panic!("expected link editor")
    };
    assert_eq!(
        download_url(answer["value"].as_str().unwrap())
            .unwrap()
            .as_str(),
        "https://example.invalid/mod.zip"
    );
    for url in [
        "",
        "http://example.invalid",
        "file:///mod.js",
        "https://a:b@example.invalid",
        "https://127.0.0.1/",
        "https://[::1]/",
    ] {
        assert!(download_url(url).is_err(), "{url}");
    }

    panel.edit_local(
        Setting(0, None),
        json!({"title":"测试设置","fields":[
            {"key":"enabled","title":"开关","type":"switch","default":false},
            {"key":"mode","title":"模式","type":"select","options":["a","b"]},
            {"key":"gain","title":"增益","type":"slider","min":0,"max":10,"step":2},
            {"key":"note","title":"备注","type":"text"}
        ]}),
    );
    let id = panel.question_id().unwrap();
    for edit in [
        Edit::Pick(0, 0),
        Edit::Pick(1, 1),
        Edit::Slide(2, 0.57),
        Edit::Focus(3),
    ] {
        assert!(!panel.edit_dialog(id, edit));
    }
    panel.dialog_field().value = "隔离测试".into();
    assert!(panel.edit_dialog(id, Edit::Default));
    assert_eq!(
        panel.finish_editor(true).unwrap().1,
        json!({"enabled":true,"mode":"b","gain":6.0,"note":"隔离测试"})
    );
    let mut fixture = InstalledMod::default();
    fixture.contributions.source = Some(neri_mod::manifest::ModSourceSpec {
        qualities: vec!["high".into(), "studio".into()],
        ..Default::default()
    });
    fixture.quality = Some("high".into());
    fixture.download_quality = Some("studio".into());
    assert_eq!(stream_quality(Some(&fixture), "play"), "high");
    assert_eq!(stream_quality(Some(&fixture), "download"), "studio");
    fixture.quality = Some("removed".into());
    fixture.download_quality = None;
    assert_eq!(stream_quality(Some(&fixture), "play"), "standard");
    assert_eq!(stream_quality(Some(&fixture), "download"), "standard");
    assert!(panel.error.is_empty() && panel.service.is_none() && panel.editor.is_none());
}

#[derive(Default)]
pub(super) struct DetailState {
    revision: Option<u32>,
    values: Value,
    storage: Option<usize>,
    code: Option<String>,
    pub(super) files: bool,
}

fn action(c: Command) -> Action {
    Mod(Manage(c))
}

fn wants_home(v: &InstalledMod) -> bool {
    v.running()
        && v.is_granted(Permission::Home)
        && v.contributions.home.as_ref().is_some_and(|home| {
            home.page.as_ref().is_none_or(|target| {
                v.is_granted(Permission::Page)
                    && v.contributions.pages.iter().any(|p| p.id == target.page)
            })
        })
}

pub(super) fn permission(key: &str, hosts: &[String]) -> String {
    let high = Permission::find(key).is_some_and(|p| p.risk() == Risk::High)
        || key == "network" && hosts.iter().any(|h| h == "*");
    let mobile = matches!(
        key,
        "ui.vibrate" | "ui.gesture" | "audio.effects" | "server" | "server.lan"
    );
    let label = match key {
        "network" => "访问网络",
        "network.lan" => "访问局域网",
        "storage" => "保存数据",
        "source" => "提供音源",
        "account" => "账号登录",
        "player.read" => "读取播放状态",
        "audio.read" => "读取音频",
        "player.control" => "控制播放",
        "playback.modify" => "修改播放地址",
        "audio.effects" => "音效",
        "lyrics.modify" => "修改歌词",
        "search.modify" => "修改搜索结果",
        "lists.modify" => "修改列表",
        "metadata.modify" => "修改歌曲信息",
        "downloads" => "提供下载",
        "library.read" => "读取音乐库",
        "library.write" => "修改音乐库",
        "platform.read" => "读取平台数据",
        "platform.write" => "修改平台数据",
        "server" => "启动服务",
        "server.lan" => "局域网服务",
        "ui.menu" => "菜单",
        "ui.toast" => "通知",
        "ui.dialog" => "弹窗",
        "ui.share" => "分享与外部链接",
        "ui.background" => "背景",
        "ui.effect" => "视觉效果",
        "ui.icon" => "图标",
        "ui.theme" => "主题",
        "ui.text" => "替换界面文字",
        "history.read" => "读取播放历史",
        "history.modify" => "修改播放历史",
        "downloads.read" => "读取下载记录",
        "downloads.write" => "管理下载",
        "ui.vibrate" => "振动",
        "ui.sound" => "提示音",
        "player.volume" => "调节音量",
        "device.state" => "读取设备状态",
        "ui.gesture" => "手势",
        "ui.page" => "模组页面",
        "ui.bar" => "顶栏按钮",
        "ui.home" => "接管首页",
        _ => key,
    };
    format!(
        "{}{}{}",
        if high { "需留意 · " } else { "" },
        label,
        if mobile { " · 仅手机" } else { "" }
    )
}

impl Panel {
    pub(super) fn own_settings(
        &self,
        mut root: Div,
        v: &InstalledMod,
        cx: &Context<Player>,
    ) -> Div {
        if v.id() == LX_HOST {
            root = root.child(section("洛雪脚本"));
            let list = self.installed();
            let mut count = 0;
            for (i, script) in list
                .iter()
                .enumerate()
                .filter(|(_, s)| s.manifest.kind == ModKind::Lx)
            {
                root = root.child(mod_row(i, script, cx));
                count += 1;
            }
            if count == 0 {
                root = root.child(caption("尚未导入脚本"))
            }
            root = root
                .child(
                    row()
                        .flex_wrap()
                        .child(button("导入文件", false, Mod(File), cx))
                        .child(button("从链接导入", false, action(Link), cx)),
                )
                .child(
                    setting_row(52, "优先使用洛雪音源", "关闭时仅在平台无法播放时使用。").child(
                        settings::toggle("lx-mode", v.lx_mode == LxMode::Always, action(Lx), cx),
                    ),
                );
        }
        if let Some(src) = &v.contributions.source
            && v.running()
            && v.is_granted(Permission::Source)
            && (src.login.is_none() || v.account_name.is_some())
        {
            for (key, method, name, desc) in [
                (
                    "likes",
                    "like",
                    "同步收藏",
                    "将收藏和取消收藏的操作同步到此音源。",
                ),
                (
                    "plays",
                    "played",
                    "同步播放记录",
                    "将听过的歌曲同步到此音源。",
                ),
            ] {
                if src.methods.iter().any(|m| m == method) {
                    root = root.child(setting_row(52, name, desc).child(settings::toggle(
                        format!("sync-{}-{key}", v.id()),
                        v.synced.contains(key),
                        action(Sync(key)),
                        cx,
                    )))
                }
            }
        }
        if !v.manifest.settings.is_empty() {
            root = root.child(section("模组设置"));
            if !self.detail.values.is_object() {
                root = root.child(caption("尚未读取设置"));
            } else {
                for (i, s) in v.manifest.settings.iter().enumerate() {
                    let value = &self.detail.values[&s.key];
                    let edit = action(Setting(i, None));
                    let base = setting_row(52, &s.title, &s.description);
                    root = root.child(match s.kind {
                        Kind::Switch => base.child(settings::toggle(
                            format!("mod-{}-setting-{i}", v.id()),
                            value == true,
                            edit,
                            cx,
                        )),
                        Kind::Button if !v.running() => base.child(caption("启用后可用")),
                        Kind::Button => base.child(button("执行", false, edit, cx)),
                        Kind::Select if s.options.len() <= 6 => card()
                            .child(s.title.clone())
                            .when(!s.description.is_empty(), |d| {
                                d.child(caption(s.description.clone()))
                            })
                            .child(row().flex_wrap().children(s.options.iter().enumerate().map(
                                |(j, o)| {
                                    button(
                                        o.title
                                            .as_ref()
                                            .filter(|t| !t.is_empty())
                                            .unwrap_or(&o.value)
                                            .clone(),
                                        value == o.value.as_str(),
                                        action(Setting(i, Some(j))),
                                        cx,
                                    )
                                },
                            ))),
                        _ => {
                            let text = match s.kind {
                                Kind::Slider => format!("{}", value.as_f64().unwrap_or(s.min)),
                                Kind::Select => s
                                    .options
                                    .iter()
                                    .find(|o| value == o.value.as_str())
                                    .and_then(|o| o.title.as_deref())
                                    .or(value.as_str())
                                    .unwrap_or("请选择")
                                    .to_string(),
                                _ => value.as_str().unwrap_or_default().to_string(),
                            };
                            base.child(caption(text).min_w_0().max_w(px(200.)).truncate())
                                .child(button("编辑", false, edit, cx))
                        }
                    });
                }
            }
        }
        if wants_home(v) {
            let list = self.installed();
            let candidates = list.iter().enumerate().filter(|(_, m)| wants_home(m));
            let owner = candidates
                .clone()
                .filter(|(_, m)| m.home_turn != -1)
                .min_by_key(|(_, m)| {
                    if m.home_turn > 0 {
                        m.home_turn
                    } else {
                        i64::MAX
                    }
                })
                .map(|(i, _)| i);
            let mut choices = row().flex_wrap().child(button(
                "应用首页",
                owner.is_none(),
                action(HomeOwner(None)),
                cx,
            ));
            for (i, m) in candidates {
                choices = choices.child(button(
                    m.manifest.name.clone(),
                    owner == Some(i),
                    action(HomeOwner(Some(i))),
                    cx,
                ));
            }
            root = root.child(section("首页归属")).child(choices);
        }
        if let Some(src) = &v.contributions.source {
            let mut seen = BTreeSet::new();
            let levels: Vec<_> = src
                .qualities
                .iter()
                .enumerate()
                .filter(|(_, k)| seen.insert(k.as_str()))
                .take(16)
                .filter_map(|(i, k)| {
                    let named = src
                        .levels
                        .iter()
                        .find(|l| l.id == *k && !l.title.trim().is_empty());
                    let label = match named {
                        Some(l) => l.title.chars().take(40).collect::<String>(),
                        None => match k.as_str() {
                            "standard" => "标准",
                            "high" => "极高",
                            "lossless" => "无损",
                            "hires" => "Hi-Res",
                            _ => return None,
                        }
                        .into(),
                    };
                    Some((i, k, label, named))
                })
                .collect();
            if levels.iter().any(|(_, _, _, named)| named.is_some()) {
                for (download, title, picked) in [
                    (false, "播放音质", &v.quality),
                    (true, "下载音质", &v.download_quality),
                ] {
                    let active = levels
                        .iter()
                        .find(|(_, k, _, _)| Some(k.as_str()) == picked.as_deref());
                    let mut choices = row().flex_wrap().child(button(
                        "跟随应用",
                        active.is_none(),
                        action(Quality(download, None)),
                        cx,
                    ));
                    for (i, k, label, _) in &levels {
                        choices = choices.child(button(
                            label.clone(),
                            picked.as_ref() == Some(*k),
                            action(Quality(download, Some(*i))),
                            cx,
                        ));
                    }
                    root = root.child(section(title)).child(choices);
                    if let Some(detail) = active.and_then(|a| a.3).and_then(|l| l.detail.as_ref()) {
                        root = root.child(caption(detail.clone()));
                    }
                }
            }
        }
        root
    }

    pub(super) fn extras(&self, mut root: Div, v: &InstalledMod, cx: &Context<Player>) -> Div {
        if !v.muted.is_empty() {
            root = root.child(section("不再提示"));
            for (i, key) in v.muted.iter().enumerate() {
                root = root.child(row().child(key.clone()).child(button(
                    "恢复提示",
                    false,
                    action(Restore(i)),
                    cx,
                )));
            }
        }
        root = root.child(section("其他"));
        if let Some(notice) = &v.update_notice {
            root = root.child(
                card()
                    .child("有可用更新")
                    .child(notice.log.clone())
                    .when_some(notice.url.as_ref(), |d, url| {
                        d.child(caption(url.clone())).child(row().child(button(
                            "更新",
                            true,
                            action(Notice),
                            cx,
                        )))
                    }),
            );
        }
        for (title, url, cmd) in [
            ("检查更新", &v.manifest.update_url, Update),
            ("模组主页", &v.manifest.homepage, Homepage),
        ] {
            if !url.is_empty() {
                root = root.child(setting_row(45, title, url).child(button(
                    "打开",
                    false,
                    action(cmd),
                    cx,
                )));
            }
        }
        let size = match self.detail.storage {
            Some(0) => "暂无数据".into(),
            Some(n) => format!("已使用 {n} 字节"),
            None => "尚未读取".into(),
        };
        root = root
            .child(
                setting_row(52, "保存的数据", &size)
                    .child(button("刷新", false, action(Reload), cx))
                    .when(self.detail.storage.is_some_and(|n| n > 0), |d| {
                        d.child(button("清空", false, action(Clear), cx))
                    }),
            )
            .child(
                row()
                    .flex_wrap()
                    .child(button("运行日志", self.logs, Mod(Logs), cx))
                    .child(button(
                        "入口源码",
                        self.detail.code.is_some(),
                        action(Code),
                        cx,
                    ))
                    .child(button("导出", false, action(Export), cx))
                    .when(!v.bundled, |d| {
                        d.child(button("卸载", false, Mod(Remove), cx))
                    }),
            );
        if let Some(code) = &self.detail.code {
            root = root.child(
                card()
                    .child(row().child(button("复制全部", false, action(CopyCode), cx)))
                    .child(
                        div()
                            .id("mod-code")
                            .max_h(px(320.))
                            .overflow_y_scroll()
                            .child(code.chars().take(32000).collect::<String>()),
                    )
                    .when(code.chars().nth(32000).is_some(), |d| {
                        d.child(caption("仅预览前 32000 字"))
                    }),
            );
        }
        if self.logs {
            let logs = self.service.as_ref().unwrap().logs(v.id());
            root =
                root.child(appear(
                    "mods-logs",
                    card()
                        .when(logs.is_empty(), |d| d.child(caption("暂无运行日志")))
                        .when(!logs.is_empty(), |d| {
                            d.child(
                                row()
                                    .child(button("复制日志", false, action(CopyLogs), cx))
                                    .child(button("清空日志", false, action(ClearLogs), cx)),
                            )
                        })
                        .children(logs.into_iter().rev().map(|l| {
                            caption(format!("#{}  {}  {}", l.sequence, l.level, l.message))
                        })),
                ));
        }
        root
    }
    pub(super) fn select(&mut self, id: &str) {
        self.selected = id.into();
        self.detail = Default::default();
        self.logs = false;
    }

    // Poll only the registry revision; settings and storage live on disk.
    pub(super) fn load_detail(&mut self, cx: &mut Context<Player>) {
        if self.busy
            || self.selected.is_empty()
            || self.pending.is_some()
            || self.auth.is_some()
            || self.editor.is_some()
            || self.question.is_some()
            || self.form.is_some()
        {
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let list = service.all();
        let Some(v) = list.iter().find(|v| v.id() == self.selected) else {
            return;
        };
        if self.detail.revision == Some(v.settings_revision) {
            return;
        }
        self.detail.revision = Some(v.settings_revision);
        let id = self.selected.clone();
        let has_settings = !v.manifest.settings.is_empty();
        self.work(
            async move {
                let values: Value = if has_settings {
                    let raw = service.settings(&id).await.map_err(|e| e.message)?;
                    serde_json::from_str(raw.get()).map_err(|e| e.to_string())?
                } else {
                    json!({})
                };
                let bytes = service.storage_size(&id).await;
                Ok((values, bytes))
            },
            |m, (values, bytes)| {
                m.detail.values = values;
                match bytes {
                    Ok(size) => m.detail.storage = Some(size),
                    Err(e) => m.error = e.message,
                }
            },
            cx,
        );
    }

    fn edit_local(&mut self, command: Command, spec: Value) {
        match native::PageForm::read(spec, false) {
            Ok(mut form) => {
                if matches!(command, Link | Update | Notice | PasteCode) {
                    form.active = Some(0);
                }
                self.question_id += 1;
                self.editor = Some((command, form));
                if matches!(command, PasteCode) {
                    self.dialog_field().multiline = true;
                }
            }
            Err(e) => self.error = e.message,
        }
    }

    pub(super) fn finish_editor(&mut self, yes: bool) -> Option<(Command, Value)> {
        let (command, form) = self.editor.take()?;
        yes.then(|| (command, form.answer()))
    }

    pub(super) fn ask_disable(&mut self) {
        self.ask(
            Disable,
            "全部停用",
            "停用所有模组？设置和数据会保留，可逐个重新启用。",
        )
    }

    pub(super) fn open_origin(&mut self, command: Command, text: String) {
        let title = if matches!(command, PasteCode) {
            "粘贴脚本"
        } else {
            "HTTPS 模组直链"
        };
        self.edit_local(command,json!({"title":title,"confirm":"预览","fields":[{"title":title,"type":"text","key":"value","default":text}]}))
    }

    pub(super) fn ask(&mut self, command: Command, title: &str, message: &str) {
        self.edit_local(
            command,
            json!({"title":title, "message":message, "confirm":title, "cancel":"取消"}),
        )
    }

    pub(super) fn submit(&mut self, command: Command, answer: Value, cx: &mut Context<Player>) {
        let Some(service) = self.service.clone().filter(|_| !self.busy) else {
            return;
        };
        let id = self.selected.clone();
        let value = &answer["value"];
        match command {
            Link | Update | Notice => {
                let expected = matches!(command, Update | Notice).then_some(id);
                self.inspect(
                    Origin::Link(value.as_str().unwrap_or_default().into(), expected),
                    cx,
                )
            }
            PasteCode => self.inspect(
                Origin::Bytes(value.as_str().unwrap_or_default().as_bytes().to_vec()),
                cx,
            ),
            Disable => self.work(
                async move {
                    service.disable_all().await;
                    Ok(())
                },
                |_, _| {},
                cx,
            ),
            Uninstall if service.find(&id).is_some_and(|m| !m.bundled) => self.work(
                async move { service.uninstall(&id).await.map_err(|e| e.message) },
                |m, ()| m.select(""),
                cx,
            ),
            Clear => self.work(
                async move { service.clear_storage(&id).await.map_err(|e| e.message) },
                |m, ()| m.detail.revision = None,
                cx,
            ),
            Setting(i, _) => {
                let Some(v) = service.find(&id) else { return };
                let Some(s) = v.manifest.settings.get(i) else {
                    return;
                };
                if s.kind == Kind::Text && value.as_str().is_none_or(|t| t.chars().count() > 2000) {
                    self.error = "文本最多 2000 字".into();
                    return;
                }
                if self.detail.values[&s.key] == *value {
                    return;
                }
                let key = s.key.clone();
                let data = if s.kind == Kind::Slider {
                    let n = value.as_f64().unwrap_or(s.min);
                    let digits = if s.step > 0. {
                        let decimals =
                            |x: f64| x.to_string().split_once('.').map_or(0, |(_, d)| d.len());
                        decimals(s.min).max(decimals(s.step)).min(12)
                    } else {
                        (4.0 - (s.max - s.min).log10().floor()).clamp(0., 12.) as usize
                    };
                    let rounded = format!("{n:.digits$}").parse::<f64>().unwrap_or(n);
                    neri_mod::json::json(&rounded.clamp(s.min, s.max))
                } else {
                    neri_mod::json::json(value)
                };
                self.work(
                    async move {
                        service
                            .set_setting(&id, &key, data)
                            .await
                            .map_err(|e| e.message)
                    },
                    |m, ()| m.detail.revision = None,
                    cx,
                );
            }
            _ => {}
        }
    }

    pub(super) fn command(
        &mut self,
        command: Command,
        service: Arc<Mods>,
        current: Option<InstalledMod>,
        cx: &mut Context<Player>,
    ) {
        let id = self.selected.clone();
        match command {
            Docs => cx.open_url(DOCS),
            Files => self.detail.files = !self.detail.files,
            Link | Update | Notice | PasteCode => {
                let text = match command {
                    Update => current.map(|v| v.manifest.update_url),
                    Notice => current.and_then(|v| v.update_notice?.url),
                    PasteCode => cx.read_from_clipboard().and_then(|c| c.text()),
                    _ => None,
                }
                .unwrap_or_default();
                if matches!(command, PasteCode) && text.len() > 1024 * 1024 {
                    self.error = "剪贴板内容过大，请从文件安装".into();
                    return;
                }
                self.open_origin(command, text)
            }
            _ => {
                let Some(v) = current else { return };
                match command {
                    Reload => self.detail.revision = None,
                    Sync(key) => service.set_synced(&id, key, !v.synced.contains(key)),
                    HomeOwner(None) => service.choose_home(None),
                    HomeOwner(Some(i)) => {
                        if let Some(owner) = self.installed().get(i).filter(|m| wants_home(m)) {
                            service.choose_home(Some(owner.id()))
                        }
                    }
                    Clear => self.ask(
                        Clear,
                        "清空数据",
                        &format!("清空「{}」保存的数据？此操作无法撤销。", v.manifest.name),
                    ),
                    ClearLogs => service.clear_logs(&id),
                    CopyLogs => cx.write_to_clipboard(ClipboardItem::new_string(
                        service
                            .logs(&id)
                            .iter()
                            .map(|l| format!("{}  {}  {}", l.at, l.level, l.message))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )),
                    Code if self.detail.code.is_some() => self.detail.code = None,
                    Code => self.work(
                        async move { service.source(&id).await.map_err(|e| e.message) },
                        |m, code| m.detail.code = Some(code),
                        cx,
                    ),
                    CopyCode => {
                        if let Some(code) = &self.detail.code {
                            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()))
                        }
                    }
                    Export => self.export_package(service, id, cx),
                    Homepage => match web_url(&v.manifest.homepage) {
                        Ok(url) => cx.open_url(url.as_str()),
                        Err(e) => self.error = e,
                    },
                    Lx if id == LX_HOST => service.set_lx_mode(if v.lx_mode == LxMode::Always {
                        LxMode::Fallback
                    } else {
                        LxMode::Always
                    }),
                    Restore(i) => {
                        if let Some(key) = v.muted.iter().nth(i) {
                            service.ask_again(&id, key)
                        }
                    }
                    Quality(download, index) => {
                        if let Some(src) = v.contributions.source {
                            service.set_quality(
                                &id,
                                download,
                                index.and_then(|i| src.qualities.get(i).cloned()),
                            )
                        }
                    }
                    Setting(i, index) => {
                        let Some(s) = v.manifest.settings.get(i) else {
                            return;
                        };
                        let value = &self.detail.values[&s.key];
                        match s.kind {
                            Kind::Button if v.running() => {
                                let key = s.key.clone();
                                self.work(
                                    async move {
                                        service
                                            .press_setting(&id, &key)
                                            .await
                                            .map_err(|e| e.message)
                                    },
                                    |m, ()| m.detail.revision = None,
                                    cx,
                                )
                            }
                            Kind::Button => (),
                            Kind::Switch => {
                                self.submit(command, json!({"value":value != true}), cx)
                            }
                            Kind::Select if index.is_some() => {
                                if let Some(o) = s.options.get(index.unwrap()) {
                                    self.submit(command, json!({"value":o.value}), cx)
                                }
                            }
                            _ => {
                                let mut field = json!(s);
                                field["key"] = json!("value");
                                field["default"] = value.clone();
                                self.edit_local(
                                    command,
                                    json!({"title":"模组设置","confirm":"保存","fields":[field]}),
                                );
                                if s.kind == Kind::Text
                                    && let Some((_, f)) = &mut self.editor
                                {
                                    f.active = Some(0)
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn export_package(&mut self, service: Arc<Mods>, id: String, cx: &mut Context<Player>) {
        self.busy = true;
        let task = runtime().spawn(async move { service.export(&id).await });
        cx.spawn(async move |this, cx| {
            let result: Result<(), String> = async {
                let (name, bytes) = task
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.message)?;
                let name = name.replace(['/', '\\', ':'], "_");
                let dialog = this
                    .update(cx, |_, cx| {
                        cx.prompt_for_new_path(std::path::Path::new("."), Some(&name))
                    })
                    .map_err(|e| e.to_string())?;
                if let Some(path) = dialog
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?
                {
                    runtime()
                        .spawn_blocking(move || std::fs::write(path, bytes))
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            }
            .await;
            let _ = this.update(cx, |p, cx| {
                let m = &mut p.shell.as_mut().unwrap().mods;
                m.busy = false;
                if let Err(e) = result {
                    m.error = e
                }
                cx.notify()
            });
        })
        .detach()
    }
}
