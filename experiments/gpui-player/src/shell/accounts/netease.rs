// Included by shell/cloud.rs so the account view never needs access to the jar.
const COOKIE_PENDING: &str = "正在验证网易云登录…";
const COOKIE_ERROR: &str = "Cookie 无效或验证失败，请重新复制后重试";

impl Cloud {
    pub(super) fn account_status(&self) -> crate::shell::accounts::Status<'_> {
        let busy = self.qr.is_some()
            || matches!(self.message.as_str(), "正在生成二维码…" | COOKIE_PENDING);
        let message = if busy
            || matches!(
                self.message.as_str(),
                COOKIE_ERROR | "二维码超时" | "二维码已过期，请重新扫码" | "无法生成二维码"
            )
            || (self.message == ERROR && self.section.is_none())
        {
            &self.message
        } else {
            &self.notice
        };
        crate::shell::accounts::Status {
            epoch: self.epoch,
            name: self.account.as_ref().map(|(_, name)| name.as_str()),
            busy,
            message,
            image: self.qr.clone(),
        }
    }

    pub(super) fn login_from_clipboard(&mut self, cx: &mut Context<Player>) {
        use neri_platform::auth::cookie_jar::{
            cookie_name_allowed, inject_cookies, parse_raw_cookie_text,
        };
        if self.signed_in() || self.account_status().busy {
            return;
        }
        let mut entries = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|raw| raw.len() <= 65536)
            .map(|raw| parse_raw_cookie_text(&raw, "netease"))
            .unwrap_or_default();
        entries.retain(|entry| cookie_name_allowed(&entry.name, "netease"));
        if !entries.iter().any(|entry| entry.name == "MUSIC_U") {
            self.message = COOKIE_ERROR.into();
            cx.notify();
            return;
        }
        let jar = Arc::new(reqwest::cookie::Jar::default());
        inject_cookies(&jar, &entries);
        self.epoch += 1;
        let epoch = self.epoch;
        self.message = COOKIE_PENDING.into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let api = with_jar(jar.clone())?;
                    let data = runtime()?.block_on(saved::profile(&api, None))?;
                    Ok::<_, String>((jar, api, data))
                })
                .await;
            let _ = this.update(cx, |player, cx| {
                let Some(shell) = player.shell.as_mut() else {
                    return;
                };
                let c = &mut shell.cloud;
                if c.epoch != epoch || c.signed_in() || c.message != COOKIE_PENDING {
                    return;
                }
                if let Ok((jar, api, (uid, name, lists, liked))) = result {
                    c.logout();
                    c.jar = Some(jar);
                    c.session = Some(api);
                    c.account = Some((uid, name));
                    c.set_playlists(lists, cx);
                    c.liked = liked;
                    c.request_hearts();
                    if shell.state.remember && !shell.smoke {
                        c.persist();
                    }
                    shell.home.reset();
                    shell.history = Default::default();
                    shell.cancel_open();
                    player.refresh();
                } else {
                    c.message = COOKIE_ERROR.into();
                }
                cx.notify();
            });
        })
        .detach();
    }
}
