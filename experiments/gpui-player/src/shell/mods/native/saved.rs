use super::*;
use explore::creator::{Follow, Snapshot};

pub(super) fn key(v: &Value) -> Result<String, CallError> {
    let id = v["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_whitespace))
        .ok_or("无效收藏编号")?;
    let kind = v["kind"].as_str().unwrap_or("");
    if !matches!(kind, "playlist" | "album" | "artist") {
        return Err("无效收藏类型".into());
    }
    let number = |x: &str| x.parse::<u64>().is_ok_and(|n| n > 0 && n.to_string() == x);
    Ok(match v["platform"].as_str() {
        Some("netease") if number(id) => format!("netease:{kind}:{id}"),
        Some("youtube")
            if id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')) =>
        {
            format!("youtube:{id}")
        }
        Some("bilibili") if kind == "artist" && number(id) => format!("uploader:{id}"),
        Some("bilibili") if kind == "playlist" => {
            match id.split(':').collect::<Vec<_>>().as_slice() {
                [n] if number(n) => format!("folder:{n}"),
                ["series" | "collection", m, n] if number(m) && number(n) => id.into(),
                _ => return Err("无效合集编号".into()),
            }
        }
        _ => return Err("不支持此收藏".into()),
    })
}
fn public(
    key: &str,
    artist: bool,
    name: &str,
    cover: &Option<String>,
    added: i64,
    creator: &str,
    len: usize,
) -> Value {
    let mut kind = if artist { "artist" } else { "playlist" };
    let (platform, id) = if let Some(id) = key.strip_prefix("youtube:") {
        (
            "youtube",
            if artist {
                id
            } else {
                id.strip_prefix("VL").unwrap_or(id)
            },
        )
    } else if let Some((k, id)) = key.strip_prefix("netease:").and_then(|x| x.split_once(':')) {
        kind = k;
        ("netease", id)
    } else {
        (
            "bilibili",
            key.strip_prefix("uploader:")
                .or_else(|| key.strip_prefix("folder:"))
                .unwrap_or(key),
        )
    };
    let cover = cover
        .as_deref()
        .filter(|x| x.starts_with("https://") || x.starts_with("http://"))
        .unwrap_or("");
    json!({"platform":platform,"id":id,"kind":kind,"title":name,"creator":creator,"coverUrl":cover,"songCount":len,"savedAt":added,"editable":false})
}
pub(super) fn handle(
    s: &mut Shell,
    r: &HostRequest,
    tracks: Option<Vec<TrackInfo>>,
) -> Result<Value, CallError> {
    let op = r.operation.as_str();
    let perm = if matches!(op, "library.save" | "library.unsave") {
        Permission::LibraryWrite
    } else {
        Permission::LibraryRead
    };
    if !s.mods.allowed(r, perm) {
        return Err(CallError::denied(perm));
    }
    let v: Value = serde_json::from_str(r.input.get()).map_err(|_| CallError::new("参数错误"))?;
    let artists = &mut s.state.followed_creators;
    let lists = &mut s.state.saved_playlists;
    if op == "library.saved" {
        if !v["kind"].is_null()
            && !matches!(v["kind"].as_str(), Some("artist" | "playlist" | "album"))
        {
            return Err("无效收藏类型".into());
        }
        let mut rows = artists
            .iter()
            .map(|a| public(&a.key, true, &a.name, &a.cover, a.added, "", 0))
            .chain(lists.iter().map(|a| {
                public(
                    &a.key,
                    false,
                    &a.name,
                    &a.cover,
                    a.added,
                    &a.creator,
                    a.tracks.len(),
                )
            }))
            .filter(|x| v["kind"].is_null() || v["kind"] == x["kind"])
            .collect::<Vec<_>>();
        rows.sort_by_key(|x| std::cmp::Reverse(x["savedAt"].as_i64()));
        return Ok(Value::Array(rows));
    }
    let key = key(&v)?;
    let artist = v["kind"] == "artist";
    let matches = |k: &str| {
        k == key
            || (!artist
                && k.strip_prefix("youtube:")
                    .and_then(|s| s.strip_prefix("VL"))
                    .is_some_and(|id| key == format!("youtube:{id}")))
    };
    let i = if artist {
        artists.iter().position(|a| matches(&a.key))
    } else {
        lists.iter().position(|a| matches(&a.key))
    };
    match op {
        "library.isSaved" => return Ok(json!(i.is_some())),
        "library.savedSongs" => {
            let i = i.ok_or("尚未收藏")?;
            return Ok(if artist {
                json!([])
            } else {
                Value::Array(lists[i].tracks.iter().map(share).collect())
            });
        }
        "library.unsave" => {
            if let Some(i) = i {
                if artist {
                    artists.remove(i);
                } else {
                    lists.remove(i);
                }
            }
        }
        "library.save" => {
            let name = text(&v, &["title"]);
            if name.trim().is_empty() || name.chars().count() > 200 {
                return Err("收藏名称错误".into());
            }
            let added = chrono::Utc::now().timestamp_millis();
            let cover = None;
            if artist {
                let item = Follow {
                    key,
                    name,
                    cover,
                    added,
                };
                if let Some(i) = i {
                    artists[i] = item
                } else {
                    artists.push(item)
                }
            } else {
                let item = Snapshot {
                    key,
                    name,
                    added,
                    cover,
                    creator: text(&v, &["creator"]),
                    youtube: v["platform"] == "youtube",
                    tracks: tracks.ok_or("未获取曲目")?,
                };
                if let Some(i) = i {
                    lists[i] = item
                } else {
                    lists.push(item)
                }
            }
        }
        _ => return Err("无效操作".into()),
    }
    s.save();
    Ok(Value::Null)
}
