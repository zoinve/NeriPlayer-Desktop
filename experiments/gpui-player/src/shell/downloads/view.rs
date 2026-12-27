use super::*;
use std::{
    collections::HashMap,
    time::{Instant, SystemTime},
};

#[derive(Clone, Copy)]
pub(in crate::shell) enum Op {
    Sort,
    Reverse,
    Parallel(i8),
    ResetDir,
    Clear,
}
type Info = HashMap<PathBuf, (u64, SystemTime)>;
#[derive(Default)]
pub(in crate::shell) struct Files {
    pub(in crate::shell) metadata: Info,
    sort: usize,
    ascending: bool,
}
pub(in crate::shell) fn metadata(paths: Vec<PathBuf>) -> Info {
    paths
        .into_iter()
        .filter_map(|p| {
            let m = p.metadata().ok()?;
            Some((p, (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH))))
        })
        .collect()
}
impl Job {
    fn bar(&self, win: &mut Window) -> Div {
        let seconds = self.updated.elapsed().as_secs_f32();
        let (left, width) = match self.progress {
            Some(value) => {
                let x = (seconds / 0.18).min(1.);
                if x < 1. {
                    win.request_animation_frame()
                }
                (
                    0.,
                    self.from + (value - self.from) * chrome::ease(x, [0.25, 0.1, 0.25, 1.]),
                )
            }
            None if self.running => {
                win.request_animation_frame();
                let x = chrome::ease((seconds / 1.2).fract(), [0.42, 0., 0.58, 1.]);
                ((-1. + 3.8 * x) * 0.36, 0.36)
            }
            None => (0., 0.),
        };
        div()
            .relative()
            .h(px(6.))
            .mt_2()
            .rounded_full()
            .overflow_hidden()
            .bg(rgba(0x9999aa30))
            .child(
                div()
                    .absolute()
                    .left(relative(left))
                    .w(relative(width))
                    .min_w(px(4.))
                    .h_full()
                    .rounded_full()
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgb(0x9479ed), 0.),
                        linear_color_stop(rgb(0xc3b2ff), 1.),
                    ))
                    .when(!self.running && !self.waiting, |d| {
                        d.bg(rgb(if self.stop.load(Ordering::Acquire) {
                            0x98939f
                        } else {
                            0xff8085
                        }))
                    }),
            )
    }
}
impl Shell {
    pub(in crate::shell) fn download_indices(&self) -> Vec<usize> {
        let lookup: HashMap<_, _> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.source == neri_model::TrackSource::Local)
            .map(|(i, t)| (Path::new(&t.url), i))
            .collect();
        let mut ids: Vec<_> = self
            .state
            .downloaded
            .iter()
            .filter_map(|p| lookup.get(p.as_path()).copied())
            .collect();
        let info = |i: usize| self.files.metadata.get(Path::new(&self.tracks[i].url));
        match self.files.sort {
            1 => ids.sort_by_cached_key(|&i| self.tracks[i].title.to_lowercase()),
            2 => ids.sort_by_cached_key(|&i| self.tracks[i].artist.to_lowercase()),
            3 => ids.sort_by_key(|&i| info(i).map(|m| m.0)),
            _ => ids.sort_by_key(|&i| info(i).map(|m| m.1)),
        }
        if !self.files.ascending {
            ids.reverse()
        }
        ids
    }
    pub(in crate::shell) fn download_preferences(
        &self,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        use crate::shell::Action::*;
        let tasks: Vec<_> = self
            .downloads
            .0
            .iter()
            .enumerate()
            .filter(|(_, j)| j.running || j.waiting)
            .collect();
        let mut view = column().gap_3().child(
            self.system_card(
                4,
                "下载管理",
                format!(
                    "{} 项任务 · 已下载 {} 首",
                    tasks.len(),
                    self.state.downloaded.len()
                ),
                row()
                    .when(!tasks.is_empty(), |r| {
                        r.child(button("全部取消", false, CancelAllDownloads, cx))
                    })
                    .child(button("查看下载", true, Go(Page::Downloads), cx)),
            ),
        );
        for (i, job) in tasks {
            view = view.child(
                column()
                    .child(self.system_card(
                        4,
                        &job.track.title,
                        job.status.clone(),
                        button("取消", false, CancelDownload(i), cx),
                    ))
                    .child(job.bar(win)),
            );
        }
        view.child(
            self.system_card(
                39,
                "同时下载",
                "修改后立即调度等待中的任务".into(),
                row()
                    .child(icon_button(23, false, Files(Op::Parallel(-1)), cx))
                    .child(format!(
                        "{} 个",
                        self.state.download_parallelism.clamp(1, 8)
                    ))
                    .child(icon_button(24, false, Files(Op::Parallel(1)), cx)),
            ),
        )
        .child(
            self.system_card(
                29,
                "下载目录",
                self.destination()
                    .map_or_else(|| "未设置".into(), |p| p.display().to_string()),
                row()
                    .when(self.downloads.busy(), |r| r.child("任务结束后可更改"))
                    .when(!self.downloads.busy(), |r| {
                        r.child(button("选择目录", false, DownloadDir, cx))
                            .when(self.state.download_dir.is_some(), |r| {
                                r.child(button("重置", false, Files(Op::ResetDir), cx))
                            })
                    }),
            ),
        )
    }
    pub(in crate::shell) fn download_view(
        &self,
        width: f32,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        use crate::shell::Action::*;
        let jobs = &self.downloads.0;
        let active = jobs.iter().filter(|j| j.running || j.waiting).count();
        let mut root =
            column()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .px(px((width * 0.032).clamp(18., 44.)))
                .gap_3()
                .child(self.feed_header(
                    width,
                    "下载管理",
                    input::Kind::RecentFilter,
                    !self.state.downloaded.is_empty(),
                    cx,
                ))
                .child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .child(button("下载目录", false, DownloadDir, cx))
                        .child(
                            div().flex_1().min_w_0().truncate().opacity(0.65).child(
                                self.destination().unwrap_or_default().display().to_string(),
                            ),
                        )
                        .when(
                            jobs.iter().any(|j| !j.running && !j.waiting && !j.hidden),
                            |r| r.child(button("清除已结束", false, Files(Op::Clear), cx)),
                        )
                        .child("并发数")
                        .child(icon_button(23, false, Files(Op::Parallel(-1)), cx))
                        .child(self.state.download_parallelism.clamp(1, 8).to_string())
                        .child(icon_button(24, false, Files(Op::Parallel(1)), cx))
                        .child(icon_button(38, false, Scan, cx))
                        .when(active > 0, |r| {
                            r.child(
                                button("全部取消", false, CancelAllDownloads, cx)
                                    .text_color(rgb(0xef747e)),
                            )
                        }),
                );
        if self.adding.is_some() {
            root = root.child(self.tools(cx))
        }
        if !self.status.is_empty() {
            root = root.child(div().opacity(0.7).truncate().child(self.status.clone()))
        }
        if jobs.iter().any(|j| !j.completed && !j.hidden) {
            root = root
                .child(
                    row()
                        .child(symbol(4, 20.))
                        .child(format!("下载任务 · {active} 进行中")),
                )
                .child(
                    column()
                        .id("download-jobs")
                        .max_h(px(208.))
                        .overflow_y_scroll()
                        .gap_1()
                        .children(
                            jobs.iter()
                                .enumerate()
                                .rev()
                                .filter(|(_, j)| !j.completed && !j.hidden)
                                .map(|(i, j)| {
                                    row()
                                        .flex_none()
                                        .h(px(78.))
                                        .rounded_xl()
                                        .px_3()
                                        .bg(rgba(0x9999aa13))
                                        .child(symbol(4, 26.))
                                        .child(
                                            column()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(j.track.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(12.))
                                                        .opacity(0.7)
                                                        .child(format!(
                                                            "{} · {}",
                                                            j.track.artist, j.status
                                                        )),
                                                )
                                                .child(j.bar(win)),
                                        )
                                        .child(if j.running || j.waiting {
                                            mods::probe(
                                                button("取消", false, CancelDownload(i), cx),
                                                self.smoke
                                                    && j.progress.is_some_and(|v| v > 0. && v < 1.),
                                                "cancel-job".into(),
                                            )
                                        } else {
                                            mods::probe(
                                                button("重试", false, RetryDownload(i), cx),
                                                self.smoke && j.status == "已取消",
                                                "retry-job".into(),
                                            )
                                        })
                                }),
                        ),
                );
        }
        let n = self.visible.len();
        root = root.child(
            row()
                .flex_wrap()
                .child(div().font_weight(FontWeight::BOLD).child("已下载"))
                .when(n > 0 || self.batch.is_some(), |r| {
                    r.child(self.batch_toolbar(n, cx))
                })
                .child(div().flex_1())
                .child(button(
                    ["日期", "标题", "歌手", "大小"][self.files.sort],
                    false,
                    Files(Op::Sort),
                    cx,
                ))
                .child(button(
                    if self.files.ascending {
                        "↑ 升序"
                    } else {
                        "↓ 降序"
                    },
                    false,
                    Files(Op::Reverse),
                    cx,
                )),
        );
        if n == 0 {
            return root.child(
                column()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_3()
                    .child(symbol(4, 48.).opacity(0.35))
                    .child(if self.state.downloaded.is_empty() {
                        "暂无下载 · 可从音乐服务器下载原文件"
                    } else {
                        "没有匹配的本地文件"
                    }),
            );
        }
        root.child(
            uniform_list(
                "completed-downloads",
                n,
                cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                    let s = p.shell.as_ref().unwrap();
                    range
                        .filter_map(|i| {
                            let t = s.tracks.get(*s.visible.get(i)?)?;
                            let info = s.files.metadata.get(Path::new(&t.url));
                            let picked = s.batch.as_ref().is_some_and(|b| b.urls.contains(&t.url));
                            let action = if s.batch.is_some() {
                                Batch(batch::Op::Toggle(i))
                            } else {
                                Play(i)
                            };
                            let cover = div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(44.))
                                .rounded_lg()
                                .bg(rgba(0x9999aa22));
                            let cover = if let Some(path) = &t.cover_url {
                                cover.child(img(PathBuf::from(path)).size_full().rounded_lg())
                            } else {
                                cover.child(symbol(1, 22.))
                            };
                            Some(
                                row()
                                    .w_full()
                                    .h(px(64.))
                                    .px_3()
                                    .rounded_xl()
                                    .group("download")
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgba(0x9999aa20)))
                                    .when(picked, |d| d.bg(rgba(0x9878ff34)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| p.act(action, cx)),
                                    )
                                    .when(s.batch.is_some(), |d| {
                                        d.child(if picked { "☑" } else { "☐" })
                                    })
                                    .child(
                                        cover.relative().child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .justify_center()
                                                .items_center()
                                                .rounded_lg()
                                                .bg(rgba(0x00000077))
                                                .text_color(rgb(0xffffff))
                                                .opacity(0.)
                                                .group_hover("download", |d| d.opacity(1.))
                                                .child(symbol(14, 24.)),
                                        ),
                                    )
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(t.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .truncate()
                                                    .opacity(0.7)
                                                    .child(format!("{}  {}", t.artist, t.album)),
                                            ),
                                    )
                                    .when_some(info, |d, (size, date)| {
                                        d.child(
                                            div().text_size(px(12.)).opacity(0.7).child(format!(
                                                "{:.1} MiB",
                                                *size as f64 / 1048576.
                                            )),
                                        )
                                        .when(
                                            width > 640.,
                                            |d| {
                                                d.child(
                                                    div().opacity(0.7).text_size(px(12.)).child(
                                                        chrono::DateTime::<chrono::Local>::from(
                                                            *date,
                                                        )
                                                        .format("%Y/%m/%d")
                                                        .to_string(),
                                                    ),
                                                )
                                            },
                                        )
                                    })
                                    .child(time(t.duration_ms)),
                            )
                        })
                        .collect()
                }),
            )
            .w_full()
            .flex_1(),
        )
    }
}
impl Player {
    pub(in crate::shell) fn file_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        match op {
            Op::ResetDir => {
                if !s.downloads.busy() {
                    s.state.download_dir = None;
                    s.save()
                }
            }
            Op::Sort => s.files.sort = (s.files.sort + 1) % 4,
            Op::Reverse => s.files.ascending = !s.files.ascending,
            Op::Parallel(delta) => {
                s.state.download_parallelism =
                    (s.state.download_parallelism.clamp(1, 8) as i8 + delta).clamp(1, 8) as usize;
                s.save();
                self.schedule_downloads(cx);
            }
            // Callbacks use stable vector indices, so don't shift live jobs.
            Op::Clear => {
                for j in &mut s.downloads.0 {
                    if !j.running && !j.waiting {
                        j.hidden = true
                    }
                }
            }
        }
        self.refresh();
    }
    pub(in crate::shell) fn verify_download_view(&mut self, cx: &mut Context<Self>) {
        use crate::shell::Action::*;
        let s = self.shell.as_mut().unwrap();
        s.state.downloaded = s
            .tracks
            .iter()
            .filter(|t| t.source == neri_model::TrackSource::Local)
            .take(2)
            .map(|t| PathBuf::from(&t.url))
            .collect();
        s.files.metadata = metadata(s.state.downloaded.clone());
        assert_eq!(s.files.metadata.len(), 2);
        self.act(Go(Page::Downloads), cx);
        self.act(Files(Op::Parallel(1)), cx);
        assert_eq!(self.shell.as_ref().unwrap().state.download_parallelism, 3);
        self.act(Files(Op::Sort), cx);
        let first = self.item(0).unwrap().url.clone();
        self.act(Files(Op::Reverse), cx);
        assert_eq!(self.item(1).unwrap().url, first);
        self.act(Edit(input::Kind::RecentFilter), cx);
        self.shell.as_mut().unwrap().field.value = "missing__92746".into();
        self.refresh();
        assert!(self.item(0).is_none());
        self.act(Cancel, cx);
        assert!(self.item(1).is_some());
        let s = self.shell.as_mut().unwrap();
        for progress in [Some(0.68), None] {
            s.downloads.0.push(Job {
                track: s.tracks[s.visible[s.downloads.0.len()]].clone(),
                dir: PathBuf::new(),
                stop: Default::default(),
                waiting: false,
                running: true,
                completed: false,
                hidden: false,
                progress,
                from: 0.4,
                updated: Instant::now(),
                status: if progress.is_some() {
                    "68% · 4.2 MiB"
                } else {
                    "正在连接"
                }
                .into(),
            });
        }
        println!(
            "PASS download file metadata, parallelism 2 -> 3, sort reversal, search and reset"
        );
    }
}
