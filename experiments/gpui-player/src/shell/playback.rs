use super::*;
use neri_model::TrackSource;
use neri_playback::queue::PlayQueue;

#[derive(Clone, Copy)]
enum Open {
    Track,
    Quality(usize),
    Recover(u64), // paused engine transition, invalidated by a seek or resume
}

impl Shell {
    fn local_copy(&self, t: &TrackInfo) -> Option<TrackInfo> {
        if !self.state.prefs.local_fallback || t.source != TrackSource::Netease {
            return None;
        }
        for path in &self.state.downloaded {
            if let Some(origin) = self.state.download_origins.get(path)
                && origin.track.source == t.source
                && origin.track.id == t.id
                && origin.matches(path)
            {
                return Some(TrackInfo {
                    source: TrackSource::Local,
                    url: path.to_string_lossy().into_owned(),
                    ..t.clone()
                });
            }
        }
        if t.artist.trim().is_empty() || t.title.trim().is_empty() || t.duration_ms == 0 {
            return None;
        }
        self.tracks
            .iter()
            .filter(|v| {
                v.source == TrackSource::Local
                    && v.duration_ms.abs_diff(t.duration_ms) <= 2000
                    && v.title.trim().eq_ignore_ascii_case(t.title.trim())
                    && v.artist.trim().eq_ignore_ascii_case(t.artist.trim())
            })
            .min_by_key(|v| v.duration_ms.abs_diff(t.duration_ms))
            .cloned()
    }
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
        let Some(a) = &mut self.audio else { return };
        if !forward
            && self.shell.as_ref().is_some_and(|s| s.state.prefs.restart)
            && a.engine.position_ms() > 3000
        {
            a.seek(0);
            return;
        }
        let mut queue = a.queue.list.clone();
        if a.queue.detached() && queue.current().is_some()
            || (if forward { queue.next() } else { queue.prev() }).is_some()
        {
            self.controls.flow.intent = queue.current().map(|t| (t.url.clone(), forward));
            self.open_queue(queue, false, cx);
        }
    }
    pub(super) fn fade_playback(&mut self, pause: bool, ms: u32, cx: &mut Context<Self>) {
        let Some(a) = self.audio.as_mut() else { return };
        let request = if pause {
            a.engine.request_pause_with_fade(ms)
        } else {
            a.engine.request_resume_with_fade(ms)
        };
        let Ok(rx) = request else {
            a.fade = None;
            if pause {
                a.engine.pause()
            } else {
                a.engine.resume()
            }
            return;
        };
        let token = std::sync::Arc::new(());
        a.fade = Some((token.clone(), pause));
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { neri_playback::player::receive_fade_result(rx, ms) })
                .await;
            let _ = this.update(cx, |p, cx| {
                let Some(a) = p.audio.as_mut() else { return };
                if !a
                    .fade
                    .as_ref()
                    .is_some_and(|(t, _)| std::sync::Arc::ptr_eq(t, &token))
                {
                    return;
                }
                a.fade = None;
                let done = if pause {
                    a.engine.finish_fade_pause(result)
                } else {
                    a.engine.finish_fade_resume(result)
                };
                if done.is_err() {
                    p.shell.as_mut().unwrap().status = "播放淡化失败".into()
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn install(&mut self, mut a: Audio, queue: PlayQueue, paused: bool, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        if let Some(old) = &self.audio {
            s.resume.remember(old, s.state.prefs.long_form)
        }
        s.finish_listen(false);
        s.flush_meter(true, false);
        a.queue = queue.into();
        // Keep the visible art (including its palette and blurred texture) until
        // the next cover resolves. Do this before crossfade takes the old engine.
        if a.cover.is_none()
            && a.queue
                .current()
                .and_then(|t| t.cover_url.as_deref())
                .and_then(crate::artwork::address)
                .is_some()
        {
            a.cover = self.audio.as_mut().and_then(|old| old.cover.take());
            a.cover_request = Some(std::sync::Arc::new(()));
        }
        if let Some(old) = &mut self.audio
            && old.queue.heartbeat.is_some()
            && !a.queue.shuffle
            && !s.lan.active()
            && old
                .queue
                .tracks
                .iter()
                .map(|t| &t.url)
                .eq(a.queue.tracks.iter().map(|t| &t.url))
        {
            a.queue.heartbeat = old.queue.heartbeat.take();
        } else if self.audio.is_none() && !s.state.prefs.forget_mode && !s.lan.active() {
            a.queue.heartbeat = s.resume.restored_heartbeat(&a.queue.list, s.cloud.epoch);
        }
        s.insights = Default::default();
        s.resume.changed();
        s.apply(&mut a);
        if let Some(device) = s.state.sound.output.clone() {
            if let Ok(request) = a.engine.request_output_device(Some(device)) {
                std::thread::spawn(move || {
                    let _ = request.wait();
                });
            }
        }
        s.outgoing = None;
        let [_, _, fade_in, fade_out] = s.state.prefs.durations;
        if !paused
            && s.state.prefs.crossfade
            && !s.state.prefs.exclusive
            && let Some(old) = &mut self.audio
            && old.engine.is_playing
            && let Ok(rx) = old.engine.request_pause_with_fade(fade_out)
        {
            let token = std::sync::Arc::new(());
            old.fade = Some((token.clone(), true));
            s.outgoing = self.audio.take();
            cx.spawn(async move |this, cx| {
                let _ = cx
                    .background_executor()
                    .spawn(async move { neri_playback::player::receive_fade_result(rx, fade_out) })
                    .await;
                let _ = this.update(cx, |p, _| {
                    let slot = &mut p.shell.as_mut().unwrap().outgoing;
                    if slot
                        .as_ref()
                        .and_then(|a| a.fade.as_ref())
                        .is_some_and(|(t, _)| std::sync::Arc::ptr_eq(t, &token))
                    {
                        *slot = None
                    }
                });
            })
            .detach();
        }
        let cross = s.outgoing.is_some();
        if paused || cross {
            a.engine.pause()
        }
        self.audio = Some(a);
        let a = self.audio.as_mut().unwrap();
        a.engine.set_volume(s.state.volume as f32 / 100.);
        if !paused && !cross && !a.engine.is_playing {
            a.engine.resume()
        }
        s.status.clear();
        if cross {
            self.fade_playback(false, fade_in, cx)
        }
        self.fill_heartbeat(cx);
        self.refresh();
    }
    fn open_queue(&mut self, queue: PlayQueue, paused: bool, cx: &mut Context<Self>) {
        let s = self.shell.as_ref().unwrap();
        let ms = queue
            .current()
            .filter(|_| s.state.prefs.long_form)
            .map_or(0, |t| s.resume.bookmark(t));
        self.open_at(queue, paused, ms, cx)
    }
    pub(super) fn open_at(
        &mut self,
        queue: PlayQueue,
        paused: bool,
        position: u64,
        cx: &mut Context<Self>,
    ) {
        self.open_level(queue, paused, position, Open::Track, cx)
    }
    pub(super) fn recover_stream(&mut self, manual: bool, cx: &mut Context<Self>) {
        let Some(a) = self.audio.as_mut() else { return };
        let Some(position) = a.stalled else { return };
        let Some(track) = a.queue.current().cloned() else {
            return;
        };
        a.stall_pending = false;
        if !manual
            && a.recovered
                .is_some_and(|at| at.elapsed() < Duration::from_secs(10))
        {
            self.shell.as_mut().unwrap().status = "音频流再次中断，点击播放重试".into();
            return;
        }
        let transition = a.engine.transition_generation();
        let mut source = PlayQueue::new();
        source.set_tracks(vec![track], 0);
        self.open_level(source, false, position, Open::Recover(transition), cx);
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
        let mut source = a.queue.list.clone();
        if a.queue.detached() {
            source.set_tracks(vec![t.clone()], 0);
        }
        self.open_level(source, true, 0, Open::Quality(i), cx)
    }
    fn open_level(
        &mut self,
        mut queue: PlayQueue,
        paused: bool,
        position: u64,
        operation: Open,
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
                    self.install(a, queue, paused, cx);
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
        let switch = if let Open::Quality(i) = operation {
            Some(i)
        } else {
            None
        };
        let recovering = matches!(operation, Open::Recover(_));
        let level = switch.unwrap_or_else(|| s.state.sound.level(&track.source));
        let quality = s
            .state
            .sound
            .levels(&track.source)
            .get(level)
            .map_or("standard", |q| q.1);
        let bili = s.explore.cookies();
        let youtube = s.music.auth.clone();
        let yt_source = s.state.prefs.yt_source();
        let smoke = s.smoke;
        let mods = s.mods.service.clone();
        s.resolving = true;
        s.status = if recovering {
            format!("正在恢复播放 · {}", track.title)
        } else {
            format!("正在连接 · {}", track.title)
        };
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
                            let port = std::env::var("NERI_STALL_PORT").or_else(|_|std::env::var("NERI_TEST_PORT"))
                                .ok()
                                .and_then(|p| p.parse::<u16>().ok())
                                .ok_or("没有本地测试服务")?;
                            let name=if recovering {"renewed"}else{"signal"};
                            format!("http://127.0.0.1:{port}/{name}.wav")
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
                                rt.block_on(explore::resolve(&track, bili, youtube, level,yt_source))?;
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
                                position,
                            )
                            .ok()
                        })
                        .ok_or("音频流打开失败")?;
                    a.engine.pause();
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
                if let Open::Recover(transition) = operation
                    && (s.lan.active() || !p.audio.as_ref().is_some_and(|a|
                        a.stalled==Some(position) && a.engine.transition_generation()==transition
                        && !a.engine.is_playing)) {
                    s.status.clear();
                    return;
                }
                match result {
                    Err(e) if recovering => {
                        s.status = format!("{e}，点击播放重试");
                    }
                    Err(e) => {
                        if switch.is_none() && matches!(e.as_str(),"该歌曲仅提供试听"|"当前账号无法播放这首歌")
                            && let Some(local)=queue.current().and_then(|t|s.local_copy(t))
                            && let Ok(mut a)=Audio::local(vec![local],0,None,0.){
                            if position>0{a.seek(position)}
                            p.install(a,queue,paused,cx);
                            p.load_current_cover(cx);
                            p.restore_lyrics(cx);
                            p.shell.as_mut().unwrap().status="正在播放匹配的本地音频".into();
                        }else{s.status=e}
                    }
                    Ok((mut a, track)) if switch.is_some() || recovering => {
                        let Some(old) = p.audio.as_mut() else { return };
                        if !old.queue.current().is_some_and(|t| t.url == track.url) {
                            return;
                        }
                        let playing = recovering || old.engine.is_playing;
                        let pos = old.engine.position_ms();
                        if recovering {
                            a.recovered=Some(std::time::Instant::now());
                        } else if pos > 0 {
                            a.seek(pos)
                        }
                        std::mem::swap(&mut a.queue, &mut old.queue);
                        std::mem::swap(&mut a.lyrics, &mut old.lyrics);
                        a.cover = old.cover.take();
                        a.cover_request=old.cover_request.take();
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
                        s.status.clear();
                        if !recovering {
                            s.state.sound.commit_level(&track.source, level);
                            s.save();
                        }
                    }
                    Ok((a, track)) => {
                        p.install(a, queue, paused,cx);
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
