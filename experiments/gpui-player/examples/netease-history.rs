//! Manual Windows integration check. Read-only unless explicitly asked to play once.
use neri_common::security;
use neri_platform::{
    api::netease::{client::NeteaseClient, scrobble::NeteaseScrobble},
    auth::{cookie_jar::inject_cookies, state::AuthState},
};
use neri_playback::player::PlayerEngine;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
type Check<T> = Result<T, &'static str>;

pub(crate) fn cached() -> Check<(u64, u64, PathBuf)> {
    let db = rusqlite::Connection::open_with_flags(
        dirs::data_dir()
            .ok_or("data")?
            .join("NeriPlayer/neri_user_data.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|_| "database")?;
    let root = dirs::data_local_dir()
        .ok_or("local")?
        .join("moe.ouom.neriplayer.desktop/playback-audio");
    let mut stmt=db.prepare("SELECT track_payload_json FROM play_history WHERE source='netease' ORDER BY played_at DESC LIMIT 500").map_err(|_|"history")?;
    for row in stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|_| "rows")?
        .flatten()
    {
        let Ok(v) = serde_json::from_str::<Value>(&row) else {
            continue;
        };
        let Some(id) = v["id"]
            .as_u64()
            .or_else(|| v["id"].as_str()?.rsplit([':', '-']).next()?.parse().ok())
        else {
            continue;
        };
        for quality in ["hires", "lossless", "exhigh", "higher", "standard"] {
            let hash = format!("{:x}", Sha256::digest(format!("netease-{id}-{quality}")));
            let dir = root.join(&hash[..2]);
            let Ok(marker) = std::fs::read_to_string(dir.join(format!("{hash}.ready"))) else {
                continue;
            };
            let parts: Vec<_> = marker.trim().split(':').collect();
            if let ["v2", size, digest, file] = parts.as_slice()
                && file.starts_with(&hash)
                && file.ends_with(".audio")
                && !file.contains(['/', '\\'])
                && let Ok(data) = std::fs::read(dir.join(file))
                && data.len().to_string() == *size
                && format!("{:x}", Sha256::digest(data)) == *digest
            {
                return Ok((
                    id,
                    v["durationMs"].as_u64().ok_or("duration")?,
                    dir.join(file),
                ));
            }
        }
    }
    Err("no verified local NetEase cache")
}
pub(crate) async fn recent(api: &NeteaseClient, id: u64) -> Check<u64> {
    let data = api
        .get_recent_play_songs(1000)
        .await
        .map_err(|_| "recent request")?;
    let rows = data["data"]["list"].as_array().ok_or("recent schema")?;
    if rows.is_empty()
        || !rows
            .iter()
            .any(|v| v["data"]["id"].is_u64() && v["playTime"].is_u64())
    {
        return Err("recent timestamps");
    }
    Ok(rows
        .iter()
        .filter(|v| v["data"]["id"] == id)
        .filter_map(|v| v["playTime"].as_u64())
        .max()
        .unwrap_or(0))
}
pub(crate) async fn login() -> Check<(NeteaseClient, u64)> {
    let raw = security::get_secret(security::AUTH_STATE_KEY)
        .map_err(|_| "local credentials")?
        .ok_or("no session")?;
    let auth = serde_json::from_str::<AuthState>(&raw)
        .map_err(|_| "auth schema")?
        .netease
        .filter(|a| a.has_login())
        .ok_or("no login")?;
    let jar = Arc::new(reqwest::cookie::Jar::default());
    inject_cookies(&jar, &auth.cookies);
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(18))
        .cookie_provider(jar.clone())
        .build()
        .map_err(|_| "http")?;
    let api = NeteaseClient::new(&http).with_cookie_jar(jar);
    let profile = api.get_user_account().await.map_err(|_| "profile")?;
    let uid = profile["profile"]["userId"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("expired")?;
    if Some(uid) != auth.user_id {
        return Err("account mismatch");
    }
    println!("PASS live account matches cached session");
    Ok((api, uid))
}
#[tokio::main]
async fn main() -> Check<()> {
    if std::env::args().nth(1).as_deref() == Some("--clock") {
        let (_, _, path) = cached()?;
        let mut engine = PlayerEngine::new();
        engine.set_volume(0.02);
        engine
            .play_file(path.to_str().ok_or("path")?, 0)
            .map_err(|_| "open")?;
        std::thread::sleep(Duration::from_secs(1));
        let start = Instant::now();
        let pos = engine.position_ms();
        std::thread::sleep(Duration::from_secs(6));
        println!(
            "clock initial={pos}ms delta={}ms wall={}ms underruns={}",
            engine.position_ms() - pos,
            start.elapsed().as_millis(),
            neri_playback::player::start_gate::take_underruns()
        );
        engine.stop();
        return Ok(());
    }
    let (api, _) = login().await?;
    let account = api.comment_account().ok_or("account")?;
    let (id, ms, path) = cached()?;
    let before = recent(&api, id).await?;
    println!("PASS verified audio cache and recent baseline time={before}");
    if std::env::args().nth(1).as_deref() != Some("--play-once") {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    if now.saturating_sub(before) < 60000 {
        return Err("recently played");
    }
    let mut engine = PlayerEngine::new();
    engine.set_volume(0.03);
    engine
        .play_file(path.to_str().ok_or("path")?, 0)
        .map_err(|_| "open")?;
    let start = Instant::now();
    while engine.position_ms() < 6000 && start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(40));
    }
    let pos = engine.position_ms();
    println!(
        "PCM position={pos}ms wall={}ms duration={}ms",
        start.elapsed().as_millis(),
        engine.duration_ms
    );
    engine.pause();
    engine.stop();
    if pos < 6000 || pos >= ms || start.elapsed().as_millis() + 200 < u128::from(pos) {
        return Err("playback");
    }
    println!("PASS native PCM position={pos}ms");
    let listen = NeteaseScrobble::new(id, pos / 1000, ms / 1000, false).map_err(|_| "listen")?;
    if !api
        .scrobble(
            &listen,
            &account,
            &std::env::var("COMPUTERNAME").map_err(|_| "device")?,
            false,
        )
        .await
        .map_err(|_| "upload")?
    {
        return Err("session changed");
    }
    println!("PASS scrobble accepted once");
    for delay in [2, 5, 10, 20, 30] {
        tokio::time::sleep(Duration::from_secs(delay)).await;
        if let Ok(after) = recent(&api, id).await
            && after > before
            && after >= now.saturating_sub(5000)
        {
            println!("PASS same song server playTime advanced to {after}");
            return Ok(());
        }
    }
    Err("server update not observed")
}
