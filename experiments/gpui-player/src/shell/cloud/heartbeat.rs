use super::{Cloud, ERROR, NeteaseClient};
use neri_model::TrackInfo;
use neri_platform::api::netease::playmode::{
    LikedPlaylist, PLAYMODE_PAGE_SIZE, PlaymodeBatchStatus, collect_playmode_batch,
};
use std::sync::{Arc, Mutex};

const BATCH_SIZE: usize = 30;
const LOGIN: &str = "请先登录网易云音乐";
static LIKED_PLAYLIST: Mutex<Option<(u64, u64)>> = Mutex::new(None);

pub(in crate::shell) fn song_id(track: &TrackInfo) -> Option<u64> {
    // GPUI 的 url 对应原版带音源前缀的曲目 id。
    let (source, id) = track.url.split_once(':')?;
    if !source.eq_ignore_ascii_case("netease") || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    id.parse()
        .ok()
        .filter(|id| (1..=9_007_199_254_740_991).contains(id))
}

pub(in crate::shell) async fn fetch(
    anchor: TrackInfo,
    queued: Vec<TrackInfo>,
    api: Arc<NeteaseClient>,
    uid: u64,
) -> Result<Vec<TrackInfo>, &'static str> {
    let seed = song_id(&anchor).ok_or("心动模式仅支持网易云歌曲")?;
    let excluded = queued.iter().filter_map(song_id).collect();
    let cached = *LIKED_PLAYLIST.lock().map_err(|_| ERROR)?;
    let playlist = match cached {
        Some((owner, id)) if owner == uid => id,
        _ => match api.get_liked_playlist(uid).await.map_err(|_| ERROR)? {
            LikedPlaylist::Found(id) => {
                *LIKED_PLAYLIST.lock().map_err(|_| ERROR)? = Some((uid, id));
                id
            }
            LikedPlaylist::Missing => return Ok(Vec::new()),
            LikedPlaylist::Unavailable(PlaymodeBatchStatus::LoginRequired) => return Err(LOGIN),
            LikedPlaylist::Unavailable(_) => return Err(ERROR),
        },
    };
    let batch = collect_playmode_batch(seed, BATCH_SIZE, &excluded, |id| {
        api.get_playmode_intelligence(id, playlist, id, PLAYMODE_PAGE_SIZE)
    })
    .await;
    match batch.status {
        PlaymodeBatchStatus::Ok => Ok(Cloud {
            rows: batch.songs.iter().filter_map(super::entry).collect(),
            ..Default::default()
        }
        .tracks()),
        PlaymodeBatchStatus::Empty => Ok(Vec::new()),
        PlaymodeBatchStatus::LoginRequired => Err(LOGIN),
        PlaymodeBatchStatus::Failed => Err(ERROR),
    }
}
