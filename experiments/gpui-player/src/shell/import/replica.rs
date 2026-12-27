use super::*;
use input::Kind;
use neri_common::security;
use neri_library::sync::{
    archive::approval::{self, SyncProtocolUpgrade},
    cloud as archive,
    github_api::GitHubApiClient,
    models::*,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Profile {
    github: bool,
    target: String,
    user: String,
    device: String,
    key: String,
    scope: String,
    version: String,
    last: i64,
    minutes: i64,
    last_interval: i64,
    retry: i64,
    ids: HashMap<String, String>,
    base: SyncData,
}
#[derive(Default)]
pub(crate) struct Transfer {
    busy: bool,
    target: String,
    user: String,
    message: String,
    upgrade: Option<SyncProtocolUpgrade>,
}
#[derive(Clone, Copy)]
pub(crate) enum Op {
    Run,
    Disconnect,
    Interval(i64),
    Upgrade,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn valid(github: bool, target: &str) -> bool {
    if github {
        target.split_once('/').is_some_and(|(a, b)| {
            [a, b].iter().all(|v| {
                !matches!(*v, "" | "." | "..")
                    && v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            })
        })
    } else {
        reqwest::Url::parse(target).is_ok_and(|u| {
            u.username().is_empty()
                && u.password().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
                && (u.scheme() == "https"
                    || u.scheme() == "http" && u.host_str() == Some("127.0.0.1"))
        })
    }
}
fn signature(s: &State) -> Vec<u8> {
    let mut likes: Vec<_> = s.favorites.iter().collect();
    likes.sort();
    Sha256::digest(
        serde_json::to_vec(&(&s.lists, likes, &s.recent, &s.played_at, &s.timing.songs)).unwrap(),
    )
    .to_vec()
}
fn new_id() -> String {
    ((uuid::Uuid::new_v4().as_u128() % 9_000_000_000_000_000) + 1).to_string()
}
impl Profile {
    pub(crate) fn rename(&mut self, from: &str, to: &str) {
        if let Some(id) = self.ids.remove(from) {
            self.ids.insert(to.into(), id);
        }
    }
    fn configure(&mut self, github: bool, target: String, user: String, secret: String) -> bool {
        if cfg!(debug_assertions) || secret.is_empty() || !valid(github, &target) {
            return false;
        }
        let key = format!("native-sync-{}", uuid::Uuid::new_v4());
        if !security::set_secret(&key, &secret) {
            return false;
        }
        let same = self.target == target && self.user == user && self.github == github;
        if !self.key.is_empty() {
            security::delete_secret(&self.key);
        }
        if !same {
            *self = Self::default()
        }
        self.key = key;
        self.target = target;
        self.user = user;
        self.github = github;
        if self.device.is_empty() {
            self.device = uuid::Uuid::new_v4().to_string()
        }
        true
    }
}

struct Job {
    github: bool,
    target: String,
    user: String,
    key: String,
    scope: String,
    last: i64,
    stamp: Vec<u8>,
    local: SyncData,
    base: HashMap<String, HashSet<String>>,
}
fn song_key(song: &SyncSong) -> String {
    song.identity().stable_key()
}
fn visible_song(song: &SyncSong) -> bool {
    let track = neri_library::sync::manager::sync_song_to_track_pub(song);
    track.source != TrackSource::Local && normalize(track).is_some()
}
impl Job {
    fn prepare(s: &mut State) -> Self {
        let stamp = signature(s);
        let mut local = backup::encode(s);
        let p = &mut s.replica;
        let time = local.last_modified.max(p.last + 1);
        local.device_id = p.device.clone();
        local.version = "2.0".into();
        let mut base = HashMap::new();
        let mut previous = HashMap::new();
        for list in &p.base.playlists {
            if !list.is_deleted {
                base.insert(list.id.clone(), list.songs.iter().map(song_key).collect());
                previous.insert(list.id.clone(), list);
            } else {
                local.playlists.push(list.clone())
            }
        }
        local.playlist_song_deletions = p.base.playlist_song_deletions.clone();
        local.recent_play_deletions = p.base.recent_play_deletions.clone();
        for list in local.playlists.iter_mut().filter(|v| !v.is_deleted) {
            if list.id != "-1001" {
                list.id = p
                    .ids
                    .entry(list.name.clone())
                    .or_insert_with(new_id)
                    .clone();
            }
            let old = previous.remove(&list.id);
            // Favorites are a set locally. Preserve the remote sequence instead
            // of treating the exporter's lexical order as an explicit reorder.
            if list.id == "-1001"
                && let Some(prev) = old
            {
                let order: HashMap<_, _> = prev
                    .songs
                    .iter()
                    .enumerate()
                    .map(|(i, song)| (song_key(song), i))
                    .collect();
                list.songs
                    .sort_by_cached_key(|song| order.get(&song_key(song)).copied());
                list.name.clone_from(&prev.name);
            }
            list.created_at = old.map_or(time, |v| v.created_at);
            let mut prior: HashMap<_, _> = old
                .into_iter()
                .flat_map(|v| &v.songs)
                .map(|s| (song_key(s), s))
                .collect();
            let mut changed = old.is_none_or(|v| v.name != list.name);
            for song in &mut list.songs {
                if let Some(found) = prior.remove(&song_key(song)) {
                    let offset = song.user_lyric_offset_ms;
                    changed |= found.user_lyric_offset_ms != offset;
                    *song = found.clone();
                    song.user_lyric_offset_ms = offset;
                } else {
                    song.added_at = time;
                    // New memberships already carry v5 causal tokens. Mark them
                    // current so the first reader doesn't publish a metadata upgrade.
                    song.sync_metadata_version = CURRENT_SYNC_METADATA_VERSION;
                    song.sync_membership_tokens.push(SyncCausalToken {
                        device_id: p.device.clone(),
                        counter: new_id().parse().unwrap(),
                    });
                }
            }
            for (index, song) in old
                .into_iter()
                .flat_map(|v| &v.songs)
                .enumerate()
                .filter(|(_, v)| prior.contains_key(&song_key(v)))
            {
                if !visible_song(song) {
                    list.songs.insert(index.min(list.songs.len()), song.clone());
                    continue;
                }
                let id = song.identity();
                local
                    .playlist_song_deletions
                    .push(SyncPlaylistSongDeletion {
                        playlist_id: list.id.clone(),
                        song_id: id.id,
                        album: id.album,
                        media_uri: Some(id.media_uri),
                        deleted_at: time,
                        device_id: p.device.clone(),
                        removed_membership_tokens: song.sync_membership_tokens.clone(),
                    });
            }
            changed |= old.is_some_and(|v| {
                v.songs
                    .iter()
                    .map(song_key)
                    .ne(list.songs.iter().map(song_key))
            });
            list.modified_at = if changed {
                time
            } else {
                old.unwrap().modified_at
            };
        }
        for old in previous.into_values() {
            let mut deleted = old.clone();
            if old.id != "-1002" {
                deleted.is_deleted = true;
                deleted.modified_at = time;
                deleted.songs.clear();
            }
            local.playlists.push(deleted);
        }
        for play in &mut local.recent_plays {
            if let Some(old) = p.base.recent_plays.iter().find(|r| {
                song_key(&r.song) == song_key(&play.song) && r.played_at == play.played_at
            }) {
                *play = old.clone()
            } else {
                play.song.sync_metadata_version = CURRENT_SYNC_METADATA_VERSION;
                play.device_id = p.device.clone()
            }
        }
        for old in &p.base.recent_plays {
            if visible_song(&old.song)
                && !local
                    .recent_plays
                    .iter()
                    .any(|r| song_key(&r.song) == song_key(&old.song))
                && s.recent.len() < 200
            {
                let id = old.song.identity();
                local.recent_play_deletions.push(SyncRecentPlayDeletion {
                    song_id: id.id,
                    album: id.album,
                    media_uri: id.media_uri,
                    deleted_at: time,
                    device_id: p.device.clone(),
                });
            }
        }
        Self {
            github: p.github,
            target: p.target.clone(),
            user: p.user.clone(),
            key: p.key.clone(),
            scope: p.scope.clone(),
            last: p.last,
            stamp,
            local,
            base,
        }
    }
    fn run(
        &self,
        approve: Option<SyncProtocolUpgrade>,
        fixture: Option<u16>,
    ) -> Result<archive::Completed, Failure> {
        let fail = |_| Failure::Error("无法初始化同步");
        let path = state_file()
            .ok_or(Failure::Error("无法访问配置目录"))?
            .with_file_name("archive.db");
        db::open_isolated(&path).map_err(fail)?;
        let secret = security::get_secret(&self.key)
            .ok()
            .flatten()
            .ok_or(Failure::Error("请重新配置同步凭据"))?;
        let http = crate::shell::http()
            .user_agent("NeriPlayer-Native")
            .timeout(Duration::from_secs(35))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| Failure::Error("网络初始化失败"))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Failure::Error("运行时初始化失败"))?;
        let load = |scope: &str| {
            if !self.scope.is_empty() && scope != self.scope {
                return Err(neri_common::error::AppError::Other("target changed".into()));
            }
            Ok(self.base.clone())
        };
        let result = runtime.block_on(async {
            if self.github {
                let (owner, repo) = self.target.split_once('/').unwrap();
                let config = GitHubSyncConfig {
                    owner: owner.into(),
                    repo: repo.into(),
                    token: secret,
                    last_sync_time: self.last,
                    ..Default::default()
                };
                if let Some(a) = approve {
                    approval::approve_verified(
                        &a,
                        archive::inspect_github_upgrade(&http, &config)
                            .await?
                            .as_ref(),
                    )?;
                }
                let api = match fixture {
                    Some(port) => GitHubApiClient::loopback_fixture(&http, port),
                    None => GitHubApiClient::new(&http, &config.token),
                };
                archive::github_snapshot_sync(api, &config, &self.local, load, || Ok(())).await
            } else {
                let config = WebDavSyncConfig {
                    server_url: self.target.clone(),
                    username: self.user.clone(),
                    password: secret,
                    last_sync_time: self.last,
                    ..Default::default()
                };
                if let Some(a) = approve {
                    approval::approve_verified(
                        &a,
                        archive::inspect_webdav_upgrade(&http, &config)
                            .await?
                            .as_ref(),
                    )?;
                }
                archive::webdav_snapshot_sync(&http, &config, &self.local, load, || Ok(())).await
            }
        });
        result.map_err(|e| {
            if let neri_common::error::AppError::Other(reason) = &e {
                if let Some(raw) = reason.strip_prefix("SYNC_PROTOCOL_UPGRADE_REQUIRED:")
                    && let Ok(a) = serde_json::from_str(raw)
                {
                    return Failure::Upgrade(a);
                }
                if reason == "target changed" {
                    return Failure::Error("目标或凭据已改变，请断开后重新配置");
                }
            }
            if fixture.is_some() {
                eprintln!("fixture: {e}")
            }
            Failure::Error("同步未完成，请检查网络、权限和远端归档")
        })
    }
    fn apply(&self, s: &mut State, result: archive::Completed) -> Result<String, Failure> {
        if self.stamp != signature(s) || self.key != s.replica.key {
            return Err(Failure::Retry);
        }
        let (mut incoming, skipped) = backup::convert(result.merged.clone())
            .map_err(|_| Failure::Error("无法转换同步数据"))?;
        let online: HashSet<_> = s.remote.iter().map(|t| t.url.clone()).collect();
        let mut ids = HashMap::new();
        for (list, source) in incoming.lists.iter_mut().zip(
            result
                .merged
                .playlists
                .iter()
                .filter(|l| !l.is_deleted && !matches!(l.id.as_str(), "-1001" | "-1002")),
        ) {
            let original = list.0.clone();
            let mut n = 1;
            while ids.contains_key(&list.0) {
                n += 1;
                list.0 = format!("{original} ({n})");
            }
            ids.insert(list.0.clone(), source.id.clone());
        }
        for (name, keys) in &s.lists {
            let local: Vec<_> = keys
                .iter()
                .enumerate()
                .filter(|(_, k)| !online.contains(*k))
                .collect();
            if local.is_empty() {
                continue;
            }
            if let Some(dst) = incoming
                .lists
                .iter_mut()
                .find(|(n, _)| ids.get(n) == s.replica.ids.get(name))
            {
                for (index, k) in local {
                    dst.1.insert(index.min(dst.1.len()), k.clone());
                }
            } else {
                incoming.lists.push((
                    format!("{name} · 本机"),
                    local.into_iter().map(|(_, k)| k.clone()).collect(),
                ));
            }
        }
        s.lists = incoming.lists;
        s.favorites.retain(|k| !online.contains(k));
        s.favorites.extend(incoming.favorites);
        s.recent.retain(|k| !online.contains(k));
        s.recent.extend(incoming.recent);
        s.played_at.extend(incoming.played_at);
        s.recent
            .sort_by_key(|k| std::cmp::Reverse(s.played_at.get(k).copied().unwrap_or(0)));
        s.recent.truncate(200);
        s.played_at.retain(|k, _| s.recent.contains(k));
        for t in incoming.remote {
            s.timing.songs.remove(&t.url);
            if !online.contains(&t.url) {
                s.remote.push(t)
            }
        }
        s.timing.songs.extend(incoming.timing.songs);
        let p = &mut s.replica;
        p.ids = ids;
        p.version = result.version;
        p.scope = result.scope;
        p.base = result.merged;
        p.retry = 0;
        p.last = now();
        Ok(format!(
            "{} · {} 个歌单 · {} 首喜欢 · 跳过 {} 条",
            if result.uploaded {
                "已合并并上传"
            } else {
                "已与远端一致"
            },
            s.lists.len(),
            s.favorites.len(),
            skipped
        ))
    }
}
enum Failure {
    Upgrade(SyncProtocolUpgrade),
    Error(&'static str),
    Retry,
}

impl Shell {
    pub(in crate::shell) fn sync_ready(&self) -> bool {
        if self.transfer.busy {
            return false;
        }
        assert!(self.state.replica.last > 0, "{}", self.transfer.message);
        assert_eq!(self.state.replica.minutes, 15);
        assert!(!self.sync_due());
        println!("PASS sync settings, masked password, upload and 15 minute timer");
        true
    }
    pub(crate) fn sync_due(&self) -> bool {
        let p = &self.state.replica;
        !self.transfer.busy
            && self.transfer.upgrade.is_none()
            && !p.key.is_empty()
            && if p.retry > 0 {
                now() >= p.retry
            } else {
                p.minutes > 0 && now() >= p.last + p.minutes * 60000
            }
    }
    pub(crate) fn sync_view(&self, cx: &mut Context<Player>) -> Div {
        use crate::shell::Action::{Edit, Replicate};
        let p = &self.state.replica;
        let mut v = section("云同步").mb(px(12.));
        let mut cards = group(cx);
        if p.key.is_empty() {
            cards = cards
                .child(link_row(
                    28,
                    "GitHub 同步",
                    "通过 GitHub 仓库同步播放列表和播放记录",
                    Edit(Kind::SyncTarget(true)),
                    cx,
                ))
                .child(separator())
                .child(link_row(
                    3,
                    "WebDAV 同步",
                    "通过 WebDAV 服务器同步数据",
                    Edit(Kind::SyncTarget(false)),
                    cx,
                ));
            return v.child(cards).when(!self.transfer.message.is_empty(), |d| {
                d.child(feedback("sync-result", &self.transfer.message, div()))
            });
        }
        let accent = self.state.accent();
        let busy = self.transfer.busy;
        let automatic = p.minutes > 0;
        let interval = if automatic {
            0
        } else {
            match p.last_interval {
                10 | 30 => p.last_interval,
                _ => 15,
            }
        };
        let date = chrono::DateTime::from_timestamp_millis(p.last)
            .filter(|_| p.last > 0)
            .map(|v| {
                v.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            });
        let error = rgb(if self.state.light { 0xba1a1a } else { 0xffb4ab });
        let disconnect = |d: Div| {
            d.rounded_full()
                .text_color(error)
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .when(busy, |d| d.opacity(0.5))
                .when(!busy, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(rgba(0xe044441a)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| {
                                cx.stop_propagation();
                                p.act(Replicate(Op::Disconnect), cx)
                            }),
                        )
                })
        };
        let run = |d: Div| {
            if busy {
                d.child(progress(accent))
            } else {
                d.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Replicate(Op::Run), cx)),
                )
            }
        };
        let provider = if p.github {
            let status = div()
                .flex_none()
                .rounded_full()
                .px(px(10.))
                .py(px(4.))
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(accent))
                .bg(rgba(accent << 8 | 0x1f))
                .child(preferences::tr("已配置"));
            entry(28, "GitHub 同步", p.target.clone()).child(status)
        } else {
            let desc = date
                .as_ref()
                .map_or_else(|| p.target.clone(), |time| format!("{} · {time}", p.target));
            run(entry(3, "WebDAV 同步", desc)).when(!busy, |d| {
                d.child(disconnect(
                    row()
                        .flex_none()
                        .px_2()
                        .h(px(32.))
                        .child(preferences::tr("断开")),
                ))
            })
        };
        let toggle = settings::toggle(
            "backup-auto-sync",
            automatic,
            Replicate(Op::Interval(interval)),
            cx,
        );
        cards = cards
            .child(BackupRow("sync-provider", provider))
            .child(separator())
            .child(BackupRow(
                "sync-toggle",
                entry(38, "自动同步", "定时合并本机与远端数据").child(toggle),
            ));
        let chips = row().flex_wrap().gap(px(6.)).children(
            [(10, "10 分钟"), (15, "15 分钟"), (30, "30 分钟")]
                .into_iter()
                .map(|(n, label)| {
                    button(label, p.minutes == n, Replicate(Op::Interval(n)), cx)
                        .h(px(28.))
                        .px(px(10.))
                        .text_size(px(12.))
                        .when(p.minutes != n, |d| d.bg(rgba(0x8888941a)))
                }),
        );
        cards = cards.child(settings::Reveal(
            "backup-interval",
            automatic,
            vec![
                column()
                    .pl(px(68.))
                    .pr(px(18.))
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(preferences::tr("同步频率")),
                    )
                    .child(chips),
            ],
        ));
        if p.github {
            let desc =
                date.map_or_else(|| "尚未同步".to_owned(), |time| format!("上次同步：{time}"));
            let sync = run(entry(28, "立即同步", desc)).when(!busy, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(accent))
                        .child(preferences::tr("同步")),
                )
            });
            let clear = disconnect(
                row()
                    .gap(px(6.))
                    .px(px(20.))
                    .py(px(8.))
                    .child(symbol(26, 16.))
                    .child(preferences::tr("断开同步")),
            );
            cards = cards
                .child(separator())
                .child(BackupRow("sync-run", sync))
                .child(separator())
                .child(row().justify_center().min_h(px(64.)).child(clear));
        }
        v = v.child(cards);
        if self.transfer.upgrade.is_some() {
            v = v.child(button(
                "所有设备已更新，确认升级远端归档",
                false,
                Replicate(Op::Upgrade),
                cx,
            ))
        }
        v.when(!self.transfer.message.is_empty(), |d| {
            d.child(feedback("sync-result", &self.transfer.message, div()))
        })
    }
}
impl Player {
    pub(in crate::shell) fn verify_sync_ui(&mut self, port: u16, cx: &mut Context<Self>) {
        self.act(Action::Preferences(settings::Tab::Backup), cx);
        self.act(Action::Edit(Kind::SyncTarget(false)), cx);
        for value in [
            format!("http://127.0.0.1:{port}/dav"),
            "fixture".into(),
            "fixture-secret".into(),
        ] {
            self.shell.as_mut().unwrap().field.value = value;
            self.act(Action::Submit, cx);
        }
        self.act(Action::Replicate(Op::Interval(15)), cx);
        self.act(Action::Replicate(Op::Run), cx);
    }
    pub(in crate::shell) fn sync_input(
        &mut self,
        kind: Kind,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let s = self.shell.as_mut().unwrap();
        if s.transfer.busy || !s.state.replica.key.is_empty() {
            return;
        }
        match kind {
            Kind::SyncTarget(g) if valid(g, value.trim()) => {
                s.transfer.target = value.trim().to_owned();
                s.transfer.user.clear();
                self.act(
                    Action::Edit(if g {
                        Kind::SyncSecret(true)
                    } else {
                        Kind::SyncUser
                    }),
                    cx,
                )
            }
            Kind::SyncUser => {
                s.transfer.user = value.trim().into();
                self.act(Action::Edit(Kind::SyncSecret(false)), cx)
            }
            Kind::SyncSecret(g) => {
                if s.state.replica.configure(
                    g,
                    s.transfer.target.clone(),
                    s.transfer.user.clone(),
                    value,
                ) {
                    s.transfer.message = "已配置，点击立即同步开始合并".into();
                    s.save()
                } else {
                    s.transfer.message = "无法保存同步凭据".into()
                }
            }
            _ => s.transfer.message = "请检查仓库名或 HTTPS 目录地址".into(),
        }
        cx.notify()
    }
    pub(crate) fn sync_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        if s.transfer.busy || s.state.replica.key.is_empty() {
            return;
        }
        match op {
            Op::Interval(n) => {
                if n == 0 {
                    s.state.replica.last_interval = s.state.replica.minutes;
                }
                s.state.replica.minutes = n;
                s.state.replica.retry = 0;
                s.save();
                cx.notify();
                return;
            }
            Op::Disconnect => {
                security::delete_secret(&s.state.replica.key);
                s.state.replica = Default::default();
                s.transfer = Default::default();
                s.save();
                cx.notify();
                return;
            }
            _ => {}
        }
        let approval = if matches!(op, Op::Upgrade) {
            s.transfer.upgrade.take()
        } else {
            None
        };
        s.transfer.busy = true;
        s.transfer.message = "正在核对远端版本…".into();
        let job = Job::prepare(&mut s.state);
        s.save();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (job, result) = cx
                .background_executor()
                .spawn(async move {
                    let r = job.run(approval, None);
                    (job, r)
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                s.transfer.busy = false;
                s.transfer.upgrade = None;
                s.state.replica.retry = 0;
                s.transfer.message = match result.and_then(|r| job.apply(&mut s.state, r)) {
                    Ok(msg) => {
                        s.selected = None;
                        let keys: HashSet<_> = s.tracks.iter().map(|t| t.url.clone()).collect();
                        s.tracks.extend(
                            s.state
                                .remote
                                .iter()
                                .filter(|t| !keys.contains(&t.url))
                                .cloned(),
                        );
                        msg
                    }
                    Err(Failure::Upgrade(a)) => {
                        s.transfer.upgrade = Some(a);
                        "旧版归档需要确认升级".into()
                    }
                    Err(Failure::Retry) => {
                        s.state.replica.retry = now() + 2000;
                        "本机数据已更改，稍后重新合并".into()
                    }
                    Err(Failure::Error(e)) => {
                        if s.state.replica.minutes > 0 {
                            s.state.replica.retry = now() + 60000
                        }
                        e.into()
                    }
                };
                s.save();
                p.refresh();
                cx.notify()
            });
        })
        .detach()
    }
}

pub(crate) fn check(args: Vec<String>) {
    let port = args[0].parse::<u16>().unwrap();
    let g = args[1] == "github";
    let path = state_file().unwrap();
    assert!(path.starts_with(std::env::current_dir().unwrap().join("fixture")));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut s: State = if path.exists() {
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
    } else {
        State::default()
    };
    if s.replica.key.is_empty() {
        assert!(s.replica.configure(
            g,
            if g {
                "test/library".into()
            } else {
                format!("http://127.0.0.1:{port}/dav")
            },
            "fixture".into(),
            "fixture-secret".into()
        ));
    }
    let step = args[2].as_str();
    if step == "seed" {
        s.lists.push(("共享".into(), vec![]))
    }
    if step == "delete" {
        s.lists[0].1.retain(|k| k != "netease:42");
        s.favorites.remove("netease:42");
    }
    if let Some(id) = args.get(3) {
        let url = format!("netease:{id}");
        let t=normalize(history_track(serde_json::json!({"id":url,"title":id,"artist":"A","album":"B","durationMs":12000,"source":"netease","audioUrl":""})).unwrap()).unwrap();
        s.remote.push(t);
        s.favorites.insert(url.clone());
        s.lists[0].1.push(url.clone());
        s.timing.songs.insert(url.clone(), 700);
        s.recent.insert(0, url.clone());
        s.played_at.insert(url, now());
    }
    let job = Job::prepare(&mut s);
    let save = |s: &State| {
        let data = serde_json::to_string(s).unwrap();
        assert!(!data.contains("fixture-secret"));
        std::fs::write(&path, data).unwrap();
    };
    save(&s);
    let result = job.run(None, Some(port));
    if step == "offline" {
        assert!(matches!(result, Err(Failure::Error(_))));
        println!(
            "PASS offline retained version={} pending={:?}",
            s.replica.version, s.lists[0].1
        );
        return;
    }
    let result = result.ok().expect("archive failed");
    let upload = result.uploaded;
    if step == "race" {
        s.lists[0].0 = "编辑中".into();
        assert!(matches!(job.apply(&mut s, result), Err(Failure::Retry)));
        println!("PASS deferred stale local commit");
        return;
    }
    job.apply(&mut s, result).ok().unwrap();
    save(&s);
    assert_eq!(s.lists.len(), 1);
    assert!(s.timing.songs.values().all(|v| *v == 700));
    assert_eq!(s.favorites, s.lists[0].1.iter().cloned().collect());
    println!(
        "PASS step={step} upload={upload} version={} list={:?} recent={:?}",
        s.replica.version, s.lists[0].1, s.recent
    );
}
