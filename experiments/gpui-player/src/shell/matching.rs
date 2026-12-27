use super::*;
use crate::local::Lyrics;
use neri_library::lyrics::{
    matcher::{LyricMatcher, MatchRequest, MatchSource, RankedMatch},
    parser::parse_auto,
};
use neri_model::TrackSource;
use std::{io::Read, path::Path};

#[derive(Clone, Copy)]
pub(super) enum Op {
    File,
    Auto,
    Pick(usize),
    Close,
}
#[derive(Default)]
pub(super) struct Matches {
    lookup: u64,
    edit: u64,
    results: Vec<RankedMatch>,
    busy: bool,
}
impl Matches {
    pub(super) fn reset(&mut self) {
        self.lookup += 1;
        self.edit += 1;
        self.busy = false;
        self.results.clear()
    }
}
impl Shell {
    pub(super) fn lyrics_view(&self, a: &Audio, cx: &mut Context<Player>) -> Div {
        use super::Action::{Edit, Lyrics};
        let mut d = column().gap_2().child(
            row()
                .child(button("选择歌词文件", false, Lyrics(Op::File), cx))
                .child(button(
                    if self.matches.busy {
                        "匹配中…"
                    } else {
                        "多源匹配"
                    },
                    false,
                    Edit(input::Kind::Lyrics),
                    cx,
                ))
                .child(button("恢复自动", false, Lyrics(Op::Auto), cx))
                .child(format!("{} 行", a.lyrics.lines.len()))
                .when(self.matches.busy || !self.matches.results.is_empty(), |r| {
                    r.child(button("关闭结果", false, Lyrics(Op::Close), cx))
                }),
        );
        if let Some(path) = a
            .queue
            .current()
            .and_then(|t| self.state.lyric_files.get(&t.url))
        {
            d = d.child(div().truncate().child(path.display().to_string()))
        }
        for (i, m) in self.matches.results.iter().take(20).enumerate() {
            d = d.child(
                row()
                    .child(div().flex_1().truncate().child(format!(
                        "{:?} · {} / {} · {}分{}{}{}",
                        m.source,
                        m.title,
                        m.artist,
                        m.score,
                        if m.word_timed { " · 逐字" } else { "" },
                        if m.has_translation { " · 翻译" } else { "" },
                        if m.has_romanization { " · 注音" } else { "" }
                    )))
                    .child(button("本次使用", false, Lyrics(Op::Pick(i)), cx)),
            );
        }
        d
    }
}
fn file(path: &Path) -> Option<Lyrics> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "lrc" | "yrc" | "ttml") || !path.is_file() {
        return None;
    }
    let mut text = String::new();
    if std::fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_string(&mut text)
        .ok()? as u64
        > LIMIT
    {
        return None;
    }
    let mut lines = parse_auto(text.trim_start_matches('\u{feff}'));
    lines.retain(|l| !l.text.trim().is_empty());
    (!lines.is_empty()).then(|| Lyrics::from_lines(lines))
}
fn preferred(t: &TrackInfo, i: usize, words: bool) -> Option<Lyrics> {
    let source = match i {
        1 => MatchSource::Netease,
        2 => MatchSource::Qq,
        3 => MatchSource::Kugou,
        4 => MatchSource::Lrclib,
        5 => MatchSource::AmllTtml,
        6 => MatchSource::YoutubeMusic,
        _ => return None,
    };
    let request = MatchRequest {
        keyword: format!("{} {}", t.title, t.artist),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        duration_ms: t.duration_ms,
        prefer_word_timed: words,
        sources: vec![source],
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let matcher = LyricMatcher::new(
        routing::transport("lyrics", 15, |b| b).ok()?,
        (*cloud::session().ok()?).clone(),
    );
    let m = rt
        .block_on(matcher.find(request, |_| {}))
        .into_iter()
        .find(|m| !m.lines.is_empty())?;
    Some(Lyrics::sourced(m.lines, Some(m.source.lyric_source())))
}
pub(super) fn automatic(t: &TrackInfo, i: usize, words: bool) -> Option<Lyrics> {
    if i != 0
        && t.source != TrackSource::Local
        && let Some(l) = preferred(t, i, words)
    {
        return Some(l);
    }
    match t.source {
        TrackSource::Local => Some(Lyrics::new(&t.url)),
        _ => server::lyrics(t, words),
    }
}
impl Player {
    pub(super) fn search_lyrics(&mut self, keyword: String, cx: &mut Context<Self>) {
        let Some(t) = self.audio.as_ref().and_then(|a| a.queue.current()).cloned() else {
            return;
        };
        let s = self.shell.as_mut().unwrap();
        let session = s.cloud.session.clone();
        s.matches.lookup += 1;
        s.matches.busy = true;
        s.matches.results.clear();
        let token = (s.matches.lookup, s.cloud.epoch);
        let request = MatchRequest {
            keyword,
            title: t.title,
            artist: t.artist,
            album: t.album,
            duration_ms: t.duration_ms,
            prefer_word_timed: !s.state.prefs.prefer_lines,
            sources: vec![
                MatchSource::Netease,
                MatchSource::Qq,
                MatchSource::Kugou,
                MatchSource::Lrclib,
                MatchSource::AmllTtml,
                MatchSource::YoutubeMusic,
            ],
        };
        cx.spawn(async move |this, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .ok()?;
                    let client = routing::transport("lyrics", 15, |b| b).ok()?;
                    let api = match session {
                        Some(v) => v,
                        None => cloud::session().ok()?,
                    };
                    let matcher = LyricMatcher::new(client, (*api).clone());
                    Some(rt.block_on(matcher.find(request, |_| {})))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                if s.matches.lookup != token.0 {
                    return;
                }
                s.matches.busy = false;
                if s.cloud.epoch == token.1 {
                    s.matches.results = results
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|m| !m.lines.is_empty())
                        .take(20)
                        .collect();
                    s.status = format!("歌词匹配 · {} 个候选", s.matches.results.len());
                }
                cx.notify()
            });
        })
        .detach();
    }
    pub(super) fn choose_lyrics(&mut self, op: Op, cx: &mut Context<Self>) {
        let Some(a) = self.audio.as_mut() else { return };
        let Some(t) = a.queue.current() else { return };
        let s = self.shell.as_mut().unwrap();
        match op {
            Op::Close => {
                s.matches.lookup += 1;
                s.matches.results.clear();
                s.matches.busy = false;
            }
            Op::Pick(i) => {
                let Some(m) = s.matches.results.get(i) else {
                    return;
                };
                a.lyrics = Lyrics::sourced(m.lines.clone(), Some(m.source.lyric_source()));
                s.matches.reset();
                s.status = "已应用歌词 · 仅本次播放".into();
            }
            Op::Auto => {
                s.state.edits.lyrics.remove(&t.url);
                s.state.lyric_files.remove(&t.url);
                s.save();
                s.matches.reset();
                a.lyrics = Lyrics::from_lines(Vec::new());
                self.load_lyrics(false, cx);
            }
            Op::File => self.load_lyrics(true, cx),
        }
    }
    pub(super) fn restore_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.audio.as_ref().and_then(|a| a.queue.current()) else {
            return;
        };
        let s = self.shell.as_ref().unwrap();
        if let Some(text) = s.state.edits.lyrics.get(&t.url) {
            if let Ok(lyrics) = editor::parse(text) {
                self.audio.as_mut().unwrap().lyrics = lyrics;
                return;
            }
        }
        if t.source != TrackSource::Local || s.state.lyric_files.contains_key(&t.url) {
            self.load_lyrics(false, cx)
        }
    }
    fn load_lyrics(&mut self, pick: bool, cx: &mut Context<Self>) {
        let Some(t) = self.audio.as_ref().and_then(|a| a.queue.current()).cloned() else {
            return;
        };
        let s = self.shell.as_ref().unwrap();
        let saved = s.state.lyric_files.get(&t.url).cloned();
        let source = s.state.prefs.lyric_source;
        let words = !s.state.prefs.prefer_lines;
        let token = (s.matches.edit, s.cloud.epoch);
        let dialog = pick.then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择 UTF-8 LRC / YRC / TTML".into()),
            })
        });
        cx.spawn(async move |this, cx| {
            let path = if let Some(dialog) = dialog {
                let Ok(Ok(Some(paths))) = dialog.await else {
                    return;
                };
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                Some(path)
            } else {
                saved
            };
            let url = t.url.clone();
            let (lyrics, path, missing) = cx
                .background_executor()
                .spawn(async move {
                    let custom = path.as_deref().and_then(file);
                    let missing = path.is_some() && custom.is_none();
                    (
                        if pick {
                            custom
                        } else {
                            custom.or_else(|| automatic(&t, source, words))
                        },
                        path,
                        missing,
                    )
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                if (s.matches.edit, s.cloud.epoch) != token {
                    return;
                }
                let Some(a) = p.audio.as_mut() else { return };
                if !a.queue.current().is_some_and(|t| t.url == url) {
                    return;
                }
                if missing {
                    s.status = "歌词文件不可读或没有有效时间轴".into();
                }
                if let Some(lyrics) = lyrics {
                    if pick {
                        s.matches.reset();
                        s.state.edits.lyrics.remove(&url);
                        s.state.lyric_files.insert(url, path.unwrap());
                        s.status = "已为当前歌曲记住歌词文件".into();
                        s.save();
                    }
                    a.lyrics = lyrics;
                }
                cx.notify()
            });
        })
        .detach();
    }
}
pub(super) fn verify() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("timed.YRC");
    std::fs::write(&path, "\u{feff}[100,800](100,800,0)测试").unwrap();
    assert_eq!(file(&path).unwrap().lines[0].words[0].start_ms, 100);
    std::fs::write(&path, "").unwrap();
    assert!(file(&path).is_none());
    std::fs::File::create(&path)
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    assert!(file(&path).is_none());
    println!("PASS local lyric overrides: BOM YRC, empty and oversized files");
}
