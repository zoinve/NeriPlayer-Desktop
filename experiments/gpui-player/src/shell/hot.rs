use super::Action::*;
use super::*;
use chrono::{Datelike, Local, NaiveDate};
use std::{collections::BTreeMap, time::Instant};

#[derive(Default, Serialize, Deserialize)]
struct Stat {
    plays: u64,
    ms: u64,
    last: i64,
}
#[derive(Default, Serialize, Deserialize)]
struct Period {
    key: i32,
    tracks: BTreeMap<String, Stat>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Ledger([Period; 2]);

fn periods(date: NaiveDate) -> [i32; 2] {
    let week = date.iso_week();
    [
        week.year() * 100 + week.week() as i32,
        date.year() * 100 + date.month() as i32,
    ]
}
impl Ledger {
    fn add(&mut self, date: NaiveDate, url: &str, ms: u64, plays: u64, last: i64) {
        for (period, key) in self.0.iter_mut().zip(periods(date)) {
            if period.key != key {
                period.tracks.clear();
                period.key = key;
            }
            let row = period.tracks.entry(url.to_owned()).or_default();
            row.ms += ms;
            row.plays += plays;
            row.last = last;
        }
    }
    fn period(&self, page: Page) -> Option<&BTreeMap<String, Stat>> {
        let n = usize::from(page == Page::MonthHot);
        (self.0[n].key == periods(Local::now().date_naive())[n]).then_some(&self.0[n].tracks)
    }
    pub(super) fn contains(&self, url: &str) -> bool {
        self.0.iter().any(|p| p.tracks.contains_key(url))
    }
    pub(super) fn plays(&self, url: &str, page: Page) -> u64 {
        self.period(page)
            .and_then(|p| p.get(url))
            .map_or(0, |v| v.plays)
    }
}

// Monotonic time, independent of decoder position, seek and cloud scrobbling.
#[derive(Default)]
pub(super) struct Meter {
    track: Option<TrackInfo>,
    url: String,
    start: Option<Instant>,
    elapsed: Duration,
    sent: u64,
    counted: bool,
}
impl Meter {
    fn update(&mut self, now: Instant, playing: bool) {
        if let Some(start) = self.start.take() {
            self.elapsed += now.saturating_duration_since(start)
        }
        self.start = playing.then_some(now);
    }
    fn take(&mut self, completed: bool) -> (u64, u64) {
        let total = self.elapsed.as_millis() as u64;
        let ms = total - self.sent;
        self.sent = total;
        let count = !self.counted && (completed || total >= 30_000);
        self.counted |= count;
        (ms, u64::from(count))
    }
}
impl Shell {
    pub(super) fn measure_listen(&mut self, a: &Audio) {
        let Some(track) = a.queue.current() else {
            return;
        };
        if self.meter.url != track.url {
            self.flush_meter(true, false);
            self.meter.url = track.url.clone();
            self.meter.track = Some(track.clone());
        }
        let playing = a.engine.is_playing;
        let paused = self.meter.start.is_some() && !playing;
        self.meter.update(Instant::now(), playing);
        if paused || self.meter.elapsed.as_millis() as u64 >= self.meter.sent + 15_000 {
            self.flush_meter(false, false);
        }
    }
    pub(super) fn flush_meter(&mut self, finish: bool, completed: bool) {
        let m = &mut self.meter;
        if m.url.is_empty() {
            return;
        }
        m.update(Instant::now(), !finish && m.start.is_some());
        let (ms, plays) = m.take(completed);
        if ms + plays > 0 {
            let now = Local::now();
            if let Some(t) = &m.track {
                self.state.journal.add(t, now, ms, plays);
            }
            self.state
                .listening
                .add(now.date_naive(), &m.url, ms, plays, now.timestamp_millis());
            self.save();
        }
        if finish {
            self.meter = Meter::default()
        }
    }
    pub(super) fn hot_indices(&self, page: Page) -> Vec<usize> {
        let Some(rows) = self.state.listening.period(page) else {
            return vec![];
        };
        let min = if page == Page::WeekHot {
            600_000
        } else {
            1_800_000
        };
        let mut items: Vec<_> = self
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let stat = rows.get(&t.url)?;
                (stat.plays > 0 && stat.ms >= min).then_some((i, stat, &t.url))
            })
            .collect();
        items.sort_by_key(|(_, s, url)| (std::cmp::Reverse((s.plays, s.ms, s.last)), *url));
        items.into_iter().map(|(i, _, _)| i).collect()
    }
    fn hot_summary(&self, page: Page, ids: &[usize]) -> String {
        let plays: u64 = ids
            .iter()
            .map(|&i| self.state.listening.plays(&self.tracks[i].url, page))
            .sum();
        format!("{} 首 · 播放 {plays} 次", ids.len())
    }
    pub(super) fn hot_view(&mut self, width: f32, cx: &mut Context<Player>) -> Div {
        let accent = self.state.accent();
        let index = self.page == Page::Hot;
        let mut root = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_3()
            .px(px((width * 0.032).clamp(18., 44.)))
            .child(
                row()
                    .flex_none()
                    .h(px(48.))
                    .child(icon_button(
                        42,
                        false,
                        Go(if index { Page::Favorites } else { Page::Hot }),
                        cx,
                    ))
                    .when(index, |r| r.child("热点")),
            );
        let cover = |size| {
            row()
                .justify_center()
                .flex_none()
                .size(px(size))
                .rounded_xl()
                .bg(rgba(0x9977ff30))
                .text_color(rgb(accent))
                .child(symbol(49, if index { 24. } else { 72. }))
        };
        if index {
            for page in [Page::WeekHot, Page::MonthHot] {
                let ids = self.hot_indices(page);
                let desc = if ids.is_empty() {
                    "开始收听后，热点歌曲会显示在这里".into()
                } else {
                    self.hot_summary(page, &ids)
                };
                let mut item = row()
                    .px_3()
                    .h(px(68.))
                    .rounded_xl()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0x9999aa22)))
                    .child(cover(48.))
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(page.name())
                            .child(div().opacity(0.65).text_sm().child(desc)),
                    );
                for &i in ids.iter().take(4) {
                    let t = &self.tracks[i];
                    if t.source == neri_model::TrackSource::Local {
                        if let Some(path) = &t.cover_url {
                            item = item.child(img(PathBuf::from(path)).size(px(40.)).rounded_lg())
                        }
                    } else {
                        item = item.child(self.cloud.result_cover(t.cover_url.as_deref(), cx))
                    }
                }
                root = root.child(item.child(symbol(41, 20.)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| p.act(Go(page), cx)),
                ));
            }
            return root;
        }
        let empty = self.visible.is_empty();
        root = root.child(
            row()
                .flex_none()
                .gap_5()
                .child(cover(if width < 620. { 112. } else { 160. }))
                .child(
                    column()
                        .flex_1()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(28.))
                                .font_weight(FontWeight::BOLD)
                                .child(self.page.name()),
                        )
                        .child(self.hot_summary(self.page, &self.visible))
                        .child(
                            div()
                                .text_sm()
                                .opacity(0.65)
                                .child(if self.page == Page::WeekHot {
                                    "本周累计收听满 10 分钟的歌曲，按播放次数排序"
                                } else {
                                    "本月累计收听满 30 分钟的歌曲，按播放次数排序"
                                }),
                        )
                        .child(row().child(
                            button("播放全部", true, Play(0), cx).when(empty, |d| d.opacity(0.45)),
                        )),
                ),
        );
        if empty {
            return root.child(
                column()
                    .pt(px(64.))
                    .items_center()
                    .gap_2()
                    .child("暂无符合条件的热点歌曲")
                    .child(
                        div()
                            .text_sm()
                            .opacity(0.65)
                            .child("开始收听后，热点歌曲会显示在这里"),
                    ),
            );
        }
        if self.adding.is_some() || self.field.kind.is_some() {
            root = root.child(self.tools(cx))
        }
        self.feed_rows(root, width, accent, cx)
    }
}

impl Player {
    pub(super) fn verify_hot(&mut self, cx: &mut Context<Self>) {
        let mut m = Meter::default();
        let start = Instant::now();
        for (sec, on) in [(0, true), (15, false), (95, true), (110, true)] {
            m.update(start + Duration::from_secs(sec), on);
            if sec == 15 {
                assert_eq!(m.take(false), (15_000, 0))
            }
        }
        assert_eq!(m.take(false), (15_000, 1));
        assert_eq!(m.take(true), (0, 0));
        assert_eq!(Meter::default().take(true), (0, 1));
        let s = self.shell.as_mut().unwrap();
        let now = Local::now().date_naive();
        let ledger = &mut s.state.listening;
        ledger.add(
            now - chrono::Duration::days(40),
            "expired",
            2_000_000,
            20,
            1,
        );
        ledger.add(now, &s.tracks[0].url, 1_800_000, 6, 2);
        ledger.add(now, &s.tracks[1].url, 599_999, 8, 3);
        assert!(!ledger.contains("expired"));
        assert_eq!(s.hot_indices(Page::WeekHot), vec![0]);
        s.state.listening.add(now, &s.tracks[1].url, 1, 0, 4);
        self.act(Go(Page::Hot), cx);
        self.act(Go(Page::MonthHot), cx);
        assert_eq!(self.shell.as_ref().unwrap().visible, vec![0]);
        self.act(Go(Page::Hot), cx);
        self.act(Go(Page::WeekHot), cx);
        assert_eq!(self.shell.as_ref().unwrap().visible, vec![1, 0]);
        self.act(Play(1), cx);
        assert_eq!(self.audio.as_ref().unwrap().queue.current_index, Some(1));
        println!(
            "PASS weekly and monthly thresholds, calendar rollover, pause exclusion, single count and ranked playback"
        );
        if std::env::var_os("NERI_LEVEL_CAPTURE").is_some() {
            self.act(Preferences(settings::Tab::Quality), cx);
            for (n, i) in [3, 1, 2].into_iter().enumerate() {
                self.act(DefaultLevel(n, i), cx)
            }
            let s = self.shell.as_ref().unwrap();
            let state: State =
                serde_json::from_slice(&serde_json::to_vec(&s.state).unwrap()).unwrap();
            assert_eq!(
                sound::sources().map(|src| state.sound.level(&src)),
                [3, 1, 2]
            );
            assert_eq!(state.listening.plays(&s.tracks[1].url, Page::WeekHot), 8);
            println!(
                "PASS three independent platform quality defaults and local listening ledger JSON reload"
            );
        }
    }
}
