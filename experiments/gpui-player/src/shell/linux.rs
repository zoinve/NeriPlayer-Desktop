use super::*;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use ksni::TrayMethods;

pub(super) struct Trigger {
    pub id: &'static str,
    pub label: &'static str,
    pub token: String,
    pub key: String,
}
const TRAY: [(&str, &str); 5] = [
    ("toggle", "播放 / 暂停"),
    ("previous", "上一首"),
    ("next", "下一首"),
    ("up", "增大音量"),
    ("down", "减小音量"),
];
type Events = async_channel::Sender<&'static str>;
struct Tray(Events, usize);
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "NeriPlayer".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut data = super::appearance::icon_pixels(self.1, 64).into_raw();
        for px in data.chunks_exact_mut(4) {
            px.rotate_right(1)
        }
        vec![ksni::Icon {
            width: 64,
            height: 64,
            data,
        }]
    }
    fn title(&self) -> String {
        "NeriPlayer".into()
    }
    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.0.try_send("show");
    }
    fn secondary_activate(&mut self, _: i32, _: i32) {
        let _ = self.0.try_send("toggle");
    }
    fn scroll(&mut self, d: i32, _: ksni::Orientation) {
        let _ = self.0.try_send(if d > 0 { "up" } else { "down" });
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        [
            ("show", "显示主窗口"),
            ("mini", "迷你播放器"),
            ("lyrics", "桌面歌词"),
        ]
        .into_iter()
        .chain(TRAY)
        .chain([("quit", "退出")])
        .map(|(id, label)| {
            ksni::menu::StandardItem {
                label: label.into(),
                activate: Box::new(move |tray: &mut Self| {
                    let _ = tray.0.try_send(id);
                }),
                ..Default::default()
            }
            .into()
        })
        .collect()
    }
}
async fn listen(
    events: async_channel::Sender<(u64, &'static str)>,
    generation: u64,
    bindings: Vec<Trigger>,
    bind: bool,
    stop: async_channel::Receiver<()>,
) -> Result<(), ashpd::Error> {
    // The registry must be the first portal call. GPUI already uses ashpd's
    // shared connection for desktop preferences before the first window opens.
    let bus = ashpd::zbus::Connection::session().await?;
    let mut registered = true;
    if !ashpd::is_sandboxed() {
        let options = std::collections::HashMap::<String, ashpd::zvariant::OwnedValue>::new();
        if let Err(err) = bus
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.host.portal.Registry"),
                "Register",
                &("io.neriplayer.Native", options),
            )
            .await
        {
            eprintln!("Portal registry: {err}");
            registered = false;
        }
    }
    let portal = GlobalShortcuts::with_connection(bus).await?;
    let session = match portal.create_session(Default::default()).await {
        Err(_) if !registered => {
            let _ = events.try_send((generation, "unregistered"));
            return Ok(());
        }
        result => result?,
    };
    let path = serde_json::to_value(&session).unwrap_or_default();
    let mut signals = portal.receive_activated().await?;
    let result = async {
        let existing = portal
            .list_shortcuts(&session, Default::default())
            .await?
            .response()?;
        let mut approved: HashSet<String> = existing
            .shortcuts()
            .iter()
            .map(|k| k.id().to_owned())
            .collect();
        if bind {
            let keys: Vec<_> = bindings
                .iter()
                .map(|b| {
                    NewShortcut::new(b.token.as_str(), b.label).preferred_trigger(b.key.as_str())
                })
                .collect();
            approved = portal
                .bind_shortcuts(&session, &keys, None, Default::default())
                .await?
                .response()?
                .shortcuts()
                .iter()
                .map(|k| k.id().to_owned())
                .collect();
        }
        let count = bindings
            .iter()
            .filter(|b| approved.contains(&b.token))
            .count();
        let _ = events.try_send((
            generation,
            if count == bindings.len() {
                "ready"
            } else if count > 0 {
                "partial"
            } else {
                "unbound"
            },
        ));
        while let Some(event) = signals.next().await {
            if path.as_str() != Some(event.session_handle().as_str()) {
                continue;
            }
            if let Some(b) = bindings.iter().find(|k| k.token == event.shortcut_id()) {
                let _ = events.try_send((generation, b.id));
            }
        }
        Ok(())
    };
    let status = tokio::select! {r=result=>r,_=stop.recv()=>Ok(())};
    let _ = session.close().await;
    status
}
pub(super) struct Integration {
    pub(super) icons: async_channel::Sender<usize>,
    commands: async_channel::Sender<(u64, Vec<Trigger>, bool)>,
    generation: u64,
    pub(super) label: &'static str,
}
impl Integration {
    pub(super) fn start(
        win: &Window,
        cx: &mut Context<Player>,
        enabled: bool,
        bindings: Vec<Trigger>,
        icon: usize,
    ) -> Self {
        let (events, rx) = async_channel::unbounded();
        let (signals, global) = async_channel::unbounded();
        let (commands, requests) = async_channel::unbounded();
        let (icons, changes) = async_channel::unbounded();
        let handle = win.window_handle();
        let bindings_empty = bindings.is_empty();
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let tray = Tray(events.clone(), icon).spawn().await.ok();
                let mut request = (0, if enabled { bindings } else { vec![] }, false);
                loop {
                    let (generation, keys, bind) = request;
                    let (stop, close) = async_channel::bounded(1);
                    let listener = (!keys.is_empty()).then(|| {
                        let tx = signals.clone();
                        tokio::spawn(async move {
                            if let Err(e) = listen(tx.clone(), generation, keys, bind, close).await
                            {
                                eprintln!("GlobalShortcuts: {e}");
                                let _ = tx.try_send((generation, "failed"));
                            }
                        })
                    });
                    let next = loop {
                        tokio::select! {
                            next=requests.recv()=>break next,
                            change=changes.recv()=>{
                                let Ok(index)=change else{break requests.recv().await};
                                if let Some(t)=&tray{
                                    let _=t.update(move |v|v.1=index).await;
                                }
                            }
                        }
                    };
                    drop(stop);
                    if let Some(task) = listener {
                        let _ = task.await;
                    }
                    let Ok(next) = next else { break };
                    request = next;
                }
                if let Some(tray) = tray {
                    tray.shutdown().await;
                }
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok((generation, id)) = global.recv().await {
                let Ok(show) = this.update(cx, |p, cx| {
                    let s = p.shell.as_mut().unwrap();
                    if !s.state.shortcuts || s.desktop.generation != generation {
                        return false;
                    }
                    s.desktop.label = match id {
                        "ready" => "已绑定",
                        "partial" => "部分已绑定",
                        "unbound" => "待授权",
                        "failed" => "不可用或已取消",
                        "unregistered" => "未注册桌面应用",
                        "show_window" => return s.recorder.target.is_none(),
                        _ => {
                            p.run_shortcut(id, cx);
                            return false;
                        }
                    };
                    if s.smoke {
                        println!("Portal: {id}")
                    }
                    cx.notify();
                    false
                }) else {
                    break;
                };
                if show {
                    let _ = handle.update(cx, |_, win, cx| {
                        cx.activate(true);
                        win.activate_window()
                    });
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            while let Ok(id) = rx.recv().await {
                if id == "show" {
                    let _ = handle.update(cx, |_, win, cx| {
                        cx.activate(true);
                        win.activate_window()
                    });
                    continue;
                }
                if this
                    .update(cx, |p, cx| {
                        let action = match id {
                            "quit" => {
                                p.checkpoint(true);
                                cx.quit();
                                return;
                            }
                            "toggle" => Action::Toggle,
                            "next" | "previous" => Action::Next(id == "next"),
                            "up" | "down" => Action::Volume(if id == "up" { 5 } else { -5 }),
                            "lyrics" | "mini" => Action::Panel(id == "lyrics"),
                            _ => return,
                        };
                        p.act(action, cx)
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            icons,
            commands,
            generation: 0,
            label: if !enabled {
                "已关闭"
            } else if bindings_empty {
                "未设置键盘组合"
            } else {
                "检查中"
            },
        }
    }
    pub(super) fn configure(&mut self, on: bool, keys: Vec<Trigger>, bind: bool) {
        self.generation += 1;
        self.label = if on && keys.is_empty() {
            "未设置键盘组合"
        } else if on {
            "等待系统确认"
        } else {
            "已关闭"
        };
        let _ = self
            .commands
            .try_send((self.generation, if on { keys } else { vec![] }, bind));
    }
}
