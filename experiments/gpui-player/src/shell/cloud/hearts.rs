use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

type Ids = HashSet<u64>;

#[derive(Default)]
pub(super) struct Sync {
    dirty: bool,
    running: Option<std::time::Instant>,
    observed: HashSet<String>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Sync {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
impl Cloud {
    pub(in crate::shell) fn heart_sync_control(
        &self,
        accent: u32,
        cx: &mut Context<Player>,
    ) -> Div {
        let Some(start) = self.hearts.running else {
            return div().child(library::hero_action(38, Action::SyncFavorites, cx));
        };
        Self::spinner(start, accent)
    }
    pub(in crate::shell) fn spinner(start: std::time::Instant, accent: u32) -> Div {
        row()
            .size(px(40.))
            .rounded_full()
            .bg(rgba(0x9999aa23))
            .justify_center()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b: Bounds<Pixels>, _, win, _| {
                        let center = b.center();
                        let angle = start.elapsed().as_secs_f32() * std::f32::consts::TAU;
                        let mut path = PathBuilder::stroke(px(2.));
                        for i in 0..=32 {
                            let (sin, cos) = (angle + i as f32 * 0.15).sin_cos();
                            let point = point(center.x + px(8. * cos), center.y + px(8. * sin));
                            if i == 0 {
                                path.move_to(point)
                            } else {
                                path.line_to(point)
                            }
                        }
                        win.visual_path(&mut path);
                        if let Ok(path) = path.build() {
                            win.paint_path(path, rgb(accent))
                        }
                        win.request_animation_frame();
                    },
                )
                .size(px(20.)),
            )
    }
    pub(in crate::shell) fn request_hearts(&mut self) {
        self.hearts.dirty = true;
    }
    pub(in crate::shell) fn observe_hearts(&mut self, urls: &HashSet<String>) {
        if self.signed_in() && &self.hearts.observed != urls {
            self.hearts.observed.clone_from(urls);
            self.request_hearts();
        }
    }
}
impl State {
    pub(in crate::shell) fn liked_url(&self, url: &str) -> bool {
        self.favorites.contains(url)
            || self
                .download_origins
                .get(std::path::Path::new(url))
                .is_some_and(|o| {
                    self.favorites.contains(&o.track.url) && o.matches(std::path::Path::new(url))
                })
    }
    pub(in crate::shell) fn heart_id(&self, url: &str) -> Option<u64> {
        let key = if url.starts_with("netease:") {
            url
        } else {
            let path = std::path::Path::new(url);
            let origin = self.download_origins.get(path)?;
            if !origin.matches(path) {
                return None;
            }
            &origin.track.url
        };
        key.strip_prefix("netease:")?
            .parse()
            .ok()
            .filter(|&id| id > 0)
    }
    fn local_hearts(&self) -> Ids {
        self.favorites
            .iter()
            .filter_map(|url| self.heart_id(url))
            .collect()
    }
    fn remove_hearts(&mut self, ids: &Ids) {
        let mut urls = std::mem::take(&mut self.favorites);
        urls.retain(|u| !self.heart_id(u).is_some_and(|id| ids.contains(&id)));
        self.favorites = urls;
    }
}
impl Shell {
    pub(in crate::shell) fn favorite_indices(&self) -> Vec<usize> {
        let rank: std::collections::HashMap<_, _> = self
            .state
            .favorite_order
            .iter()
            .enumerate()
            .map(|(i, url)| (url, i))
            .collect();
        let mut rows: Vec<_> = self
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| self.state.favorites.contains(&t.url).then_some(i))
            .collect();
        rows.sort_by_key(|&i| rank.get(&self.tracks[i].url).copied().unwrap_or(usize::MAX));
        rows
    }
    fn newest_heart(&mut self, url: String) {
        self.state
            .favorite_order
            .retain(|u| u != &url && self.state.favorites.contains(u));
        self.state.favorite_order.insert(0, url.clone());
        self.state.favorites.insert(url);
    }
    pub(in crate::shell) fn toggle_heart(&mut self, url: String) {
        if let Some(id) = self.state.heart_id(&url) {
            let liked = self.state.local_hearts().contains(&id);
            if liked {
                self.state.remove_hearts(&Ids::from([id]));
            } else if let Some(origin) = self.state.download_origins.get(std::path::Path::new(&url))
            {
                let t = origin.track.clone();
                self.newest_heart(t.url.clone());
                self.remember(t);
            } else {
                self.newest_heart(url);
            }
            self.cloud.mod_liked(&[id], !liked);
        } else if !self.state.favorites.remove(&url) {
            self.newest_heart(url);
        }
        self.save();
    }
    pub(in crate::shell) fn toggle_cloud_heart(&mut self, id: u64) {
        if !self.cloud.signed_in() {
            return;
        }
        let Some(t) = self
            .cloud
            .tracks()
            .into_iter()
            .find(|t| t.id == id.to_string())
        else {
            return;
        };
        let Some(liked) = self.cloud.liked.as_mut() else {
            return;
        };
        if liked.remove(&id) {
            self.state.remove_hearts(&Ids::from([id]));
            // An explicit unlike can precede the initial import.
            let uid = self.cloud.uid().unwrap();
            self.state.shared_hearts.entry(uid).or_default().insert(id);
        } else {
            liked.insert(id);
            self.newest_heart(t.url.clone());
            self.remember(t);
        }
        self.cloud.request_hearts();
        self.save();
    }
}

// A missing ID is a deletion only after both sides acknowledged it.
fn merge(local: &Ids, remote: &Ids, shared: &Ids) -> Ids {
    local
        .union(remote)
        .copied()
        .filter(|id| !shared.contains(id) || (local.contains(id) && remote.contains(id)))
        .collect()
}
// Keep a failed removal pending until both sides actually report absence.
fn checkpoint(local: &Ids, remote: &Ids, old: &Ids) -> Ids {
    let mut confirmed = local.intersection(remote).copied().collect::<Ids>();
    confirmed.extend(
        old.iter()
            .copied()
            .filter(|id| remote.contains(id) && !local.contains(id)),
    );
    confirmed
}
pub(super) fn snapshot(value: &Value) -> Option<Ids> {
    if number(&value["code"]) != Some(200) {
        return None;
    }
    let ids = value["ids"].as_array()?;
    let set: Ids = ids
        .iter()
        .map(|v| number(v).filter(|id| *id > 0))
        .collect::<Option<_>>()?;
    (set.len() == ids.len()
        && value["more"] != true
        && number(&value["count"]).is_none_or(|n| n == ids.len() as u64))
    .then_some(set)
}
struct Round {
    remote: Ids,
    order: Vec<u64>,
    remove: Ids,
    songs: Vec<TrackInfo>,
    wrote: bool,
    incomplete: bool,
}
async fn reconcile(
    api: &NeteaseClient,
    uid: u64,
    playlist: Option<u64>,
    local: &Ids,
    shared: &Ids,
    cancel: &AtomicBool,
) -> Option<Round> {
    let account = api.comment_account()?;
    let valid =
        || !cancel.load(Ordering::Acquire) && api.comment_account().as_ref() == Some(&account);
    let profile = api.get_user_account().await.ok()?;
    if number(&profile["profile"]["userId"]) != Some(uid) || !valid() {
        return None;
    }
    let mut data = api.get_liked_song_ids(uid).await.ok()?;
    let before = snapshot(&data)?;
    let target = merge(local, &before, shared);
    let mut songs = vec![];
    let missing: Vec<_> = target.difference(local).copied().collect();
    for batch in missing.chunks(100) {
        if !valid() {
            return None;
        }
        let data = api.get_song_detail(batch).await.ok()?;
        songs.extend(
            Cloud::home_tracks_limit(&data, batch.len())
                .into_iter()
                .filter(|t| t.id.parse().is_ok_and(|id: u64| batch.contains(&id))),
        );
    }
    let wrote = before != target;
    for &id in before.symmetric_difference(&target) {
        if !valid() {
            return None;
        }
        let response = api
            .set_like_as(&account, id, target.contains(&id))
            .await
            .ok()?;
        if number(&response["code"]) != Some(200) {
            break;
        }
    }
    let remote = if wrote {
        data = api.get_liked_song_ids(uid).await.ok()?;
        snapshot(&data)?
    } else {
        before
    };
    let mut order: Vec<_> = data["ids"].as_array()?.iter().filter_map(number).collect();
    if let Some(id) = playlist
        && valid()
        && let Ok(list) = api.get_playlist(id).await
    {
        order = playlist_order(&list, &order);
    }
    if !valid() {
        return None;
    }
    songs.retain(|t| t.id.parse().is_ok_and(|id: u64| remote.contains(&id)));
    let remove = local
        .difference(&target)
        .filter(|id| !remote.contains(id))
        .copied()
        .collect();
    let incomplete = remote != target || missing.len() != songs.len();
    Some(Round {
        remote,
        order,
        remove,
        songs,
        wrote,
        incomplete,
    })
}
// The liked-ID endpoint guarantees membership, not the user's playlist ordering.
fn playlist_order(list: &Value, ids: &[u64]) -> Vec<u64> {
    let mut rest: Ids = ids.iter().copied().collect();
    let mut ordered: Vec<_> = list["playlist"]["trackIds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| number(&v["id"]))
        .filter(|id| rest.remove(id))
        .collect();
    ordered.extend(ids.iter().copied().filter(|id| rest.contains(id)));
    ordered
}
impl Player {
    pub(in crate::shell) fn sync_hearts(&mut self, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let c = &mut s.cloud;
        if s.smoke || !c.hearts.dirty || c.hearts.running.is_some() {
            return;
        }
        #[cfg(all(windows, debug_assertions))]
        if live::RUN.get().is_some() {
            return;
        }
        let (Some(api), Some(uid)) = (c.session.clone(), c.uid()) else {
            return;
        };
        c.hearts.observed.clone_from(&s.state.favorites);
        c.hearts.dirty = false;
        c.hearts.running = Some(std::time::Instant::now());
        let cancel = c.hearts.cancelled.clone();
        let local = s.state.local_hearts();
        let shared = s.state.shared_hearts.get(&uid).cloned().unwrap_or_default();
        let playlist = c.lists.iter().find(|l| c.is_heart_list(l.id)).map(|l| l.id);
        cx.spawn(async move |this, cx| {
            let guard = cancel.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let round = runtime()
                        .ok()?
                        .block_on(reconcile(&api, uid, playlist, &local, &shared, &guard))?;
                    Some((local, round))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                if !Arc::ptr_eq(&cancel, &s.cloud.hearts.cancelled) || s.cloud.uid() != Some(uid) {
                    return;
                }
                s.cloud.hearts.running = None;
                let Some((start, r)) = result else {
                    s.status = "网易云红心同步失败，下次打开歌单时重试".into();
                    cx.notify();
                    return;
                };
                let now = s.state.local_hearts();
                // Preserve edits made while metadata or the write acknowledgement was in flight.
                let previous = s.state.shared_hearts.remove(&uid).unwrap_or_default();
                let mut base = checkpoint(&start, &r.remote, &previous);
                if now == start {
                    s.state.remove_hearts(&r.remove);
                    for t in r.songs {
                        s.state.favorites.insert(t.url.clone());
                        s.remember(t);
                    }
                    let mut keys: std::collections::HashMap<_, _> = s
                        .state
                        .favorites
                        .iter()
                        .filter_map(|u| Some((s.state.heart_id(u)?, u.clone())))
                        .collect();
                    let mut order: Vec<_> =
                        r.order.iter().filter_map(|id| keys.remove(id)).collect();
                    let known: HashSet<_> = order.iter().cloned().collect();
                    order.extend(
                        s.state
                            .favorite_order
                            .iter()
                            .filter(|u| s.state.favorites.contains(*u) && !known.contains(*u))
                            .cloned(),
                    );
                    s.state.favorite_order = order;
                    base = checkpoint(&s.state.local_hearts(), &r.remote, &previous);
                    s.cloud.liked = Some(r.remote);
                } else {
                    s.cloud.request_hearts();
                }
                s.state.shared_hearts.insert(uid, base);
                s.cloud.hearts.observed.clone_from(&s.state.favorites);
                if r.incomplete {
                    s.status = "部分红心尚未同步，下次打开歌单时重试".into()
                }
                if r.wrote
                    && let Some(section @ Section::Playlist(id)) = s.cloud.section
                    && s.cloud.is_heart_list(id)
                {
                    s.cloud.page(section, 0, cx);
                }
                s.save();
                p.refresh();
                cx.notify();
            });
        })
        .detach();
    }
}
pub(super) fn verify() {
    let list = serde_json::json!({"playlist":{"trackIds":[{"id":9},{"id":4},{"id":9},{"id":2}]}});
    assert_eq!(playlist_order(&list, &[2, 3, 9]), [9, 2, 3]);
    println!("PASS heart playlist order, duplicate and missing ID reconciliation");
    let a = Ids::from([1, 2]);
    let b = Ids::from([2, 3]);
    assert_eq!(checkpoint(&a, &b, &Ids::from([3])), b);
    assert_eq!(checkpoint(&a, &a, &b), a);
    assert_eq!(merge(&a, &b, &Ids::new()), Ids::from([1, 2, 3]));
    assert_eq!(merge(&a, &b, &Ids::from([1, 2, 3])), Ids::from([2]));
    assert_eq!(merge(&a, &b, &Ids::from([1])), b);
    assert_eq!(merge(&a, &b, &Ids::from([3])), a);
    for body in [
        r#"{"code":301,"ids":[]}"#,
        r#"{"code":200,"ids":[null]}"#,
        r#"{"code":200,"ids":[],"count":2}"#,
    ] {
        assert!(snapshot(&serde_json::from_str(body).unwrap()).is_none());
    }
    println!("PASS NetEase hearts union, bidirectional deletion, incomplete snapshot rejection");
}
