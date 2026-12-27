use super::*;
use neri_common::security;
use neri_platform::auth::{
    cookie_jar::{inject_cookies, sync_auth_from_jar},
    state::{AuthState, NeteaseAuth},
};
use reqwest::cookie::Jar;

const KEY: &str = "gpui-netease-v1";
const INVALID: &str = "无法恢复网易云登录，请重新扫码";

fn snapshot(jar: &Arc<Jar>, uid: u64) -> Option<String> {
    let mut auth = AuthState {
        netease: Some(NeteaseAuth {
            user_id: Some(uid),
            nickname: None,
            avatar_url: None,
            cookies: vec![],
        }),
        ..Default::default()
    };
    sync_auth_from_jar(jar, &mut auth);
    let login = auth.netease?;
    if !login.has_login() {
        return None;
    }
    serde_json::to_string(&login).ok()
}
fn decode(raw: &str) -> Option<(Arc<Jar>, u64)> {
    let auth: NeteaseAuth = serde_json::from_str(raw).ok()?;
    if !auth.has_login() {
        return None;
    }
    let jar = Arc::new(Jar::default());
    inject_cookies(&jar, &auth.cookies);
    Some((jar, auth.user_id.filter(|id| *id > 0)?))
}
pub(super) async fn profile(
    api: &NeteaseClient,
    expected: Option<u64>,
) -> Result<(u64, String, Vec<manage::Playlist>, Option<HashSet<u64>>), String> {
    let data = api.get_user_account().await.map_err(|_| ERROR)?;
    let uid = number(&data["profile"]["userId"])
        .filter(|id| *id > 0 && expected.is_none_or(|old| old == *id))
        .ok_or(INVALID)?;
    let name = data["profile"]["nickname"]
        .as_str()
        .unwrap_or("网易云用户")
        .to_owned();
    let data = api.get_user_playlists(uid).await.map_err(|_| ERROR)?;
    let lists = manage::parse_lists(&data, uid)?;
    let liked = api
        .get_liked_song_ids(uid)
        .await
        .ok()
        .and_then(|v| hearts::snapshot(&v));
    Ok((uid, name, lists, liked))
}
impl Cloud {
    pub(in crate::shell) fn persist(&mut self) {
        let (Some(jar), Some((uid, _))) = (&self.jar, &self.account) else {
            return;
        };
        if cfg!(debug_assertions)
            || !snapshot(jar, *uid).is_some_and(|raw| security::set_secret(KEY, &raw))
        {
            self.notice = "未能保存登录，仅当前会话有效".into();
        }
    }
    pub(in crate::shell) fn forget(&mut self) -> bool {
        let success = cfg!(debug_assertions) || security::delete_secret(KEY);
        if !success {
            self.notice = "清除本机登录失败，请重试".into();
        }
        success
    }
    pub(in crate::shell) fn restore(&mut self, cx: &mut Context<Player>) {
        if cfg!(debug_assertions) {
            return;
        }
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let Some(raw) = security::get_secret(KEY).map_err(|_| INVALID)? else {
                        return Ok::<_, String>(None);
                    };
                    let (jar, uid) = decode(&raw).ok_or(INVALID)?;
                    let api = with_jar(jar.clone())?;
                    let data = runtime()?.block_on(profile(&api, Some(uid)))?;
                    Ok(Some((jar, api, data)))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                let c = &mut s.cloud;
                if c.epoch != epoch || !s.state.remember {
                    return;
                }
                match result {
                    Ok(Some((jar, api, (uid, name, lists, liked)))) => {
                        c.epoch += 1;
                        // A cold-start queue may have resumed before login finished.
                        if let Some(h) = p.audio.as_mut().and_then(|a| a.queue.heartbeat.as_mut())
                            && h.epoch == epoch
                        {
                            h.epoch = c.epoch;
                        }
                        c.request += 1;
                        c.jar = Some(jar);
                        c.session = Some(api);
                        c.account = Some((uid, name));
                        c.set_playlists(lists, cx);
                        c.liked = liked;
                        c.request_hearts();
                        c.persist();
                        if let Some(section) = c.section {
                            c.load(section, cx);
                        }
                    }
                    Ok(None) => return,
                    Err(e) => c.notice = e,
                }
                cx.notify();
            });
        })
        .detach()
    }
}
pub(super) fn check() {
    let jar = Arc::new(Jar::default());
    let url = "https://music.163.com/".parse().unwrap();
    jar.add_cookie_str("unrelated=ignored; Path=/", &url);
    assert!(snapshot(&jar, 42).is_none());
    jar.add_cookie_str("MUSIC_U=fixture; Path=/", &url);
    let raw = snapshot(&jar, 42).unwrap();
    assert!(!raw.contains("unrelated"));
    let (fresh, uid) = decode(&raw).unwrap();
    assert_eq!(uid, 42);
    assert!(snapshot(&fresh, uid).is_some());
    assert!(decode("{}").is_none());
    println!("PASS native login: isolated jar roundtrip, allowlist, missing and malformed state");
}
