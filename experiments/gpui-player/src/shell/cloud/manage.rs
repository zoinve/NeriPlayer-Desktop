use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::shell) enum Change {
    Pick(u64),
    Cancel,
    Name(Option<u64>),
    Delete(u64),
    Add(u64, u64),
    Remove(u64, u64),
    Subscribe(u64, bool),
    Refresh,
}
use Change::*;

pub(super) struct Playlist {
    cover: String,
    pub(super) id: u64,
    pub(super) name: String,
    editable: bool,
    subscribed: bool,
}
pub(super) fn parse_lists(v: &Value, uid: u64) -> Result<Vec<Playlist>, String> {
    Ok(v["playlist"]
        .as_array()
        .ok_or(ERROR)?
        .iter()
        .filter_map(|v| {
            let owner = number(&v["creator"]["userId"]).or_else(|| number(&v["userId"]));
            let subscribed = v["subscribed"].as_bool() == Some(true) && owner != Some(uid);
            Some(Playlist {
                cover: v["coverImgUrl"].as_str().unwrap_or_default().into(),
                id: number(&v["id"])?,
                name: v["name"].as_str()?.to_owned(),
                editable: owner == Some(uid) && number(&v["specialType"]) == Some(0),
                subscribed,
            })
        })
        .collect())
}
impl Cloud {
    pub(in crate::shell) fn home_fixture(&mut self) {
        self.lists=parse_lists(&serde_json::json!({"playlist":[{"id":23,"name":"我的喜欢","userId":1},{"id":24,"name":"旅行 • 清晨","userId":1}]}),1).unwrap();
    }
    pub(in crate::shell) fn home_lists(&self) -> impl Iterator<Item = (u64, &str, &str)> {
        self.lists
            .iter()
            .map(|p| (p.id, p.name.as_str(), p.cover.as_str()))
    }
    pub(in crate::shell) fn list_name(&self, id: u64) -> String {
        self.lists
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.name.clone())
            .unwrap_or_default()
    }
    fn allowed(&self, op: Change) -> bool {
        let find = |id| self.lists.iter().find(|l| l.id == id);
        let editable = |id| find(id).is_some_and(|l| l.editable);
        let here = |id| self.section == Some(Section::Playlist(id));
        let song = |id| self.rows.iter().any(|r| r.target.is_none() && r.id == id);
        match op {
            Delete(id) | Name(Some(id)) => here(id) && editable(id),
            Pick(s) => song(s),
            Add(id, s) => editable(id) && song(s) && !here(id),
            Remove(id, s) => here(id) && editable(id) && song(s),
            Subscribe(id, true) => here(id) && find(id).is_none(),
            Subscribe(id, false) => here(id) && find(id).is_some_and(|l| l.subscribed),
            _ => true,
        }
    }
    pub(in crate::shell) fn manage(&mut self, op: Change, name: String, cx: &mut Context<Player>) {
        let (Some(api), Some((uid, _))) = (self.session.clone(), &self.account) else {
            return;
        };
        if self.writing || !self.allowed(op) {
            return;
        }
        self.notice.clear();
        match op {
            Cancel => {
                self.pending = None;
                return;
            }
            Pick(_) => {
                self.pending = Some(op);
                return;
            }
            Delete(_) | Remove(..) | Subscribe(_, false) if self.pending != Some(op) => {
                self.pending = Some(op);
                return;
            }
            Name(_) if name.trim().is_empty() || name.chars().count() > 40 => {
                self.notice = "请输入 1 到 40 个字符".into();
                return;
            }
            _ => {}
        }
        self.pending = None;
        self.writing = true;
        let (uid, epoch, request) = (*uid, self.epoch, self.request);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    runtime()?.block_on(async {
                        let result = match op {
                            Name(None) => api.create_cloud_playlist(&name).await,
                            Name(Some(id)) => api.rename_cloud_playlist(id, &name).await,
                            Delete(id) => api.delete_cloud_playlist(id).await,
                            Add(id, s) => api.add_songs_to_playlist(id, &[s]).await,
                            Remove(id, s) => api.remove_songs_from_playlist(id, &[s]).await,
                            Subscribe(id, true) => api.subscribe_playlist(id).await,
                            Subscribe(id, false) => api.unsubscribe_playlist(id).await,
                            Refresh => Ok(Value::Null),
                            _ => unreachable!(),
                        };
                        result.map_err(|_| "操作失败，请检查歌单权限及登录状态")?;
                        let lists = api
                            .get_user_playlists(uid)
                            .await
                            .ok()
                            .and_then(|v| parse_lists(&v, uid).ok());
                        Ok::<_, String>(lists)
                    })
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let c = &mut p.shell.as_mut().unwrap().cloud;
                if c.epoch != epoch {
                    return;
                }
                c.writing = false;
                match result {
                    Err(e) => c.notice = e,
                    Ok(lists) => {
                        let synced = lists.is_some();
                        if let Some(lists) = lists {
                            c.lists = lists
                        }
                        if let Delete(id) = op {
                            c.back
                                .retain(|(section, _, _)| *section != Section::Playlist(id));
                            if c.section == Some(Section::Playlist(id)) {
                                c.section = None;
                                c.request += 1;
                                c.rows.clear();
                                c.message.clear();
                            }
                        }
                        if c.request == request
                            && let Remove(id, _) = op
                        {
                            c.page(Section::Playlist(id), 0, cx);
                        }
                        c.notice = if synced {
                            "歌单已更新"
                        } else {
                            "侧栏刷新失败，请点击刷新歌单"
                        }
                        .into();
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
    pub(super) fn management(&self, cx: &mut Context<Player>) -> Div {
        let mut bar = row().flex_wrap();
        if self.writing {
            return bar.child("正在更新歌单…");
        }
        if let Some(op) = self.pending {
            bar = bar.child(button("取消", false, Action::Manage(Cancel), cx));
            if let Pick(song) = op {
                bar = bar.child(button("打开网页", false, Action::OpenSong(song), cx));
                if let Some(Section::Playlist(id)) = self.section
                    && self.allowed(Remove(id, song))
                {
                    bar = bar.child(button(
                        "从歌单移除",
                        false,
                        Action::Manage(Remove(id, song)),
                        cx,
                    ))
                }
                return bar.child("添加到").child(
                    row()
                        .id("cloud-target")
                        .overflow_x_scroll()
                        .flex_1()
                        .children(
                            self.lists
                                .iter()
                                .filter(|l| {
                                    l.editable && self.section != Some(Section::Playlist(l.id))
                                })
                                .map(|l| {
                                    button(
                                        l.name.clone(),
                                        false,
                                        Action::Manage(Add(l.id, song)),
                                        cx,
                                    )
                                    .flex_none()
                                }),
                        ),
                );
            }
            let prompt = match op {
                Delete(id) => format!("确认删除云歌单「{}」", self.list_name(id)),
                Subscribe(id, false) => format!("确认取消收藏「{}」", self.list_name(id)),
                Remove(_, s) => format!(
                    "确认从歌单移除「{}」",
                    self.rows.iter().find(|r| r.id == s).map_or("", |r| &r.name)
                ),
                _ => return bar,
            };
            return bar.child(button(prompt, true, Action::Manage(op), cx));
        }
        let edit = |id| Action::Edit(input::Kind::OnlineList(id));
        bar = bar
            .child(button("新建云歌单", false, edit(None), cx))
            .child(button("刷新歌单", false, Action::Manage(Refresh), cx));
        if let Some(Section::Playlist(id)) = self.section {
            bar = bar.child(div().truncate().child(self.list_name(id)));
            if self.allowed(Name(Some(id))) {
                bar = bar
                    .child(button("重命名", false, edit(Some(id)), cx))
                    .child(button("删除歌单", false, Action::Manage(Delete(id)), cx));
            }
            for (target, label) in [(true, "收藏歌单"), (false, "取消收藏")] {
                let op = Subscribe(id, target);
                if self.allowed(op) {
                    bar = bar.child(button(label, false, Action::Manage(op), cx))
                }
            }
        }
        bar.child(self.notice.clone())
    }
    pub(super) fn verify_management(&mut self) {
        self.lists = parse_lists(
            &serde_json::json!({"playlist":[
                {"id":1,"name":"liked","userId":7,"specialType":5},
                {"id":"2","name":"mine","creator":{"userId":7},"specialType":0},
                {"id":3,"name":"saved","userId":8,"specialType":0,"subscribed":true}
            ]}),
            7,
        )
        .unwrap();
        self.fixture();
        self.section = Some(Section::Playlist(1));
        assert!(
            !self.allowed(Delete(1)) && !self.allowed(Remove(1, 42)) && self.allowed(Add(2, 42))
        );
        self.section = Some(Section::Playlist(2));
        assert!(
            self.allowed(Remove(2, 42)) && self.allowed(Name(Some(2))) && !self.allowed(Add(2, 42))
        );
        self.section = Some(Section::Playlist(3));
        assert!(
            self.allowed(Subscribe(3, false))
                && !self.allowed(Delete(3))
                && !self.allowed(Remove(2, 42))
        );
        self.pending = Some(Delete(2));
        self.logout();
        assert!(self.pending.is_none() && self.lists.is_empty());
        println!(
            "PASS cloud playlists owner / special / subscribed permissions, stale removal and logout"
        );
    }
}
