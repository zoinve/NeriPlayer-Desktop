use super::*;
use neri_model::TrackSource;
use neri_playback::queue::PlayQueue;

impl Shell {
    pub(super) fn cancel_open(&mut self) {
        self.generation += 1;
        self.matches.reset();
        if self.resolving {
            self.status.clear();
        }
        self.resolving = false;
    }
    fn token(&self) -> (u64, u64) {
        (self.generation, self.cloud.epoch)
    }
}
impl Player {
    pub(super) fn play_set(
        &mut self,
        tracks: Vec<TrackInfo>,
        i: usize,
        paused: bool,
        cx: &mut Context<Self>,
    ) {
        if i >= tracks.len() {
            return;
        }
        self.shell.as_mut().unwrap().mods.radio = None;
        let mut queue = PlayQueue::new();
        queue.set_tracks(tracks, i);
        if let Some(old) = &self.audio {
            queue.repeat_mode = old.queue.repeat_mode;
            if old.queue.shuffle {
                queue.toggle_shuffle()
            }
        }
        self.open_queue(queue, paused, cx)
    }
    pub(crate) fn step_queue(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.shell.as_ref().is_some_and(|s| s.lan.active()) {
            return self.lan_action(lan::Op::Step(forward));
        }
        let Some(a) = &self.audio else { return };
        let mut queue = a.queue.clone();
        if (if forward { queue.next() } else { queue.prev() }).is_some() {
            self.open_queue(queue, false, cx);
        }
    }
    fn install(&mut self, mut a: Audio, queue: PlayQueue, paused: bool) {
        let s = self.shell.as_mut().unwrap();
        s.finish_listen(false);
        s.flush_meter(true, false);
        a.queue = queue;
        s.resume.changed();
        s.apply(&mut a);
        if let Some(device) = s.state.sound.output.clone() {
            if let Ok(request) = a.engine.request_output_device(Some(device)) {
                std::thread::spawn(move || {
                    let _ = request.wait();
                });
            }
        }
        if paused {
            a.engine.pause()
        }
        self.audio = Some(a);
        let a = self.audio.as_mut().unwrap();
        a.engine.set_volume(s.state.volume as f32 / 100.);
        if !paused && !a.engine.is_playing {
            a.engine.resume()
        }
        s.status.clear();
        self.refresh();
    }
    fn open_queue(&mut self, queue: PlayQueue, paused: bool, cx: &mut Context<Self>) {
        self.open_at(queue, paused, 0, cx)
    }
    pub(super) fn open_at(
        &mut self,
        queue: PlayQueue,
        paused: bool,
        position: u64,
        cx: &mut Context<Self>,
    ) {
        self.open_level(queue, paused, position, None, cx)
    }
    pub(super) fn switch_level(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(a) = &self.audio else { return };
        let Some(t) = a.queue.current() else { return };
        let s = self.shell.as_ref().unwrap();
        if s.resolving
            || i >= s.state.sound.levels(&t.source).len()
            || i == s.state.sound.level(&t.source)
        {
            return;
        }
        self.open_level(a.queue.clone(), true, 0, Some(i), cx)
    }
    fn open_level(
        &mut self,
        mut queue: PlayQueue,
        paused: bool,
        position: u64,
        switch: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let s = self.shell.as_mut().unwrap();
        if s.lan.active() {
            s.status = "切换曲目前请先退出局域网房间".into();
            return;
        }
        for t in &mut queue.tracks {
            s.state.edits.apply(t)
        }
        let Some(track) = queue.current().cloned() else {
            return;
        };
        let s = self.shell.as_mut().unwrap();
        s.cancel_open();
        #[cfg(all(windows, debug_assertions))]
        let track = if let Some(run) = live::RUN.get()
            && run.port.is_none()
            && track.source == TrackSource::Netease
        {
            assert_eq!(track.id, run.id.to_string());
            TrackInfo {
                source: TrackSource::Local,
                url: run.cache.to_string_lossy().into_owned(),
                ..track
            }
        } else {
            track
        };
        if track.source == TrackSource::Local {
            match Audio::local(vec![track], 0, None, 0.) {
                Ok(mut a) => {
                    if position > 0 {
                        a.seek(position);
                    }
                    let remote_cover = queue
                        .current()
                        .and_then(|t| t.cover_url.as_deref())
                        .and_then(crate::artwork::address)
                        .is_some();
                    self.install(a, queue, paused);
                    if remote_cover {
                        self.load_current_cover(cx)
                    }
                    self.restore_lyrics(cx);
                }
                Err(e) => s.status = e,
            }
            return;
        }
        let token = s.token();
        let api = s.cloud.session.clone();
        let level = switch.unwrap_or_else(|| s.state.sound.level(&track.source));
        let quality = s
            .state
            .sound
            .levels(&track.source)
            .get(level)
            .map_or("standard", |q| q.1);
        let bili = s.explore.cookies();
        let youtube = s.music.auth.clone();
        let smoke = s.smoke;
        let mods = s.mods.service.clone();
        s.resolving = true;
        s.status = format!("正在连接 · {}", track.title);
        cx.spawn(async move |this, cx| {
            // Coalesce rapid skips before starting an HTTP range reader and decoder.
            cx.background_executor()
                .timer(Duration::from_millis(45))
                .await;
            if !this
                .update(cx, |p, _| p.shell.as_ref().unwrap().token() == token)
                .unwrap_or(false)
            {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move {
                    let id = if track.source == TrackSource::Netease {
                        Some(track.id.parse::<u64>().map_err(|_| "歌曲编号错误")?)
                    } else {
                        None
                    };
                    let mut referer = "https://music.163.com/".to_string();
                    let (client, urls) = if track.source == TrackSource::Mod {
                        referer.clear();
                        mods::stream(mods.ok_or("模组尚未就绪")?, &track)?
                    } else {
                        let url = if smoke {
                            if switch == Some(4) {
                                return Err("测试音源不可用".into());
                            }
                            let port = std::env::var("NERI_TEST_PORT")
                                .ok()
                                .and_then(|p| p.parse::<u16>().ok())
                                .ok_or("没有本地测试服务")?;
                            format!("http://127.0.0.1:{port}/signal.wav")
                        } else if let Some(id) = id {
                            let api = match api {
                                Some(a) => a,
                                None => cloud::session()?,
                            };
                            let rt = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                                .map_err(|_| "网络初始化失败")?;
                            let result = rt
                                .block_on(api.get_song_url(id, quality))
                                .map_err(|_| "网易云播放请求失败")?;
                            if result.is_preview {
                                return Err("该歌曲仅提供试听".to_string());
                            }
                            let url=result.url.filter(|u| !u.is_empty()).ok_or("当前账号无法播放这首歌")?;
                            #[cfg(all(windows, debug_assertions))]
                            let url=if let Some(port)=live::RUN.get().and_then(|r|r.port){
                                assert!(url.starts_with("https://") || url.starts_with("http://"));
                                assert!(result.song_id.is_none_or(|v|v==id));
                                println!("PASS live resolver requested={quality} returned={:?} bitrate={}",result.level,result.br);
                                live::fixture_url(port,quality,id)
                            }else{url};
                            url
                        } else if track.source == TrackSource::Subsonic {
                            referer.clear();
                            server::stream(&track.id)?
                        } else {
                            let rt = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                                .map_err(|_| "网络初始化失败")?;
                            let (url, origin) =
                                rt.block_on(explore::resolve(&track, bili, youtube, level))?;
                            referer = origin;
                            url
                        };
                        let client = routing::stream(&track.source)
                            .connect_timeout(Duration::from_secs(8))
                            .build()
                            .map_err(|_| "网络初始化失败")?;
                        (client, vec![url])
                    };
                    // A late decoder must never become audible before its selection is committed.
                    let mut a = urls
                        .into_iter()
                        .find_map(|url| {
                            Audio::open_with_client(
                                client.clone(),
                                url,
                                referer.clone(),
                                track.duration_ms,
                                0.,
                            )
                            .ok()
                        })
                        .ok_or("音频流打开失败")?;
                    a.engine.pause();
                    if position > 0 {
                        a.seek(position);
                    }
                    Ok::<_, String>((a, track))
                })
                .await;
            let mut lookup = None;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                if s.token() != token {
                    return;
                }
                s.resolving = false;
                match result {
                    Err(e) => s.status = e,
                    Ok((mut a, track)) if switch.is_some() => {
                        let Some(old) = p.audio.as_mut() else { return };
                        if !old.queue.current().is_some_and(|t| t.url == track.url) {
                            return;
                        }
                        let playing = old.engine.is_playing;
                        let pos = old.engine.position_ms();
                        if pos > 0 {
                            a.seek(pos)
                        }
                        std::mem::swap(&mut a.queue, &mut old.queue);
                        std::mem::swap(&mut a.lyrics, &mut old.lyrics);
                        a.cover = old.cover.take();
                        s.apply(&mut a);
                        if let Some(device) = s.state.sound.output.clone()
                            && let Ok(req) = a.engine.request_output_device(Some(device))
                        {
                            std::thread::spawn(move || {
                                let _ = req.wait();
                            });
                        }
                        old.engine.pause();
                        a.engine.set_volume(s.state.volume as f32 / 100.);
                        if playing {
                            a.engine.resume()
                        }
                        *old = a;
                        s.state.sound.commit_level(&track.source, level);
                        s.status.clear();
                        s.save();
                    }
                    Ok((a, track)) => {
                        p.install(a, queue, paused);
                        if !smoke {
                            lookup = Some(track)
                        }
                    }
                }
                cx.notify();
            });
            if lookup.is_some() {
                let _ = this.update(cx, |p, cx| {
                    p.load_current_cover(cx);
                    p.restore_lyrics(cx)
                });
            }
        })
        .detach();
    }
}
