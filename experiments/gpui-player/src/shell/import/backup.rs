use super::*;
use neri_library::sync::{manager, models::*, serializer};
use std::{
    collections::HashMap,
    io::{Read, Write},
};

pub(super) fn encode(state: &State) -> SyncData {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let lookup: HashMap<_, _> = state.remote.iter().map(|t| (&t.url, t)).collect();
    let song = |key: &String| {
        let mut t = (*lookup.get(key)?).clone();
        if t.source == TrackSource::Local {
            return None;
        }
        if t.source != TrackSource::Subsonic {
            t.id = key.split(':').take(2).collect::<Vec<_>>().join(":");
        }
        if t.source == TrackSource::Bilibili {
            if let Some(cid) = key.split(':').nth(2).and_then(|v| v.parse::<u64>().ok()) {
                t.album = format!("Bilibili|{cid}");
            }
        }
        t.sync_payload = None;
        t.cover_url = None;
        let mut song = manager::track_to_sync_song(&t);
        song.user_lyric_offset_ms = state.timing.songs.get(key).copied().unwrap_or(0) as i64;
        Some(song)
    };
    let mut data = SyncData {
        last_modified: stamp,
        device_name: "NeriPlayer GPUI".into(),
        ..Default::default()
    };
    let mut favorites: Vec<_> = state.favorites.iter().cloned().collect();
    favorites.sort();
    for (i, (name, keys)) in std::iter::once((&"我喜欢的音乐".to_string(), &favorites))
        .chain(state.lists.iter().map(|(n, k)| (n, k)))
        .enumerate()
    {
        let songs = keys
            .iter()
            .filter_map(song)
            .enumerate()
            .map(|(n, mut s)| {
                s.added_at = stamp - n as i64;
                s
            })
            .collect();
        data.playlists.push(SyncPlaylist {
            id: if i == 0 {
                "-1001".into()
            } else {
                (stamp + i as i64).to_string()
            },
            name: name.clone(),
            songs,
            created_at: stamp,
            modified_at: stamp,
            is_deleted: false,
            song_order_version: DISPLAY_ORDER_SONG_ORDER_VERSION,
        });
    }
    data.recent_plays = state
        .recent
        .iter()
        .filter_map(|key| song(key).map(|s| (key, s)))
        .map(|(key, song)| SyncRecentPlay {
            song_id: song.id.clone(),
            song,
            played_at: state.played_at.get(key).copied().unwrap_or(0),
            device_id: String::new(),
            resume_position_ms: 0,
        })
        .collect();
    data
}
fn decode(bytes: &[u8]) -> Result<(State, usize), String> {
    let data = serializer::deserialize(bytes).map_err(|_| "无法读取备份格式或文件超限")?;
    convert(data)
}
pub(super) fn convert(mut data: SyncData) -> Result<(State, usize), String> {
    let mut state = State::default();
    let mut skipped = 0;
    let mut seen = HashSet::new();
    let mut collect = |s: &SyncSong| {
        let mut t = manager::sync_song_to_track_pub(s);
        if t.source == TrackSource::Local {
            skipped += 1;
            return None;
        }
        if t.source == TrackSource::Bilibili {
            if let Some(cid) = s
                .sub_audio_id
                .as_deref()
                .and_then(|v| v.parse::<u64>().ok())
            {
                t.album = format!("Bilibili|{cid}");
            }
        }
        t.cover_url = None;
        let Some(t) = normalize(t) else {
            skipped += 1;
            return None;
        };
        let key = t.url.clone();
        if seen.insert(key.clone()) {
            state.remote.push(t)
        }
        if s.user_lyric_offset_ms != 0 {
            state
                .timing
                .songs
                .entry(key.clone())
                .or_insert(s.user_lyric_offset_ms.clamp(-30000, 30000) as i32);
        }
        Some(key)
    };
    for list in data
        .playlists
        .into_iter()
        .filter(|l| !l.is_deleted && l.id != "-1002")
    {
        let keys: Vec<_> = list
            .normalized_for_display_order()
            .songs
            .iter()
            .filter_map(&mut collect)
            .collect();
        if list.id == "-1001" {
            state.favorites.extend(keys)
        } else {
            state.lists.push((list.name, keys))
        }
    }
    data.recent_plays
        .sort_by_key(|r| std::cmp::Reverse(r.played_at));
    for r in data.recent_plays {
        if let Some(k) = collect(&r.song) {
            if !state.recent.contains(&k) {
                state.played_at.insert(k.clone(), r.played_at);
                state.recent.push(k);
            }
            if state.recent.len() >= 200 {
                break;
            }
        }
    }
    Ok((state, skipped))
}
fn write(dir: &Path, data: &SyncData, compressed: bool) -> Result<(), String> {
    let bytes = serializer::serialize(data, compressed).map_err(|_| "备份超限或序列化失败")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法创建文件")?;
    file.write_all(&bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "备份写入失败")?;
    file.persist_noclobber(dir.join(serializer::get_filename(compressed)))
        .map_err(|_| "保存失败，请选择没有同名备份的目录")?;
    Ok(())
}
fn read(path: &Path) -> Result<(State, usize), String> {
    let mut bytes = vec![];
    if !path.is_file() {
        return Err("请选择备份文件".into());
    }
    std::fs::File::open(path)
        .and_then(|f| f.take(12 * 1024 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|_| "文件读取失败")?;
    decode(&bytes)
}
fn fetch(
    github: bool,
    target: String,
    user: String,
    secret: String,
) -> Result<(State, usize), String> {
    use neri_library::sync::cloud;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "网络初始化失败")?;
    let client = crate::shell::http()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "网络初始化失败")?;
    let data = if github {
        let (owner, repo) = target.split_once('/').ok_or("格式应为 所有者/仓库")?;
        for part in [owner, repo] {
            if part.is_empty()
                || part == "."
                || part == ".."
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            {
                return Err("仓库名无效".into());
            }
        }
        runtime.block_on(cloud::preview_github(
            &client,
            &GitHubSyncConfig {
                token: secret,
                owner: owner.into(),
                repo: repo.into(),
                ..Default::default()
            },
        ))
    } else {
        let url = reqwest::Url::parse(&target).map_err(|_| "地址无效")?;
        if url.scheme() != "https"
            && !(url.scheme() == "http" && url.host_str() == Some("127.0.0.1"))
        {
            return Err("请使用 HTTPS".into());
        }
        runtime.block_on(cloud::preview_webdav(
            &client,
            &WebDavSyncConfig {
                server_url: target,
                username: user,
                password: secret,
                ..Default::default()
            },
        ))
    }
    .map_err(|_| "读取失败，请检查地址、权限和备份完整性")?
    .ok_or("未找到远程备份")?;
    convert(data)
}
impl Preview {
    pub(in crate::shell) fn remote(
        &mut self,
        github: bool,
        secret: String,
        cx: &mut Context<Player>,
    ) {
        if self.loading {
            return;
        }
        let target = std::mem::take(&mut self.target);
        let user = std::mem::take(&mut self.user);
        *self = Preview {
            loading: true,
            ..Default::default()
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { fetch(github, target, user, secret) })
                .await;
            let _ = this.update(cx, |p, cx| {
                let preview = &mut p.shell.as_mut().unwrap().import;
                preview.loading = false;
                preview.message = match result {
                    Err(e) => e,
                    Ok((state, skipped)) => {
                        let msg = format!(
                            "远程只读 · {} 个歌单 · {} 首喜欢 · {} 条历史 · 跳过 {} 条",
                            state.lists.len(),
                            state.favorites.len(),
                            state.recent.len(),
                            skipped
                        );
                        preview.pending = Some(state);
                        msg
                    }
                };
                cx.notify()
            });
        })
        .detach();
    }
}
impl Shell {
    pub(in crate::shell) fn backup(&mut self, format: Option<bool>, cx: &mut Context<Player>) {
        if self.import.loading {
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: format.is_none(),
            directories: format.is_some(),
            multiple: false,
            prompt: Some(
                if format.is_some() {
                    "选择备份目录"
                } else {
                    "选择 NeriPlayer 备份"
                }
                .into(),
            ),
        });
        let export = format.map(|c| (encode(&self.state), c));
        self.import = Preview {
            loading: true,
            ..Default::default()
        };
        cx.spawn(async move |this, cx| {
            let path = dialog
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|p| p.into_iter().next());
            let result = cx
                .background_executor()
                .spawn(async move {
                    let path = path.ok_or("已取消")?;
                    match export {
                        Some((data, c)) => write(&path, &data, c).map(|_| None),
                        None => read(&path).map(Some),
                    }
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let preview = &mut p.shell.as_mut().unwrap().import;
                preview.loading = false;
                preview.message = match result {
                    Err(e) => e,
                    Ok(None) => format!("已导出 {}", serializer::get_filename(format.unwrap())),
                    Ok(Some((state, skipped))) => {
                        let msg = format!(
                            "{} 个歌单 · {} 首喜欢 · {} 条历史 · 跳过 {} 条",
                            state.lists.len(),
                            state.favorites.len(),
                            state.recent.len(),
                            skipped
                        );
                        preview.pending = Some(state);
                        msg
                    }
                };
                cx.notify()
            });
        })
        .detach()
    }
}
pub(super) fn verify(state: &State, dir: &Path) {
    if let Some(port) = std::env::var("NERI_TEST_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
    {
        let (remote, skipped) = fetch(
            false,
            format!("http://127.0.0.1:{port}/backup"),
            "fixture".into(),
            "test".into(),
        )
        .unwrap();
        assert_eq!(skipped, 0);
        assert!(remote.favorites.contains("netease:99"));
        assert!(fetch(true, "bad/../name".into(), String::new(), String::new()).is_err());
        println!(
            "PASS read-only WebDAV fallback, authenticated GET, remote likes and invalid repo guard"
        );
    }
    let mut data = encode(state);
    let mut other = data.playlists[0].songs[0].clone();
    other.id = "43".into();
    other.audio_id = Some("43".into());
    other.added_at += 1;
    data.playlists.last_mut().unwrap().songs.push(other);
    for c in [false, true] {
        write(dir, &data, c).unwrap();
        assert!(write(dir, &data, c).is_err());
        let (out, skipped) = read(&dir.join(serializer::get_filename(c))).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(out.lists.last().unwrap().1, ["netease:43", "netease:42"]);
        assert_eq!(out.favorites, state.favorites);
        assert_eq!(out.recent, state.recent);
        assert_eq!(out.played_at, state.played_at);
        assert_eq!(out.timing.songs["netease:42"], 700);
    }
    assert!(decode(b"not a backup").is_err());
    println!(
        "PASS NeriPlayer JSON + gzip protobuf backup: order, likes, history, offsets and no overwrite"
    )
}
