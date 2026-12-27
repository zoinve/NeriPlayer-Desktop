use super::*;
use neri_mod::{QrState, WebLogin};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::Instant,
};

pub(super) struct Scan {
    id: String,
    image: Arc<RenderImage>,
    ticket: Json,
    hint: String,
    pub(super) state: QrState,
    due: Instant,
}
fn allowed(service: &Mods, id: &str) -> bool {
    service.find(id).is_some_and(|m| {
        m.running() && m.is_granted(Permission::Account) && m.is_granted(Permission::Source)
    })
}
impl Scan {
    pub(super) fn view(&self, cx: &mut Context<Player>) -> Div {
        let expired = self.state == QrState::Expired;
        let label = match self.state {
            QrState::Scanned => "已扫码，请在手机上确认",
            QrState::Expired => "二维码已过期",
            _ if !self.hint.is_empty() => &self.hint,
            _ => "请使用手机扫码登录",
        };
        column()
            .gap_3()
            .items_center()
            .p_4()
            .child("扫码登录")
            .child(
                img(self.image.clone())
                    .size(px(210.))
                    .when(expired, |v| v.opacity(0.25)),
            )
            .child(label.to_string())
            .child(
                row()
                    .child(button("取消", false, Mod(Dismiss), cx))
                    .child(button("刷新二维码", true, Mod(Scan), cx)),
            )
    }
}
impl Panel {
    pub(super) fn scan(&mut self, service: Arc<Mods>, id: String, cx: &mut Context<Player>) {
        self.work(
            async move {
                if !allowed(&service, &id) {
                    return Err("账号未授权".into());
                }
                let qr = service.start_qr(&id).await.map_err(|_| "二维码获取失败")?;
                Ok(Scan {
                    id,
                    image: cloud::qr_image(&qr.text)?,
                    ticket: qr.ticket,
                    hint: qr.hint,
                    state: QrState::Waiting,
                    due: Instant::now() + Duration::from_secs(1),
                })
            },
            |m, q| m.auth = Some(q),
            cx,
        )
    }
    pub(super) fn poll_code(&mut self, cx: &mut Context<Player>) {
        let Some(q) = &mut self.auth else { return };
        if self.busy || q.state == QrState::Expired || q.due > Instant::now() {
            return;
        }
        let service = self.service.clone().unwrap();
        let id = q.id.clone();
        let ticket = q.ticket.clone();
        q.state = QrState::Expired;
        self.work(
            async move {
                if !allowed(&service, &id) {
                    return Err("账号权限已撤销".into());
                }
                service.check_qr(&id, &ticket).await.map_err(|e| {
                    if std::env::var_os("NERI_MOD_CAPTURE").is_some()
                        && id == "org.neriplayer.native-demo"
                    {
                        for tag in ["queue", "order", "add", "ticket"] {
                            if e.message.contains(tag) {
                                return format!("fixture: {tag}");
                            }
                        }
                    }
                    "扫码检查失败，请刷新二维码".into()
                })
            },
            |m, state| {
                if state == QrState::Done {
                    m.auth = None
                } else if let Some(q) = &mut m.auth {
                    q.state = state;
                    q.due = Instant::now() + Duration::from_millis(1500)
                }
            },
            cx,
        )
    }
    pub(super) fn web(
        &mut self,
        service: Arc<Mods>,
        id: String,
        smoke: bool,
        cx: &mut Context<Player>,
    ) {
        self.work(
            async move {
                let check = || {
                    allowed(&service, &id)
                        && service
                            .find(&id)
                            .is_some_and(|m| m.is_granted(Permission::Network))
                };
                if !check() {
                    return Err("登录或网络权限不足".into());
                }
                let page = service.web_login(&id).ok_or("未授权的登录网址")?;
                let session = tokio::task::spawn_blocking(move || browser(page, smoke))
                    .await
                    .map_err(|_| "登录窗口异常")?
                    .map_err(|_| "无法打开登录窗口，请检查 Python GI 和 WebKit2 4.1")?;
                if let Some((cookies, url, ua)) = session {
                    if !check() {
                        return Err("登录权限已撤销".into());
                    }
                    service
                        .finish_web(&id, &cookies, &url, &ua)
                        .await
                        .map_err(|_| "网页登录失败")?;
                }
                Ok(())
            },
            |_, _| {},
            cx,
        )
    }
}
type Answer = (BTreeMap<String, String>, String, String);
// Only the ephemeral view can access cookies. Rust chooses the exact addresses
// before WebKit reads them; third-party sign-in redirects are not cookie grants.
fn browser(page: WebLogin, smoke: bool) -> std::io::Result<Option<Answer>> {
    let mut child = Command::new("/usr/bin/python3")
        .args(["-I", "-c", include_str!("web.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| {
        let mut out = child.stdin.take().unwrap();
        let cert = if smoke && page.url.host_str() == Some("127.0.0.1") {
            std::env::var("NERI_WEB_CERT").ok()
        } else {
            None
        };
        writeln!(out, "{}", json!([page.url.as_str(), page.by_hand(), cert]))?;
        let mut visited = vec![];
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            let msg: Value = serde_json::from_str(&line?)?;
            let uri = msg["uri"].as_str().unwrap_or_default();
            let url = reqwest::Url::parse(uri).ok().filter(|u| page.may_open(u));
            match msg["op"].as_str() {
                Some("allow") => writeln!(out, "{}", url.is_some())?,
                Some("sites") => {
                    if let Some(u) = url
                        && visited.len() < 64
                        && !visited.contains(&u)
                    {
                        visited.push(u)
                    }
                    let sites = page.cookie_addresses(&visited);
                    writeln!(
                        out,
                        "{}",
                        json!(
                            sites
                                .iter()
                                .filter(|u| page.may_open(u))
                                .map(|u| u.as_str())
                                .collect::<Vec<_>>()
                        )
                    )?
                }
                Some("check") => {
                    let cookies: BTreeMap<String, String> =
                        serde_json::from_value(msg["cookies"].clone())?;
                    let ok = page.is_done(&cookies)
                        || (page.by_hand() && msg["manual"] == true && !cookies.is_empty());
                    if ok && let Some(u) = url {
                        let safe = if u.host_str() == page.url.host_str() {
                            uri
                        } else {
                            page.url.as_str()
                        };
                        return Ok(Some((cookies, safe.into(), text(&msg, &["ua"]))));
                    }
                    writeln!(out, "false")?
                }
                Some("cancel") => return Ok(None),
                _ => break,
            }
        }
        Err(std::io::Error::other("login window closed"))
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}
