use super::*;
mod view;
use neri_model::{ServerSongRef, server_song::ServerResourceKind};
use neri_platform::api::subsonic::resource;
use std::{
    io::Write,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
pub(super) use view::{Files, Op, metadata};
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Origin {
    pub track: TrackInfo,
    pub bytes: u64,
    pub modified: std::time::SystemTime,
}
impl Origin {
    pub fn matches(&self, path: &Path) -> bool {
        path.symlink_metadata().is_ok_and(|m| {
            m.is_file() && m.len() == self.bytes && m.modified().ok() == Some(self.modified)
        })
    }
}

#[derive(Default)]
pub(super) struct Jobs(Vec<Job>);
struct Job {
    track: TrackInfo,
    dir: PathBuf,
    stop: Arc<AtomicBool>,
    waiting: bool,
    running: bool,
    completed: bool,
    progress: Option<f32>,
    from: f32,
    updated: std::time::Instant,
    hidden: bool,
    status: String,
}
impl Jobs {
    pub(super) fn active(&self, t: &TrackInfo) -> bool {
        self.0
            .iter()
            .any(|j| (j.running || j.waiting) && j.track.source == t.source && j.track.id == t.id)
    }
    pub(super) fn busy(&self) -> bool {
        self.0.iter().any(|j| j.running || j.waiting)
    }
    pub fn cancel(&mut self, i: usize) {
        if let Some(job) = self.0.get_mut(i).filter(|j| j.running || j.waiting) {
            job.stop.store(true, Ordering::Release);
            job.waiting = false;
            job.status = if job.running {
                "正在取消"
            } else {
                "已取消"
            }
            .into();
        }
    }
    pub fn cancel_all(&mut self) {
        for i in 0..self.0.len() {
            self.cancel(i);
        }
    }
}
impl Drop for Jobs {
    fn drop(&mut self) {
        for job in &self.0 {
            job.stop.store(true, Ordering::Release);
        }
    }
}
impl Shell {
    pub(super) fn destination(&self) -> Option<PathBuf> {
        self.state.download_dir.clone().or_else(|| {
            dirs::audio_dir()
                .or_else(dirs::download_dir)
                .map(|p| p.join("NeriPlayer"))
        })
    }
}

fn publish(
    mut tmp: tempfile::NamedTempFile,
    dir: &Path,
    title: &str,
    ext: &str,
    stop: &AtomicBool,
) -> Result<PathBuf, String> {
    let title: String = title
        .chars()
        .filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c))
        .take(72)
        .collect();
    let title = title.trim_matches(['.', ' ']);
    let title = if title.is_empty() { "Audio" } else { title };
    if ![
        "flac", "mp3", "aac", "wav", "m4a", "ogg", "opus", "alac", "aiff", "ape", "wma",
    ]
    .contains(&ext)
    {
        return Err("不支持此格式".into());
    }
    for n in 0..1000 {
        if stop.load(Ordering::Acquire) {
            return Err("已取消".into());
        }
        let name = if n == 0 {
            format!("{title}.{ext}")
        } else {
            format!("{title} ({n}).{ext}")
        };
        let path = dir.join(name);
        match tmp.persist_noclobber(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(_) => return Err("保存文件失败".into()),
        }
    }
    Err("同名文件过多".into())
}

struct Format {
    template: String,
    tags: bool,
    standard: bool,
    lines: Option<Arc<Vec<neri_library::lyrics::parser::LyricLine>>>,
    source: usize,
    words: bool,
}
fn filename(
    t: &TrackInfo,
    template: &str,
) -> (String, neri_library::download_metadata::DownloadMetadata) {
    use neri_library::{download_metadata::DownloadMetadata, downloads::DownloadedTrack};
    use sha2::{Digest, Sha256};
    let source = format!("{:?}", t.source).to_ascii_lowercase();
    let metadata = DownloadMetadata::for_track(&DownloadedTrack {
        id: t.id.clone(),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        duration_ms: t.duration_ms,
        cover_url: t.cover_url.clone(),
        source: source.clone(),
        file_path: String::new(),
        file_size: 0,
        downloaded_at: 0,
    });
    let audio = t.id.split_once(':').map_or(t.id.as_str(), |(_, v)| v);
    let sub = t
        .album
        .strip_prefix("Bilibili|")
        .and_then(|v| v.split('|').next())
        .unwrap_or("");
    let id = metadata
        .song_id
        .map(|v| v.to_string())
        .unwrap_or_else(|| audio.into());
    let hash = format!(
        "{:x}",
        Sha256::digest(metadata.stable_key.as_deref().unwrap_or(&t.id).as_bytes())
    );
    let mut name = template.to_owned();
    for (key, value) in [
        ("title", t.title.as_str()),
        ("artist", &t.artist),
        ("album", metadata.album.as_deref().unwrap_or("")),
        (
            "source",
            if source == "youtube" {
                "youtubeMusic"
            } else {
                &source
            },
        ),
        ("id", &id),
        ("audioId", audio),
        ("subAudioId", sub),
        ("hash", &hash[..12]),
    ] {
        name = name
            .replace(&format!("%{key}%"), value)
            .replace(&format!("{{{key}}}"), value)
            .chars()
            .take(512)
            .collect();
    }
    (name, metadata)
}
async fn transfer(
    dir: PathBuf,
    t: TrackInfo,
    stop: Arc<AtomicBool>,
    progress: async_channel::Sender<(String, Option<f32>)>,
    remote: Option<(reqwest::Client, Vec<String>, String)>,
    fmt: Format,
) -> Result<PathBuf, String> {
    let (mut res, ext, expected, duration) = if let Some((client, urls, origin)) = remote {
        let mut response = None;
        for url in urls {
            if stop.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            let timeout = Duration::from_secs(600);
            let result = if t.source == neri_model::TrackSource::Mod {
                neri_platform::api::mod_media::get(&url, |r| r.timeout(timeout))
                    .await
                    .ok()
            } else {
                let mut req = client.get(url).timeout(timeout);
                if !origin.is_empty() {
                    req = req.header(reqwest::header::REFERER, &origin)
                }
                req.send().await.ok()
            };
            if result
                .as_ref()
                .is_some_and(|r| r.status() == reqwest::StatusCode::OK)
            {
                response = result;
                break;
            }
        }
        let res = response.ok_or("下载请求失败或地址未授权")?;
        let ext = match res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
        {
            "audio/wav" | "audio/x-wav" => "wav",
            "audio/mpeg" => "mp3",
            "audio/flac" | "audio/x-flac" => "flac",
            "audio/mp4" | "video/mp4" => "m4a",
            "audio/ogg" => "ogg",
            "audio/aac" => "aac",
            _ => res.url().path().rsplit('.').next().unwrap_or(""),
        }
        .to_ascii_lowercase();
        (res, ext, None, t.duration_ms)
    } else {
        let song = ServerSongRef::from_track_id(&t.id).ok_or("歌曲编号无效")?;
        let details = server::bound(&song)?
            .audio_details(&song, true)
            .await
            .map_err(|_| "无法读取原文件信息")?;
        let ext = details
            .suffix
            .ok_or("服务器未提供格式")?
            .to_ascii_lowercase();
        let url = song.resource_url(ServerResourceKind::Download);
        let http = routing::stream(&t.source)
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "网络初始化失败")?;
        let res = resource::get_server(&http, &url, |r| r)
            .await
            .map_err(|_| "下载请求失败")?;
        (
            res,
            ext,
            details.size,
            details.duration_ms.unwrap_or(t.duration_ms),
        )
    };
    std::fs::create_dir_all(&dir).map_err(|_| "无法创建目录")?;
    let dir = dir.canonicalize().map_err(|_| "下载目录不可用")?;
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(|_| "无法建立临时文件")?;
    let size = expected.filter(|v| *v > 0).or_else(|| res.content_length());
    let mut total = 0u64;
    let mut tick = std::time::Instant::now();
    while let Some(bytes) = res.chunk().await.map_err(|_| "传输中断")? {
        if stop.load(Ordering::Acquire) {
            return Err("已取消".into());
        }
        total += bytes.len() as u64;
        if total > size.unwrap_or(8 << 30) {
            return Err("文件长度异常".into());
        }
        file.write_all(&bytes).map_err(|_| "写入失败")?;
        if tick.elapsed() > Duration::from_millis(180) {
            let received = total as f64 / 1048576.;
            let text = match size.filter(|&v| v > 0) {
                Some(v) => format!("{:.0}% · {received:.1} MiB", total as f64 * 100. / v as f64),
                None => format!("{received:.1} MiB"),
            };
            let _ = progress.try_send((
                text,
                size.filter(|&v| v > 0).map(|v| total as f32 / v as f32),
            ));
            tick = std::time::Instant::now();
        }
    }
    file.flush().map_err(|_| "写入失败")?;
    neri_library::downloads::validate_download_audio(file.path(), size, None, duration, &stop)
        .map_err(|_| {
            if stop.load(Ordering::Acquire) {
                "已取消"
            } else {
                "音频完整性检查失败"
            }
        })?;
    let (name, mut meta) = filename(&t, &fmt.template);
    if fmt.tags && !stop.load(Ordering::Acquire) {
        use neri_library::download_metadata as tags;
        let _ = progress.try_send(("正在写入元数据".into(), Some(1.)));
        let mut lines = fmt.lines;
        if lines.is_none() && t.source == neri_model::TrackSource::Netease {
            lines = tokio::task::spawn_blocking(move || {
                matching::automatic(&t, fmt.source, fmt.words).map(|v| v.lines)
            })
            .await
            .ok()
            .flatten();
        }
        if let Some(lines) = lines {
            meta.original_lyric = tags::original_lyrics(&lines);
            meta.original_romanized_lyric = tags::romanized_lyrics(&lines);
        }
        file = tags::prepare_audio_tags(file.path(), &meta, fmt.standard)
            .map_err(|_| "写入标签失败，请关闭写入元数据后重试")?;
        neri_library::downloads::validate_download_audio(file.path(), None, None, duration, &stop)
            .map_err(|_| "标签写入后音频校验失败")?;
    }
    publish(file, &dir, &name, &ext, &stop)
}
impl Player {
    pub fn retry_download(&mut self, i: usize, cx: &mut Context<Self>) {
        let jobs = &mut self.shell.as_mut().unwrap().downloads.0;
        let Some(job) = jobs.get(i) else { return };
        if job.completed
            || jobs.iter().any(|j| {
                (j.running || j.waiting)
                    && j.track.source == job.track.source
                    && j.track.id == job.track.id
            })
        {
            return;
        }
        jobs[i].waiting = true;
        jobs[i].progress = None;
        jobs[i].from = 0.;
        jobs[i].status = "等待中".into();
        jobs[i].stop = Arc::new(AtomicBool::new(false));
        self.schedule_downloads(cx);
    }
    pub fn queue_downloads(&mut self, tracks: Vec<TrackInfo>, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let Some(dir) = s.destination() else {
            s.status = "请先设置下载目录".into();
            return;
        };
        let mut active: HashSet<_> = s
            .downloads
            .0
            .iter()
            .filter(|j| j.running || j.waiting)
            .map(|j| j.track.url.clone())
            .collect();
        let before = s.downloads.0.len();
        for track in tracks {
            if matches!(
                track.source,
                neri_model::TrackSource::Local | neri_model::TrackSource::Qq
            ) || !active.insert(track.url.clone())
            {
                continue;
            }
            s.downloads.0.push(Job {
                track,
                dir: dir.clone(),
                stop: Arc::new(AtomicBool::new(false)),
                running: false,
                completed: false,
                progress: None,
                from: 0.,
                updated: std::time::Instant::now(),
                hidden: false,
                waiting: true,
                status: "等待中".into(),
            });
        }
        let count = s.downloads.0.len() - before;
        s.status = if count == 0 {
            "歌曲已在下载队列".into()
        } else {
            format!("已添加到下载管理 · {count} 首")
        };
        self.schedule_downloads(cx);
    }
    fn schedule_downloads(&mut self, cx: &mut Context<Self>) {
        let jobs = &self.shell.as_ref().unwrap().downloads.0;
        let slots = self
            .shell
            .as_ref()
            .unwrap()
            .state
            .download_parallelism
            .clamp(1, 8)
            .saturating_sub(jobs.iter().filter(|j| j.running).count());
        let pending: Vec<_> = jobs
            .iter()
            .enumerate()
            .filter_map(|(i, j)| j.waiting.then_some(i))
            .take(slots)
            .collect();
        for i in pending {
            self.run_download(i, cx);
        }
    }
    fn run_download(&mut self, i: usize, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let service = s.mods.service.clone();
        let api = s.cloud.session.clone();
        let bili = s.explore.cookies();
        let youtube = s.music.auth.clone();
        let yt_source = s.state.prefs.yt_source();
        let j = &mut s.downloads.0[i];
        j.running = true;
        j.updated = std::time::Instant::now();
        j.waiting = false;
        j.status = "正在连接".into();
        let dir = j.dir.clone();
        let t = j.track.clone();
        let o = &s.state.prefs;
        let fmt = Format {
            template: o.template.clone(),
            tags: o.tags,
            standard: o.standard_lrc,
            source: o.lyric_source,
            words: !o.prefer_lines,
            lines: self
                .audio
                .as_ref()
                .filter(|a| {
                    a.queue
                        .current()
                        .is_some_and(|v| v.source == t.source && v.id == t.id)
                        && !a.lyrics.lines.is_empty()
                })
                .map(|a| a.lyrics.lines.clone()),
        };
        let sound = if s.state.prefs.follow {
            &s.state.sound
        } else {
            &s.state.prefs.downloads
        };
        let level = sound.level(&t.source);
        let quality = sound.quality();
        let stop = j.stop.clone();
        let attempt = stop.clone();
        let (tx, rx) = async_channel::bounded::<(String, Option<f32>)>(1);
        cx.spawn(async move |this, cx| {
            while let Ok((text, fraction)) = rx.recv().await {
                if this
                    .update(cx, |p, cx| {
                        let j = &mut p.shell.as_mut().unwrap().downloads.0[i];
                        if j.running
                            && Arc::ptr_eq(&attempt, &j.stop)
                            && !j.stop.load(Ordering::Acquire)
                        {
                            j.status = text;
                            j.from = j.progress.unwrap_or(0.);
                            j.progress = fraction;
                            j.updated = std::time::Instant::now();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| String::from("网络初始化失败"))?;
                    use neri_model::TrackSource::*;
                    let remote = match t.source {
                        Subsonic => None,
                        Mod => {
                            let (http, url) =
                                mods::download_stream(service.ok_or("模组未就绪")?, &t)?;
                            Some((http, url, String::new()))
                        }
                        Netease | Bilibili | Youtube => {
                            let (url, origin) = if t.source == Netease {
                                let api = match api {
                                    Some(a) => a,
                                    None => cloud::session()?,
                                };
                                let v = rt
                                    .block_on(api.get_song_download_url(
                                        t.id.parse().map_err(|_| "歌曲编号错误")?,
                                        quality,
                                    ))
                                    .map_err(|_| "下载地址不可用")?;
                                if v.is_preview {
                                    return Err("仅提供试听".into());
                                }
                                (
                                    v.url.ok_or("下载地址不可用")?,
                                    "https://music.163.com/".into(),
                                )
                            } else {
                                rt.block_on(explore::resolve(&t, bili, youtube, level, yt_source))?
                            };
                            let http = routing::stream(&t.source)
                                .read_timeout(Duration::from_secs(20))
                                .build()
                                .map_err(|_| "网络初始化失败")?;
                            Some((http, vec![url], origin))
                        }
                        _ => return Err("不支持此音源".into()),
                    };
                    rt.block_on(async {
                        let cancelled = async {
                            while !stop.load(Ordering::Acquire) {
                                tokio::time::sleep(Duration::from_millis(75)).await
                            }
                        };
                        tokio::select! {
                            result=transfer(dir,t,stop.clone(),tx,remote,fmt)=>result,
                            _=cancelled=>Err("已取消".into())
                        }
                    })
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                let job = &mut s.downloads.0[i];
                job.running = false;
                match result {
                    Ok(path) => {
                        job.completed = true;
                        job.status = "已下载".into();
                        if let Ok(meta) = path.metadata()
                            && let Ok(modified) = meta.modified()
                        {
                            s.state.download_origins.insert(
                                path.clone(),
                                Origin {
                                    track: job.track.clone(),
                                    bytes: meta.len(),
                                    modified,
                                },
                            );
                        }
                        if let Some(service) = &s.mods.service {
                            mods::download_finished(service, &job.track)
                        }
                        s.state.downloaded.insert(0, path);
                        s.save();
                        if s.loading {
                            s.rescan = true;
                        } else {
                            s.scan(vec![], cx);
                        }
                    }
                    Err(e) => job.status = e,
                }
                p.schedule_downloads(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
pub(super) fn verify() {
    let dir = tempfile::tempdir().unwrap();
    let make = || tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let stop = AtomicBool::new(false);
    let file = make();
    std::fs::copy("A.flac", file.path()).unwrap();
    neri_library::downloads::validate_download_audio(file.path(), None, None, 15000, &stop)
        .unwrap();
    let path = publish(file, dir.path(), "../Morning", "flac", &stop).unwrap();
    let other = publish(make(), dir.path(), "Morning", "flac", &stop).unwrap();
    assert!(path.starts_with(dir.path()) && path != other && path.metadata().unwrap().len() > 0);
    stop.store(true, Ordering::Release);
    assert!(publish(make(), dir.path(), "Cancelled", "flac", &stop).is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    println!(
        "PASS offline download audio validation, filename containment, no overwrite and cancellation"
    );
}
