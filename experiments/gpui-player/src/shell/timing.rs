use super::*;
use neri_library::lyrics::LyricSource;
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Timing {
    defaults: BTreeMap<String, i32>,
    // Store calibrated absolute times so changing the provider default cannot shift them.
    pub(super) songs: BTreeMap<String, i32>,
}
fn provider(a: &Audio) -> &'static str {
    use LyricSource::*;
    match a.lyrics.source {
        Local => "本地",
        Netease => "网易云",
        Qq => "QQ 音乐",
        Lrclib => "LRCLIB",
        Youtube => "YouTube",
        AmllTtml => "AMLL TTML",
        Kugou => "酷狗",
        Subsonic => "音乐服务器",
    }
}
impl Timing {
    pub(super) fn base(&self, a: &Audio) -> i32 {
        self.defaults
            .get(provider(a))
            .copied()
            .unwrap_or(0)
            .clamp(-5000, 5000)
    }
    pub(super) fn song(&self, a: &Audio) -> i32 {
        a.queue
            .current()
            .and_then(|t| self.songs.get(&t.url))
            .copied()
            .unwrap_or_else(|| self.base(a))
            .clamp(-30000, 30000)
    }
    pub(super) fn adjust(&mut self, a: &Audio, track: bool, d: i32) {
        if track {
            let Some(t) = a.queue.current() else { return };
            let new = self.song(a).saturating_add(d).clamp(-30000, 30000);
            if d == 0 || new == self.base(a) {
                self.songs.remove(&t.url);
            } else {
                self.songs.insert(t.url.clone(), new);
            }
        } else {
            let new = if d == 0 {
                0
            } else {
                self.base(a).saturating_add(d).clamp(-5000, 5000)
            };
            self.defaults.insert(provider(a).into(), new);
        }
    }
}
impl State {
    pub(crate) fn lyric_offset(&self, a: &Audio) -> i32 {
        self.offset
            .saturating_add(self.timing.song(a))
            .clamp(-30000, 30000)
    }
    pub(super) fn timing_view(&self, a: &Audio, cx: &mut Context<Player>) -> Div {
        let mut view = column().gap_2();
        for (song, label, value) in [
            (false, provider(a), self.timing.base(a)),
            (true, "当前歌曲", self.timing.song(a)),
        ] {
            view = view.child(
                row()
                    .child(format!("{label} {value:+} ms"))
                    .child(button("−100", false, Action::Timing(song, -100), cx))
                    .child(button("+100", false, Action::Timing(song, 100), cx))
                    .child(button(
                        if song { "跟随来源" } else { "归零" },
                        false,
                        Action::Timing(song, 0),
                        cx,
                    ))
                    .when(song, |r| {
                        r.child(format!("生效 {:+} ms", self.lyric_offset(a)))
                    }),
            );
        }
        view
    }
}
pub(super) fn verify(a: &Audio) {
    let mut s = State::default();
    s.timing.adjust(a, false, 200);
    s.timing.adjust(a, true, -100);
    s.timing.adjust(a, false, 400);
    let mut s: State = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
    assert_eq!(s.lyric_offset(a), 100);
    s.timing.adjust(a, true, 0);
    assert_eq!(s.lyric_offset(a), 600);
    s.timing.adjust(a, false, 7000);
    assert_eq!(s.lyric_offset(a), 5000);
    println!(
        "PASS lyric timing: calibrated song survives source change and restart, reset and clamp"
    );
}
