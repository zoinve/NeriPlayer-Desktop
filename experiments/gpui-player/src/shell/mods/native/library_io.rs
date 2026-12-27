use super::*;
use downloads::Origin;

pub(super) enum Batch {
    Start(Vec<TrackInfo>),
    Remove(Vec<(PathBuf, Origin)>),
}
fn label(t: &TrackInfo) -> String {
    format!("{} · {}", t.title, t.artist)
}
impl Batch {
    pub(super) fn prompt(&self) -> (&'static str, String, &'static str) {
        match self {
            Self::Start(ts) => (
                "下载这些歌曲？",
                format!(
                    "共 {} 首\n{}",
                    ts.len(),
                    ts.iter().map(label).collect::<Vec<_>>().join("\n")
                ),
                "下载",
            ),
            Self::Remove(ts) => (
                "删除已下载的文件？",
                format!(
                    "共 {} 首 · 将从设备删除\n{}",
                    ts.len(),
                    ts.iter()
                        .map(|(_, v)| label(&v.track))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                "删除",
            ),
        }
    }
    pub(super) fn apply(
        self,
        p: &mut Player,
        cx: &mut Context<Player>,
    ) -> Result<Value, CallError> {
        let s = p.shell.as_mut().unwrap();
        match self {
            Self::Start(mut ts) => {
                if s.destination().is_none() {
                    return Err("请先设置下载目录".into());
                }
                ts.retain(|t| !s.downloads.active(t) && !present(s, t));
                let n = ts.len();
                if n > 0 {
                    p.queue_downloads(ts, cx)
                }
                Ok(json!(n))
            }
            Self::Remove(files) => {
                let mut n = 0;
                for (path, v) in files {
                    if s.state.downloaded.contains(&path)
                        && v.matches(&path)
                        && s.state
                            .download_origins
                            .get(&path)
                            .is_some_and(|a| a.track.url == v.track.url && a.modified == v.modified)
                        && std::fs::remove_file(&path).is_ok()
                    {
                        s.state.downloaded.retain(|x| x != &path);
                        s.state.download_origins.remove(&path);
                        s.files.metadata.remove(&path);
                        n += 1;
                    }
                }
                if n == 0 {
                    return Err("文件已变更或无法删除".into());
                }
                s.save();
                if s.loading {
                    s.rescan = true
                } else {
                    s.scan(vec![], cx)
                }
                Ok(json!(n))
            }
        }
    }
}
fn files(s: &Shell) -> impl Iterator<Item = (&PathBuf, &Origin)> {
    s.state
        .downloaded
        .iter()
        .filter_map(|p| Some((p, s.state.download_origins.get(p)?)))
}
fn present(s: &Shell, t: &TrackInfo) -> bool {
    files(s).any(|(p, v)| v.track.source == t.source && v.track.id == t.id && v.matches(p))
}
pub(super) fn pick(s: &Shell, owner: &str, v: &Value) -> Result<TrackInfo, CallError> {
    let source = v["source"].as_str().unwrap_or(owner);
    let id = text(v, &["id"]);
    let digits = || {
        id.parse::<u64>()
            .is_ok_and(|n| n > 0 && n.to_string() == id && id.len() <= 18)
    };
    let (kind, id, url) = match source {
        "netease" if digits() => (TrackSource::Netease, id.clone(), format!("netease:{id}")),
        "youtube"
            if (6..=20).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
        {
            (TrackSource::Youtube, id.clone(), format!("youtube:{id}"))
        }
        "bilibili"
            if digits()
                || id.starts_with("BV")
                    && id.len() == 12
                    && id.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            (TrackSource::Bilibili, id.clone(), format!("bilibili:{id}"))
        }
        "server" => {
            return s
                .tracks
                .iter()
                .chain(files(s).map(|(_, o)| &o.track))
                .find(|t| t.source == TrackSource::Subsonic && share(t)["id"] == id)
                .cloned()
                .ok_or_else(|| "服务器歌曲不存在".into());
        }
        _ if source == owner => {
            let song = ModSongRef {
                mod_id: owner.into(),
                song_id: id,
            };
            if ModSongRef::from_track_id(&song.track_id()).is_none() {
                return Err("歌曲编号错误".into());
            }
            (TrackSource::Mod, song.track_id(), song.media_uri())
        }
        _ => return Err("无效歌曲、本地文件或其他模组的音源".into()),
    };
    let title = text(v, &["title"]);
    if title.trim().is_empty() {
        return Err("缺少曲名".into());
    }
    Ok(TrackInfo {
        id,
        url,
        source: kind,
        title,
        artist: text(v, &["artist"]),
        album: text(v, &["album"]),
        duration_ms: v["durationMs"].as_u64().unwrap_or_default(),
        added_at: 0,
        sync_payload: None,
        playlist_key: None,
        cover_url: None,
    })
}
fn prepare(s: &Shell, r: &HostRequest) -> Result<Result<Value, Batch>, CallError> {
    let op = r.operation.as_str();
    let write = matches!(op, "downloads.start" | "downloads.delete");
    let perm = if write {
        Permission::DownloadsWrite
    } else {
        Permission::DownloadsRead
    };
    if !s.mods.allowed(r, perm) {
        return Err(CallError::denied(perm));
    }
    let input: Value =
        serde_json::from_str(r.input.get()).map_err(|_| CallError::new("参数错误"))?;
    if op == "downloads.list" {
        let query: String = text(&input, &["query"])
            .trim()
            .to_lowercase()
            .chars()
            .take(200)
            .collect();
        let after = input["after"].as_u64().unwrap_or(0) as usize;
        let limit = input["limit"].as_u64().unwrap_or(100).clamp(1, 500) as usize;
        let mut total = 0u64;
        let mut count = 0;
        let mut items = vec![];
        for (p, o) in files(s) {
            if ![&o.track.title, &o.track.artist, &o.track.album]
                .iter()
                .any(|v| v.to_lowercase().contains(&query))
                || !o.matches(p)
            {
                continue;
            }
            if count >= after && items.len() < limit {
                items.push(json!({"song":share(&o.track),"format":p.extension().and_then(|v|v.to_str()).unwrap_or(""),"sizeBytes":o.bytes,"downloadedAt":o.modified.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis()}))
            }
            total += o.bytes;
            count += 1;
        }
        let end = after.saturating_add(limit);
        return Ok(Ok(
            json!({"items":items,"songs":count,"sizeBytes":total,"next":(end<count).then_some(end)}),
        ));
    }
    let rows = input["songs"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= if op == "downloads.start" { 200 } else { 500 })
        .ok_or("曲目数量错误")?;
    let mut ts = rows
        .iter()
        .map(|v| pick(s, &r.mod_id, v))
        .collect::<Result<Vec<_>, _>>()?;
    if op == "downloads.has" {
        return Ok(Ok(json!(
            ts.iter().map(|t| present(s, t)).collect::<Vec<_>>()
        )));
    }
    if !write {
        return Err("下载操作不存在".into());
    }
    let mut seen = HashSet::new();
    ts.retain(|t| seen.insert(t.url.clone()));
    if op == "downloads.start" {
        ts.retain(|t| !present(s, t) && !s.downloads.active(t));
        if !ts.is_empty() {
            return Ok(Err(Batch::Start(ts)));
        }
    } else {
        let found: Vec<_> = files(s)
            .filter(|(p, o)| seen.contains(&o.track.url) && o.matches(p))
            .map(|(p, o)| (p.clone(), o.clone()))
            .collect();
        if !found.is_empty() {
            return Ok(Err(Batch::Remove(found)));
        }
    }
    Ok(Ok(json!(0)))
}
pub(super) fn handle(s: &mut Shell, (r, reply): Request) {
    let result = match prepare(s, &r) {
        Ok(Ok(value)) => Ok(neri_mod::json::json(&value)),
        Ok(Err(b)) if s.mods.question.is_none() => {
            s.mods.question_id += 1;
            s.mods.question = Some(Question {
                sink: Default::default(),
                request: (r, reply),
                decision: Decision::Files(b),
                permission: Permission::DownloadsWrite,
            });
            return;
        }
        Ok(Err(_)) => Err("正在等待其他答复".into()),
        Err(e) => Err(e),
    };
    let _ = reply.send(result);
}
