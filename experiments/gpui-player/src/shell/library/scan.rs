use super::*;
use std::collections::HashSet;
use std::time::Instant;
use unicode_normalization::UnicodeNormalization;

#[derive(gpui::IntoElement)]
struct Chip(Div, Instant, bool);
impl gpui::RenderOnce for Chip {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        let t = chrome::ease(self.1.elapsed().as_secs_f32() / 0.18, [0.2, 0., 0., 1.]);
        if t < 1. {
            win.request_animation_frame();
        }
        let fade = if self.2 { 1. - t } else { t };
        let scale = 0.94 + fade * 0.06;
        div()
            .h(px(if fade == 0. && self.2 { 0. } else { 36. }))
            .flex()
            .items_center()
            .child(
                self.0
                    .opacity(fade)
                    .h(px(36. * scale))
                    .text_size(px(13. * scale))
                    .gap(px(8. * scale)),
            )
    }
}

#[derive(Default)]
pub(super) struct Preview {
    entered: std::collections::HashMap<PathBuf, Instant>,
    leaving: Option<(usize, PathBuf, Option<usize>, Instant)>,
    filters: [bool; 3],
    pub(super) total: usize,
    existing: HashSet<usize>,
    duplicates: HashSet<usize>,
}

fn normalize(s: &str) -> String {
    s.nfkc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn fingerprint(t: &TrackInfo) -> Option<(String, Vec<String>, String)> {
    let [title, artist, album] = [&t.title, &t.artist, &t.album].map(|v| normalize(v));
    if [&title, &artist, &album].iter().any(|s| {
        matches!(
            s.as_str(),
            "" | "unknown"
                | "unknown artist"
                | "unknown album"
                | "<unknown>"
                | "未知"
                | "未知艺术家"
                | "未知歌手"
                | "未知专辑"
                | "不明"
                | "__local_files__"
        )
    }) {
        return None;
    }
    let mut artists: Vec<_> = artist
        .split(['/', '、', ',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    artists.sort_unstable();
    artists.dedup();
    (!artists.is_empty()).then_some((title, artists, album))
}

fn key(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    if path.starts_with("//") || path.as_bytes().get(1) == Some(&b':') {
        path.to_lowercase()
    } else {
        path.to_owned()
    }
}

impl Preview {
    pub(super) fn forget(&mut self, i: usize, path: PathBuf, count: Option<usize>) {
        self.entered.remove(&path);
        self.leaving = Some((i, path, count, Instant::now()));
    }
    fn leaving(&self) -> bool {
        self.leaving
            .as_ref()
            .is_some_and(|(_, _, _, at)| at.elapsed().as_millis() < 180)
    }
    pub(super) fn toggle(&mut self, i: usize) {
        if let Some(v) = self.filters.get_mut(i) {
            *v = !*v
        }
    }
    pub(super) fn apply(&mut self, tracks: &[TrackInfo], visible: &mut Vec<usize>, state: &State) {
        self.total = visible.len();
        self.existing.clear();
        self.duplicates.clear();
        let paths: HashSet<_> = state
            .lists
            .iter()
            .flat_map(|(_, urls)| urls.iter().map(|u| key(u)))
            .collect();
        let saved: HashSet<_> = tracks
            .iter()
            .filter(|t| paths.contains(&key(&t.url)))
            .filter_map(fingerprint)
            .collect();
        let mut seen = HashSet::new();
        // Mark duplicates in scan order, before sorting or hiding any rows.
        visible.retain(|&i| {
            let t = &tracks[i];
            let id = fingerprint(t);
            let complete = id.is_some();
            let exists =
                paths.contains(&key(&t.url)) || id.as_ref().is_some_and(|f| saved.contains(f));
            let duplicate = id.is_some_and(|f| !seen.insert(f));
            if exists {
                self.existing.insert(i);
            }
            if duplicate {
                self.duplicates.insert(i);
            }
            !(self.filters[0] && !complete
                || self.filters[1] && exists
                || self.filters[2] && duplicate)
        });
    }
}

impl Shell {
    pub(in crate::shell) fn scan_banner(
        &self,
        alpha: f32,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        let stopping = self.scan_cancel.load(std::sync::atomic::Ordering::Relaxed);
        let progress = self
            .scan_progress
            .try_lock()
            .map(|text| text.clone())
            .unwrap_or_default();
        let (counts, path) = progress.split_once('\n').unwrap_or((&progress, ""));
        let accent = self.state.accent();
        let active = self.loading && !stopping;
        if active {
            win.request_animation_frame();
        }
        let phase = (self.scan_started.elapsed().as_secs_f32() / 1.4).fract();
        let left = 1.32 * chrome::ease(phase, [0.42, 0., 0.58, 1.]) - 0.32;
        row()
            .relative()
            .top(px(-4. * (1. - alpha)))
            .opacity(alpha)
            .gap_4()
            .px_4()
            .py(px(14.))
            .rounded(px(16.))
            .bg(rgb(self.state.card()))
            .when(active, |r| {
                r.child(cloud::Cloud::spinner(self.scan_started, accent))
            })
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(
                        match (self.loading, stopping) {
                            (true, true) => "正在取消扫描…",
                            (true, false) => "正在扫描音乐文件…",
                            (false, true) => "已取消扫描",
                            (false, false) => "扫描完成",
                        },
                    ))
                    .when(!counts.is_empty(), |d| {
                        d.child(div().truncate().text_size(px(13.)).child(counts.to_owned()))
                    })
                    .when(!path.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .opacity(0.65)
                                .text_size(px(12.))
                                .child(path.to_owned()),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .h(px(3.))
                            .rounded_full()
                            .overflow_hidden()
                            .bg(rgba(0x9999aa30))
                            .when(!stopping, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(relative(if active { left } else { 0. }))
                                        .w(relative(if active { 0.32 } else { 1. }))
                                        .h_full()
                                        .rounded_full()
                                        .bg(rgb(accent)),
                                )
                            }),
                    ),
            )
            .when(active, |r| {
                r.child(button("取消扫描", false, CancelScan, cx))
            })
    }

    pub(super) fn scan_heading(&self, cx: &mut Context<Player>) -> Div {
        row()
            .gap_2()
            .flex_wrap()
            .child(
                column()
                    .min_w(px(192.))
                    .flex_1()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(22.))
                            .child("本地音乐库"),
                    )
                    .child(div().opacity(0.65).text_size(px(13.)).child(
                        if self.catalog.indexing.watch_failed {
                            "部分文件夹无法监听，请手动重新扫描"
                        } else if self.folders.is_empty() {
                            "添加音乐文件夹后自动建立曲库"
                        } else {
                            "文件夹变动时自动更新曲库"
                        },
                    )),
            )
            .when(!self.visible.is_empty(), |r| {
                r.child(hero_action(14, Play(0), cx))
                    .child(hero_action(18, PlaylistShuffle, cx))
            })
            .when(!self.loading && !self.state.roots.is_empty(), |r| {
                r.child(hero_action(38, Scan, cx))
            })
            .when(!self.loading, |r| {
                r.child(button("添加文件", false, Import(false), cx))
            })
            .when(
                !self.loading && (!self.folders.is_empty() || self.catalog.scan.total > 0),
                |r| r.child(button("添加文件夹", true, Import(true), cx)),
            )
    }
    pub(super) fn has_chips(&self) -> bool {
        !self.folders.is_empty() || self.catalog.scan.leaving()
    }
    pub(in crate::shell) fn update_chips(&mut self) {
        let times = &mut self.catalog.scan.entered;
        times.retain(|path, _| self.folders.contains_key(path));
        for path in self.folders.keys() {
            times.entry(path.clone()).or_insert_with(Instant::now);
        }
    }
    pub(super) fn scan_folders(&self, cx: &mut Context<Player>) -> impl IntoElement + use<> {
        let mut chips = row().gap_2().flex_wrap();
        let scan = &self.catalog.scan;
        let mut entries: Vec<_> = self
            .state
            .roots
            .iter()
            .enumerate()
            .filter_map(|(i, path)| {
                Some((
                    i,
                    path,
                    self.folders.get(path)?,
                    *scan.entered.get(path)?,
                    false,
                ))
            })
            .collect();
        if scan.leaving()
            && let Some((i, path, count, at)) = &scan.leaving
        {
            let pos = entries.partition_point(|(index, ..)| index < i);
            entries.insert(pos, (*i, path, count, *at, true));
        }
        for (i, path, count, at, leaving) in entries {
            chips = chips.child(Chip(
                row()
                    .gap_2()
                    .h(px(36.))
                    .pl_3()
                    .pr_1()
                    .when(!leaving, |d| menu::folder(d, i, cx))
                    .rounded_lg()
                    .max_w_full()
                    .bg(rgba(0x9494a51c))
                    .text_size(px(13.))
                    .child(symbol(37, 18.).text_color(rgb(if count.is_some() {
                        self.state.accent()
                    } else {
                        0xff6568
                    })))
                    .child(
                        div().truncate().max_w(px(220.)).child(
                            path.file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy()
                                .into_owned(),
                        ),
                    )
                    .child(
                        div()
                            .opacity(0.65)
                            .text_size(px(12.))
                            .child(count.map_or_else(|| "不可用".into(), |n| n.to_string())),
                    )
                    .when(!self.loading && !leaving, |d| {
                        d.child(self.confirm_button(Op::Forget(i), "×", cx))
                    }),
                at,
                leaving,
            ));
        }
        column()
            .max_h(px(88.))
            .id("scan-folders")
            .overflow_y_scroll()
            .child(chips.flex_none())
    }
    pub(in crate::shell) fn scan_checkbox(
        &self,
        i: usize,
        checked: bool,
        cx: &mut Context<Player>,
    ) -> Div {
        row()
            .w(px(28.))
            .h(px(40.))
            .justify_center()
            .cursor_pointer()
            .child(
                row()
                    .size(px(16.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgba(0x999999aa))
                    .justify_center()
                    .when(checked, |d| {
                        d.bg(rgb(self.state.accent()))
                            .text_color(rgb(0x191921))
                            .child(symbol(77, 14.))
                    }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    if p.shell.as_ref().is_some_and(|s| s.batch.is_none()) {
                        p.act(Batch(batch::Op::Begin), cx);
                    }
                    p.act(Batch(batch::Op::Toggle(i)), cx);
                }),
            )
    }
    pub(in crate::shell) fn scan_badges(&self, i: usize) -> Div {
        let scan = &self.catalog.scan;
        let mut badges = row().gap_1().text_size(px(11.));
        for (present, label) in [
            (scan.existing.contains(&i), "已入歌单"),
            (scan.duplicates.contains(&i), "重复"),
        ] {
            if present {
                badges = badges.child(
                    div()
                        .rounded_full()
                        .px_2()
                        .py_1()
                        .bg(rgba(self.state.accent() << 8 | 0x22))
                        .child(label),
                );
            }
        }
        badges
    }
    pub(super) fn scan_skipped(&self, cx: &Context<Player>) -> Div {
        let (count, files) = &self.skipped_files;
        let arrow = if self.show_skipped { "▾" } else { "▸" };
        column()
            .gap_1()
            .child(row().child(button(
                format!("{arrow}  查看跳过的文件（{count}）"),
                false,
                ToggleSkipped,
                cx,
            )))
            .when(self.show_skipped, |d| {
                d.child(
                    column()
                        .id("scan-skipped")
                        .max_h(px(115.))
                        .overflow_y_scroll()
                        .p_3()
                        .gap_2()
                        .rounded_lg()
                        .bg(rgba(0x9494a51c))
                        .children(files.iter().map(|file| {
                            column()
                                .flex_none()
                                .text_size(px(13.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(file.path.trim_start_matches(r"\\?\").to_owned()),
                                )
                                .child(div().opacity(0.7).child(file.reason.clone()))
                        })),
                )
            })
    }
    pub(super) fn scan_controls(&self, cx: &mut Context<Player>) -> Div {
        let scan = &self.catalog.scan;
        let mut filters = row().flex_wrap().gap_3().text_size(px(13.));
        for (i, label) in ["仅显示完整元数据", "隐藏已在歌单中的文件", "隐藏重复元数据"]
            .into_iter()
            .enumerate()
        {
            let checked = scan.filters[i];
            filters = filters.child(
                row()
                    .gap(px(10.))
                    .px_3()
                    .min_h(px(40.))
                    .rounded_lg()
                    .hover(|d| d.bg(rgba(0x99999920)))
                    .cursor_pointer()
                    .child(
                        row()
                            .size(px(16.))
                            .rounded(px(4.))
                            .justify_center()
                            .border_1()
                            .border_color(rgba(0x999999aa))
                            .when(checked, |r| {
                                r.bg(rgb(self.state.accent()))
                                    .text_color(rgb(0x191921))
                                    .child(symbol(77, 14.))
                            }),
                    )
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            p.act(super::super::Action::Catalog(Op::Filter(i)), cx)
                        }),
                    ),
            );
        }
        filters
    }
    pub(super) fn scan_summary(&self) -> Div {
        let scan = &self.catalog.scan;
        div().text_size(px(13.)).opacity(0.68).child(format!(
            "显示 {} / {} 首 · 已入歌单 {} 首 · 重复元数据 {} 首",
            self.visible.len(),
            scan.total,
            scan.existing.len(),
            scan.duplicates.len()
        ))
    }
}
