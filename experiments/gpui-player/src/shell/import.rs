use super::*;
use neri_library::{
    db,
    library::{play_history, playlist::PlaylistStore},
};
use neri_model::TrackSource;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
mod backup;
mod config;
pub(crate) mod replica;

#[derive(Default)]
pub(super) struct Preview {
    pub(super) target: String,
    pub(super) user: String,
    loading: bool,
    pending: Option<State>,
    message: String,
}
fn section(title: &'static str) -> Div {
    column().flex_none().gap(px(10.)).child(
        div()
            .px(px(6.))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .opacity(0.75)
            .child(preferences::tr(title)),
    )
}

fn group(cx: &App) -> Div {
    let light = appearance::button_colors(cx).1 == 0xffffff;
    column()
        .relative()
        .flex_none()
        .rounded(px(16.))
        .overflow_hidden()
        .border_1()
        .border_color(rgba(0x88889424))
        .bg(rgba(if light { 0xffffffdb } else { 0x1b1b1edb }))
}

fn separator() -> Div {
    div()
        .flex_none()
        .ml(px(68.))
        .mr(px(18.))
        .h(px(1.))
        .bg(rgba(0x88889424))
}

#[derive(gpui::IntoElement)]
struct BackupRow(&'static str, Div);

impl gpui::RenderOnce for BackupRow {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = SharedString::from(format!("backup-row-{}", self.0));
        let motion = win.use_keyed_state(id.clone(), cx, |_, _| {
            std::cell::RefCell::new((false, chrome::Transition::default()))
        });
        let mut state = motion.read(cx).borrow_mut();
        let over = state.0;
        let amount = state.1.sample(over, 150., [0.2, 0., 0., 1.], win);
        drop(state);
        self.1
            .id(id)
            .bg(rgba(0x88889400 | (amount * 14.) as u32))
            .on_hover(move |over, win, cx| {
                motion.read(cx).borrow_mut().0 = *over;
                win.refresh();
            })
    }
}

fn entry(icon: u8, title: &'static str, desc: impl Into<SharedString>) -> Div {
    row()
        .flex_none()
        .min_h(px(64.))
        .gap(px(14.))
        .px(px(18.))
        .py(px(14.))
        .child(
            row()
                .flex_none()
                .size(px(36.))
                .justify_center()
                .rounded(px(10.))
                .bg(rgba(0x88889420))
                .child(symbol(icon, 20.).opacity(0.78)),
        )
        .child(
            column()
                .min_w_0()
                .flex_1()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(preferences::tr(title)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .opacity(0.68)
                        .child(preferences::tr(desc)),
                ),
        )
}

fn link_row(
    icon: u8,
    title: &'static str,
    desc: &'static str,
    action: Action,
    cx: &Context<Player>,
) -> BackupRow {
    BackupRow(
        title,
        entry(icon, title, desc)
            .cursor_pointer()
            .child(symbol(41, 20.).opacity(0.3))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, _, _, cx| p.act(action, cx)),
            ),
    )
}

fn progress(accent: u32) -> Div {
    use std::{sync::LazyLock, time::Instant};
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    cloud::Cloud::spinner(*START, accent)
        .size(px(20.))
        .bg(rgba(0))
}

fn feedback(id: &'static str, message: &str, controls: Div) -> impl IntoElement + use<> {
    row()
        .flex_wrap()
        .justify_between()
        .px(px(6.))
        .text_size(px(13.))
        .child(
            div()
                .min_w_0()
                .opacity(0.8)
                .child(preferences::tr(message.to_owned())),
        )
        .child(controls.flex_none())
        .with_animation(
            SharedString::from(format!("{id}-{message}")),
            Animation::new(Duration::from_millis(180)),
            |d, t| d.opacity(t),
        )
}

impl Preview {
    pub(super) fn view(&self, cx: &mut Context<Player>) -> Div {
        let transfer = [
            (
                25,
                "导出播放列表",
                "导出为 JSON 文件",
                Action::Backup(Some(false)),
            ),
            (
                4,
                "导入播放列表",
                "从 JSON 或压缩备份预览，确认后合并到本机",
                Action::Backup(None),
            ),
            (
                11,
                "导出配置",
                "导出外观、播放、音效、歌词和首页布局，不含登录信息及本机路径",
                Action::ConfigBackup(true),
            ),
            (
                62,
                "导入配置",
                "从原生版配置文件恢复设置",
                Action::ConfigBackup(false),
            ),
            (
                29,
                "导出压缩备份",
                "保存在线歌单、喜欢、最近播放和单曲偏移；本地文件请用 M3U8",
                Action::Backup(Some(true)),
            ),
        ];
        let previews = [
            (
                37,
                "预览原桌面版数据",
                "读取本机曲库、歌单和播放记录",
                Action::Migrate(false),
            ),
            (
                3,
                "从 WebDAV 预览",
                "只读访问远程备份",
                Action::Edit(input::Kind::Remote(false)),
            ),
            (
                28,
                "从 GitHub 预览",
                "只读访问仓库中的备份",
                Action::Edit(input::Kind::Remote(true)),
            ),
        ];
        let rows = |items: &[(u8, &'static str, &'static str, Action)]| {
            let mut list = group(cx);
            for (i, &(icon, title, desc, action)) in items.iter().enumerate() {
                list = list
                    .when(i > 0, |d| d.child(separator()))
                    .child(link_row(icon, title, desc, action, cx));
            }
            list
        };
        let mut view = section("导入与导出").child(rows(&transfer));
        if self.loading {
            view = view.child(feedback(
                "backup-progress",
                "正在处理…",
                progress(appearance::button_colors(cx).0),
            ));
        } else if !self.message.is_empty() || self.pending.is_some() {
            let controls = row().when(self.pending.is_some(), |d| {
                d.child(button("合并到本机", true, Action::Migrate(true), cx))
            });
            view = view.child(feedback("backup-result", &self.message, controls));
        }
        view.child(section("数据迁移").mt(px(18.)).child(rows(&previews)))
    }
}

fn normalize(mut t: TrackInfo) -> Option<TrackInfo> {
    use TrackSource::*;
    t.sync_payload = None;
    t.playlist_key = None;
    if t.source == Local {
        let p = Path::new(&t.url);
        if !p.is_absolute() || !p.is_file() {
            return None;
        }
        t.url = p.canonicalize().ok()?.to_string_lossy().into_owned();
        return Some(t);
    }
    let source = match t.source {
        Netease => "netease",
        Bilibili => "bilibili",
        Youtube => "youtube",
        Subsonic => {
            t.url = server::stream(&t.id).ok()?;
            return Some(t);
        }
        _ => return None,
    };
    if let Some(id) = t.id.strip_prefix(&format!("{source}:")) {
        t.id = id.to_owned()
    }
    if t.id.is_empty()
        || !t
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return None;
    }
    if t.source == Netease {
        t.id = t.id.parse::<u64>().ok()?.to_string()
    }
    t.url = format!("{source}:{}", t.id);
    if t.source == Bilibili {
        if let Some(cid) = t
            .album
            .strip_prefix("Bilibili|")
            .and_then(|v| v.parse::<u64>().ok())
        {
            t.url.push_str(&format!(":{cid}"));
        }
    }
    Some(t)
}

fn history_track(mut v: serde_json::Value) -> Option<TrackInfo> {
    let map = v.as_object_mut()?;
    for (from, to) in [
        ("audioUrl", "url"),
        ("durationMs", "duration_ms"),
        ("coverUrl", "cover_url"),
    ] {
        if let Some(x) = map.remove(from) {
            map.insert(to.into(), x);
        }
    }
    map.entry("url").or_insert("".into());
    if let Some(id) = map.get("id").and_then(|id| id.as_u64()) {
        map.insert("id".into(), id.to_string().into());
    }
    if !map.contains_key("source") {
        let (source, _) = map.get("id")?.as_str()?.split_once(':')?;
        map.insert("source".into(), source.into());
    }
    serde_json::from_value(v).ok()
}

fn snapshot(path: &Path) -> Result<(State, usize), String> {
    let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| "未找到原桌面版数据库")?;
    let tx = conn.transaction().map_err(|_| "无法读取数据库快照")?;
    let lists = PlaylistStore::load_from(&tx).map_err(|_| "歌单数据库格式不兼容")?;
    let history = play_history::load_from(&tx).map_err(|_| "历史记录格式不兼容")?;
    let mut data = State::default();
    let offsets =
        neri_library::library::lyric_offsets::load_from(&tx).map_err(|_| "歌词偏移表读取失败")?;
    let mut skipped = 0;
    let mut seen = HashSet::new();
    let mut collect = |track: Option<TrackInfo>| {
        let delta = track.as_ref().and_then(|t| offsets.get(&t.id));
        let Some(t) = track.and_then(normalize) else {
            skipped += 1;
            return None;
        };
        let key = t.url.clone();
        if let Some(&ms) = delta.or_else(|| offsets.get(&key)).filter(|&&v| v != 0) {
            data.timing
                .songs
                .insert(key.clone(), ms.clamp(-30000, 30000) as i32);
        }
        if seen.insert(key.clone()) {
            if t.source == TrackSource::Local {
                data.roots.push(PathBuf::from(&key))
            } else {
                data.remote.push(t)
            }
        }
        Some(key)
    };
    for list in lists.playlists {
        let keys: Vec<_> = list
            .tracks
            .into_iter()
            .filter_map(|t| collect(Some(t)))
            .collect();
        match list.id {
            -1001 => data.favorites.extend(keys),
            -1002 => (),
            _ => data.lists.push((list.name, keys)),
        }
    }
    data.recent = history
        .entries
        .into_iter()
        .filter_map(|e| {
            let key = collect(history_track(e.track))?;
            data.played_at.entry(key.clone()).or_insert(e.played_at);
            Some(key)
        })
        .take(200)
        .collect();
    Ok((data, skipped))
}
fn merge(to: &mut State, incoming: State) {
    for (k, v) in incoming.timing.songs {
        to.timing.songs.entry(k).or_insert(v);
    }
    to.favorites.extend(incoming.favorites);
    let mut known: HashSet<_> = to.remote.iter().map(|t| t.url.clone()).collect();
    to.remote.extend(
        incoming
            .remote
            .into_iter()
            .filter(|t| known.insert(t.url.clone())),
    );
    let mut roots: HashSet<_> = to.roots.iter().cloned().collect();
    to.roots.extend(
        incoming
            .roots
            .into_iter()
            .filter(|p| roots.insert(p.clone())),
    );
    for id in incoming.recent {
        if to.recent.len() >= 200 {
            break;
        }
        if !to.recent.contains(&id) {
            if let Some(stamp) = incoming.played_at.get(&id) {
                to.played_at.insert(id.clone(), *stamp);
            }
            to.recent.push(id)
        }
    }
    for (name, keys) in incoming.lists {
        let mut candidate = name.clone();
        let mut n = 1;
        loop {
            match to.lists.iter().find(|(s, _)| s == &candidate) {
                Some((_, old)) if old == &keys => break,
                Some(_) => {
                    candidate = format!("{name} · 导入 {n}");
                    n += 1;
                }
                None => {
                    to.lists.push((candidate, keys));
                    break;
                }
            }
        }
    }
}
impl Shell {
    pub(super) fn import_data(&mut self, apply: bool, cx: &mut Context<Player>) {
        if self.import.loading || self.loading {
            return;
        }
        if apply {
            let Some(data) = self.import.pending.take() else {
                return;
            };
            merge(&mut self.state, data);
            self.tracks.retain(|t| t.source == TrackSource::Local);
            self.tracks.extend(self.state.remote.iter().cloned());
            self.import.message = "已合并到当前曲库".into();
            self.save();
            self.scan(vec![], cx);
            return;
        }
        self.import = Preview {
            loading: true,
            ..Default::default()
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { snapshot(&db::user_data_dir().join(db::DATABASE_FILE)) })
                .await;
            let _ = this.update(cx, |p, cx| {
                let preview = &mut p.shell.as_mut().unwrap().import;
                preview.loading = false;
                preview.message = match result {
                    Err(e) => e,
                    Ok((data, skipped)) => {
                        let msg = format!(
                            "{} 个歌单 · {} 首喜欢 · {} 条历史 · {} 个本地文件 · {} 条歌词偏移 · 跳过 {} 条",
                            data.lists.len(),
                            data.favorites.len(),
                            data.recent.len(),
                            data.roots.len(),
                            data.timing.songs.len(),
                            skipped
                        );
                        preview.pending = Some(data);
                        msg
                    }
                };
                cx.notify()
            });
        })
        .detach();
    }
}
use neri_library::library::m3u::*;
fn read_list(path: &Path) -> Result<(State, String), String> {
    use std::io::Read;
    if !matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "m3u" | "m3u8"
    ) || !path.is_file()
    {
        return Err("请选择 M3U 或 M3U8 文件".into());
    }
    let mut bytes = vec![];
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_M3U_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "读取失败")?;
    if bytes.len() as u64 > MAX_M3U_BYTES {
        return Err("歌单超过 8 MiB".into());
    }
    let list = parse_m3u_bytes(&bytes, path.parent().ok_or("无效路径")?, Path::is_file);
    let paths: Vec<_> = list
        .files()
        .filter_map(|p| p.canonicalize().ok())
        .filter(|p| p.is_file())
        .collect();
    let (valid, _) = neri_library::library::scanner::read_audio_files(&paths, None);
    let valid: HashSet<_> = valid.into_iter().map(|t| PathBuf::from(t.url)).collect();
    let keys: Vec<_> = paths
        .iter()
        .filter(|p| valid.contains(*p))
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if keys.is_empty() {
        return Err("没有可读取的本地音频".into());
    }
    let msg = format!(
        "导入 {} 首 · 跳过 {} 条",
        keys.len(),
        list.omitted + list.entries.len() - keys.len()
    );
    let name = list.name.unwrap_or_else(|| {
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    Ok((
        State {
            roots: valid.into_iter().collect(),
            lists: vec![(name, keys)],
            ..Default::default()
        },
        msg,
    ))
}
fn export_list(dir: &Path, name: &str, tracks: &[TrackInfo]) -> Result<(State, String), String> {
    use std::io::Write;
    let entries: Vec<_> = tracks
        .iter()
        .filter(|t| t.source == TrackSource::Local && Path::new(&t.url).is_file())
        .map(|t| M3uWriteEntry {
            path: Path::new(&t.url),
            duration_ms: t.duration_ms,
            artist: &t.artist,
            title: &t.title,
        })
        .collect();
    if entries.is_empty() {
        return Err("歌单没有可导出的本地文件".into());
    }
    let text = write_m3u8(name, &entries, Some(dir));
    let stem: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"\/:*?"<>|"#.contains(*c))
        .take(60)
        .collect();
    let dest = dir.join(format!(
        "{}.m3u8",
        if stem.trim_matches([' ', '.']).is_empty() {
            "NeriPlayer"
        } else {
            &stem
        }
    ));
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法创建歌单")?;
    file.write_all(text.as_bytes()).map_err(|_| "写入失败")?;
    file.persist_noclobber(dest)
        .map_err(|_| "导出失败，请检查目录权限或同名文件")?;
    Ok((
        State::default(),
        format!("已导出 {} 首本地音乐", entries.len()),
    ))
}
impl Shell {
    pub(super) fn m3u(&mut self, export: bool, cx: &mut Context<Player>) {
        let mut selected = None;
        if export {
            let Some((name, keys)) = self.selected.and_then(|i| self.state.lists.get(i)) else {
                return;
            };
            let lookup: std::collections::HashMap<_, _> =
                self.tracks.iter().map(|t| (&t.url, t)).collect();
            selected = Some((
                name.clone(),
                keys.iter()
                    .filter_map(|key| lookup.get(key).copied().cloned())
                    .collect::<Vec<_>>(),
            ));
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: !export,
            directories: export,
            multiple: false,
            prompt: Some(
                if export {
                    "选择导出目录"
                } else {
                    "选择 M3U 或 M3U8"
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    match selected {
                        Some((name, t)) => export_list(&path, &name, &t),
                        None => read_list(&path),
                    }
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                match result {
                    Ok((data, msg)) => {
                        if !export {
                            let list = data.lists[0].1.clone();
                            merge(&mut s.state, data);
                            s.selected =
                                s.state.lists.iter().rposition(|(_, items)| items == &list);
                            s.save();
                            if s.loading {
                                s.rescan = true
                            } else {
                                s.scan(vec![], cx)
                            }
                        }
                        s.status = msg
                    }
                    Err(e) => s.status = e,
                }
                p.refresh();
                cx.notify()
            });
        })
        .detach();
    }
}
pub(super) fn verify(tracks: &[TrackInfo]) {
    let dir = tempfile::tempdir().unwrap();
    export_list(dir.path(), "Native", tracks).unwrap();
    assert!(export_list(dir.path(), "Native", tracks).is_err());
    let (restored, _) = read_list(&dir.path().join("Native.m3u8")).unwrap();
    assert_eq!(
        restored.lists[0].1,
        tracks
            .iter()
            .filter(|t| t.source == TrackSource::Local)
            .map(|t| t.url.clone())
            .collect::<Vec<_>>()
    );
    println!("PASS M3U8 local order, scan and no overwrite");
    let path = dir.path().join(db::DATABASE_FILE);
    assert!(snapshot(&path).is_err() && !path.exists());
    let db = db::UserDatabase::open(&path).unwrap();
    let v = serde_json::json!({"id":"netease:42","title":"Test","artist":"A","album":"B","durationMs":12000,"source":"netease","audioUrl":"https://example.invalid/expired"});
    let t = history_track(v.clone()).unwrap();
    let mut store = PlaylistStore::default();
    store.create("Test".to_string());
    store.playlists[0].tracks.push(t.clone());
    store.ensure_system_playlist(-1001, "Favorites");
    store.playlists[0].tracks.push(t);
    db.write(|tx| {
        neri_library::library::lyric_offsets::set(tx, "netease:42", -350)?;
        store.save_into(tx)?;
        play_history::replace(
            tx,
            &play_history::PlayHistory {
                entries: vec![play_history::HistoryEntry {
                    track: v,
                    played_at: 1,
                    resume_position_ms: None,
                }],
                ..Default::default()
            },
        )
    })
    .unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    let mut state = State::default();
    state.lists.push(("Test".into(), vec![]));
    for _ in 0..2 {
        merge(&mut state, snapshot(&path).unwrap().0);
    }
    assert_eq!(state.lists.len(), 2);
    assert_eq!(state.recent, ["netease:42"]);
    assert!(state.favorites.contains("netease:42"));
    assert_eq!(state.remote.len(), 1);
    assert_eq!(state.remote[0].url, "netease:42");
    assert_eq!(state.timing.songs["netease:42"], -350);
    state.timing.songs.insert("netease:42".into(), 700);
    merge(&mut state, snapshot(&path).unwrap().0);
    assert_eq!(state.timing.songs["netease:42"], 700);
    backup::verify(&state, dir.path());
    assert_eq!(std::fs::read(path).unwrap(), before);
    println!(
        "PASS read-only desktop SQLite import: originals unchanged, collision, dedup, favorites, recent and lyric offsets"
    );
}
