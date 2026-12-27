use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::shell) enum Change {
    Cancel,
    Name(Option<u64>),
    Delete(u64),
    Collect(u64, u64, u64),
    Remove(u64, u64),
    Subscribe(u64, bool),
    Unfollow(u64),
    Refresh,
}
use Change::*;

pub(super) struct Playlist {
    pub(super) cover: String,
    pub(super) id: u64,
    pub(super) name: String,
    pub(super) count: Option<u64>,
    pub(super) editable: bool,
    hearts: bool,
    pub(super) subscribed: bool,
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
                cover: ["coverImgUrl", "picUrl", "coverUrl", "cover_url"]
                    .into_iter()
                    .filter_map(|key| v[key].as_str())
                    .chain(v.pointer("/tracks/0/al/picUrl").and_then(Value::as_str))
                    .map(str::trim)
                    .find(|url| !url.is_empty())
                    .unwrap_or_default()
                    .into(),
                id: number(&v["id"])?,
                name: v["name"].as_str()?.to_owned(),
                count: number(&v["trackCount"]),
                editable: owner == Some(uid) && number(&v["specialType"]) == Some(0),
                hearts: owner == Some(uid) && number(&v["specialType"]) == Some(5),
                subscribed,
            })
        })
        .collect())
}
impl Cloud {
    pub(in crate::shell) fn valid_list_name(name: &str) -> bool {
        (1..=50).contains(&name.trim().encode_utf16().count())
    }
    #[cfg(all(windows, debug_assertions))]
    pub(in crate::shell) async fn check_heart_metadata(api: &NeteaseClient, uid: u64) {
        let data = api.get_user_playlists(uid).await.ok().expect("playlists");
        let lists = parse_lists(&data, uid).unwrap();
        assert_eq!(lists.iter().filter(|l| l.hearts).count(), 1);
        println!(
            "PASS owned heart playlist; editable targets={}",
            lists.iter().filter(|l| l.editable).count()
        );
        let data = api.get_liked_song_ids(uid).await.ok().expect("liked IDs");
        let ids = hearts::snapshot(&data).expect("complete snapshot");
        let mut count = 0;
        for batch in ids.iter().copied().collect::<Vec<_>>().chunks(100) {
            let data = api
                .get_song_detail(batch)
                .await
                .ok()
                .expect("song metadata");
            let tracks = Self::home_tracks_limit(&data, batch.len());
            assert!(
                tracks.iter().all(|t| batch.contains(&t.id.parse().unwrap())
                    && t.url == format!("netease:{}", t.id))
            );
            count += tracks.len();
        }
        println!("Read-only heart IDs={} metadata={count}", ids.len());
        assert_eq!(count, ids.len());
        println!("PASS NetEase metadata round trip");
    }
    pub(super) fn is_heart_list(&self, id: u64) -> bool {
        self.lists.iter().any(|p| p.id == id && p.hearts)
    }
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
            Delete(id) | Name(Some(id)) => (self.section.is_none() || here(id)) && editable(id),
            Unfollow(id) => {
                self.section == Some(Section::Following)
                    && self
                        .rows
                        .iter()
                        .any(|r| r.target == Some(Section::Artist(id)))
            }
            Collect(id, song, epoch) => editable(id) && song > 0 && epoch == self.epoch,
            Remove(id, s) => here(id) && editable(id) && song(s),
            Subscribe(id, true) => here(id) && find(id).is_none(),
            Subscribe(id, false) => {
                (self.section.is_none() || here(id)) && find(id).is_some_and(|l| l.subscribed)
            }
            _ => true,
        }
    }
    pub(in crate::shell) fn manage(&mut self, op: Change, name: String, cx: &mut Context<Player>) {
        self.manage_targets(op, name, None, cx)
    }
    pub(in crate::shell) fn manage_targets(
        &mut self,
        op: Change,
        name: String,
        targets: Option<(std::time::Instant, Vec<u64>)>,
        cx: &mut Context<Player>,
    ) {
        let (opened, songs) = targets.unzip();
        if self.writing || !self.signed_in() || !self.allowed(op) {
            return;
        }
        self.notice.clear();
        match op {
            Cancel => {
                self.pending = None;
                return;
            }
            Delete(_) | Remove(..) | Subscribe(_, false) | Unfollow(_)
                if self.pending != Some(op) =>
            {
                self.pending = Some(op);
                return;
            }
            Name(_) if !Self::valid_list_name(&name) => {
                self.notice = "请输入 1 到 50 个字符".into();
                return;
            }
            _ => {}
        }
        self.pending = None;
        let (Some(api), Some((uid, _))) = (self.session.clone(), &self.account) else {
            return;
        };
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
                            Collect(id, _, _) => {
                                let songs = songs.ok_or("请重新选择歌曲")?;
                                let account = api.comment_account().ok_or("请重新登录网易云")?;
                                let result =
                                    api.add_playlist_tracks(&account, id, &songs, None).await;
                                if let Ok(body) = &result {
                                    match number(&body["code"]) {
                                        Some(200) => (),
                                        Some(502) => return Err("歌曲已在该歌单中".into()),
                                        _ => return Err("添加失败，请检查歌单权限".into()),
                                    }
                                }
                                result
                            }
                            Remove(id, s) => api.remove_songs_from_playlist(id, &[s]).await,
                            Subscribe(id, true) => api.subscribe_playlist(id).await,
                            Subscribe(id, false) => api.unsubscribe_playlist(id).await,
                            Unfollow(id) => {
                                let body = api
                                    .unfollow_artist(id)
                                    .await
                                    .map_err(|_| "取消关注失败，请检查登录状态")?;
                                if number(&body["code"]) != Some(200) {
                                    return Err("取消关注失败，请稍后重试".into());
                                }
                                return Ok(None);
                            }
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
                let s = p.shell.as_mut().unwrap();
                let same_picker = opened.is_some() && s.picker.as_ref().map(|m| m.opened) == opened;
                let c = &mut s.cloud;
                if c.epoch != epoch {
                    return;
                }
                c.writing = false;
                match result {
                    Err(e) => {
                        if opened.is_none() || same_picker {
                            c.notice = e
                        }
                    }
                    Ok(_) if matches!(op, Unfollow(_)) => {
                        if c.section == Some(Section::Following) {
                            let offset = if c.request == request && c.rows.len() == 1 {
                                c.offset.saturating_sub(browse::LIMIT)
                            } else {
                                c.offset
                            };
                            c.page(Section::Following, offset, cx);
                        }
                        s.show_notice("已取消关注".into(), cx);
                    }
                    Ok(lists) => {
                        let synced = lists.is_some();
                        if let Some(lists) = lists {
                            c.set_playlists(lists, cx)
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
                        c.notice = if matches!(op, Collect(..)) {
                            "已添加到网易云歌单"
                        } else if synced {
                            "歌单已更新"
                        } else {
                            "侧栏刷新失败，请点击刷新歌单"
                        }
                        .into();
                        if same_picker {
                            let notice = std::mem::take(&mut c.notice);
                            s.show_notice(notice, cx);
                            s.dismiss_picker();
                        } else if opened.is_some() {
                            c.notice.clear()
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
    pub(in crate::shell) fn remove_song(&self, song: u64) -> Option<Change> {
        let Section::Playlist(id) = self.section? else {
            return None;
        };
        let op = Remove(id, song);
        self.allowed(op).then_some(op)
    }
    pub(super) fn management(&self, cx: &mut Context<Player>) -> Div {
        let mut bar = row().flex_wrap();
        if self.writing {
            return bar.child(if self.section == Some(Section::Following) {
                "正在更新关注列表…"
            } else {
                "正在更新歌单…"
            });
        }
        if let Some(op) = self.pending {
            bar = bar.child(button("取消", false, Action::Manage(Cancel), cx));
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
        bar.child(self.notice.clone())
    }
    pub(super) fn playlist_actions(&self, cx: &mut Context<Player>) -> Option<Div> {
        let mut actions = vec![];
        if let Some(Section::Playlist(id)) = self.section {
            if self.allowed(Name(Some(id))) {
                actions.push((
                    46,
                    "重命名",
                    Action::Edit(input::Kind::OnlineList(Some(id))),
                ));
                actions.push((23, "删除歌单", Action::Manage(Delete(id))));
            }
        }
        (!actions.is_empty() && self.signed_in()).then(|| menu::playlist(actions, cx))
    }
    pub(super) fn subscription_action(&self, cx: &mut Context<Player>) -> Option<Div> {
        let Section::Playlist(id) = self.section? else {
            return None;
        };
        if !self.signed_in() {
            return None;
        }
        let target = self.allowed(Subscribe(id, true));
        let op = Subscribe(id, target);
        if !self.allowed(op) {
            return None;
        }
        Some(
            button(
                if target {
                    "收藏歌单"
                } else {
                    "取消收藏"
                },
                false,
                Action::Manage(op),
                cx,
            )
            .h(px(40.))
            .rounded_full()
            .when(self.writing, |d| d.opacity(0.45)),
        )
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
        self.section = None;
        assert!(
            self.allowed(Delete(2))
                && self.allowed(Name(Some(2)))
                && self.allowed(Subscribe(3, false))
        );
        assert!(
            !self.allowed(Delete(1))
                && !self.allowed(Name(Some(3)))
                && !self.allowed(Subscribe(2, false))
        );
        self.section = Some(Section::Following);
        self.rows.push(Entry {
            target: Some(Section::Artist(12)),
            ..Default::default()
        });
        assert!(self.allowed(Unfollow(12)) && !self.allowed(Unfollow(13)));
        self.rows.pop();
        self.section = Some(Section::Playlist(1));
        assert!(!self.allowed(Unfollow(12)) && !self.allowed(Delete(2)));
        assert!(self.is_heart_list(1) && !self.is_heart_list(3));
        assert!(self.allowed(Collect(2, 99, self.epoch)));
        assert!(
            !self.allowed(Collect(3, 99, self.epoch))
                && !self.allowed(Collect(2, 99, self.epoch + 1))
        );
        assert!(!self.allowed(Delete(1)) && self.remove_song(42).is_none());
        self.section = Some(Section::Playlist(2));
        assert!(self.remove_song(42) == Some(Remove(2, 42)) && self.allowed(Name(Some(2))));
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
