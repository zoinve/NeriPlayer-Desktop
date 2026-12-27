use super::*;
use neri_model::{
    TrackSource,
    insight::{MoodShare, MusicMood},
};
use neri_platform::api::bilibili::sponsorblock::BiliSponsorBlockSegment;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Analysis {
    key: Option<(TrackSource, String, bool, bool, bool)>,
    cancel: Arc<AtomicBool>,
    pub(super) label: String,
    segments: Vec<BiliSponsorBlockSegment>,
}
impl Drop for Analysis {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
fn describe(moods: &[MoodShare], bpm: Option<u32>) -> String {
    use MusicMood::*;
    let mut parts: Vec<_> = moods
        .iter()
        .take(3)
        .map(|m| {
            let label = match m.mood {
                Happy => "快乐",
                Energetic => "活力",
                Euphoric => "雀跃",
                Passionate => "热烈",
                Confident => "自信",
                Sweet => "甜蜜",
                Romantic => "浪漫",
                Healing => "治愈",
                Relaxed => "放松",
                Calm => "平静",
                Dreamy => "梦幻",
                Longing => "思念",
                Lonely => "孤独",
                Sad => "悲伤",
                Heartbroken => "心碎",
                Melancholy => "忧郁",
                Tense => "紧张",
            };
            format!("{label} {:.0}%", m.weight * 100.)
        })
        .collect();
    if let Some(rate) = bpm {
        parts.push(format!("{rate} BPM"));
    }
    if parts.is_empty() {
        "暂无情绪数据".into()
    } else {
        parts.join(" · ")
    }
}
impl Player {
    pub(super) fn analyze_current(&mut self, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let Some(a) = self.audio.as_mut() else {
            if s.insights.key.is_some() {
                s.insights = Analysis::default()
            }
            return;
        };
        let Some(t) = a.queue.current() else { return };
        let o = &s.state.prefs;
        let skip = o.skip_sponsors
            && t.source == TrackSource::Bilibili
            && !s.lan.active()
            && !s.room.connected();
        if s.smoke || (!o.mood && !skip) {
            if s.insights.key.is_some() {
                s.insights = Analysis::default()
            }
            return;
        }
        let state = &mut s.insights;
        if state
            .key
            .as_ref()
            .is_some_and(|(src, id, mood, local, enabled)| {
                *src == t.source
                    && *id == t.id
                    && *mood == o.mood
                    && *local == o.local_mood
                    && *enabled == skip
            })
        {
            if skip && a.engine.is_playing && !state.segments.is_empty() {
                let pos = a.engine.position_ms();
                if let Some(i) = state
                    .segments
                    .iter()
                    .position(|v| v.start_ms <= pos && pos < v.end_ms)
                {
                    let end = state.segments.remove(i).end_ms;
                    a.seek(end);
                }
            }
            return;
        }
        *state = Analysis::default();
        state.key = Some((t.source.clone(), t.id.clone(), o.mood, o.local_mood, skip));
        let cancel = state.cancel.clone();
        if skip {
            let track = t.clone();
            cx.spawn(async move |this, cx| {
                let segments = cx
                    .background_executor()
                    .spawn(async move {
                        cloud::runtime()
                            .ok()?
                            .block_on(explore::sponsor_segments(&track))
                    })
                    .await;
                if !cancel.load(Ordering::Acquire) {
                    let _ = this.update(cx, |p, cx| {
                        p.shell.as_mut().unwrap().insights.segments = segments.unwrap_or_default();
                        cx.notify()
                    });
                }
            })
            .detach();
            return;
        }
        let cancel = state.cancel.clone();
        let (tx, rx) = async_channel::bounded(1);
        if o.local_mood && t.source == TrackSource::Local {
            let lyrics = a.lyrics.lines.iter().map(|l| l.text.to_string()).collect();
            let _ = neri_playback::insight::spawn_file_analysis(
                std::path::Path::new(&t.url),
                t.title.clone(),
                lyrics,
                cancel.clone(),
                move |result| {
                    if let Ok(m) = result {
                        let _ = tx.try_send(describe(&m.moods, m.bpm));
                    }
                },
            );
        } else if !o.local_mood
            && t.source == TrackSource::Netease
            && let Ok(id) = t.id.parse::<u64>()
        {
            cx.background_executor()
                .spawn(async move {
                    if let Ok(rt) = cloud::runtime()
                        && let Ok(api) = cloud::session()
                        && let Ok(Some(info)) = rt.block_on(api.get_song_music_info(id))
                    {
                        let m = neri_library::insight::mood_of(&info.tags, &info.genres, info.bpm);
                        let _ = tx.try_send(describe(&m.moods, m.bpm));
                    }
                })
                .detach();
        } else {
            return;
        }
        state.label = "分析中…".into();
        cx.spawn(async move |this, cx| {
            let label = rx.recv().await.unwrap_or_else(|_| "暂时无法分析".into());
            if !cancel.load(Ordering::Acquire) {
                let _ = this.update(cx, |p, cx| {
                    p.shell.as_mut().unwrap().insights.label = label;
                    cx.notify()
                });
            }
        })
        .detach();
    }
}
