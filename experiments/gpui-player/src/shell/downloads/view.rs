use super::*;
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Instant, SystemTime},
};

#[derive(Clone, Copy)]
pub(in crate::shell) enum Op {
    Sort(usize),
    Reverse,
    Parallel(usize),
    ResetDir,
    Clear,
    Reveal(usize),
    Again(usize),
    AskDelete(Option<usize>),
    Dismiss,
    Delete,
}
type Info = HashMap<PathBuf, (u64, SystemTime)>;
#[derive(Default)]
pub(in crate::shell) struct Files {
    pub(in crate::shell) row_probe: Option<home::motion::RowProbe>,
    pub(in crate::shell) metadata: Info,
    sort: usize,
    ascending: bool,
    pub(in crate::shell) pending: Vec<(PathBuf, Origin)>,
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
    pub(in crate::shell) fn remove_downloads(
        &mut self,
        files: Vec<(PathBuf, Origin)>,
        cx: &mut Context<Player>,
    ) -> usize {
        let mut n = 0;
        for (path, v) in files {
            if self.state.downloaded.contains(&path)
                && v.matches(&path)
                && self.state.download_origins.get(&path).is_some_and(|a| {
                    a.track.url == v.track.url && a.modified == v.modified && a.bytes == v.bytes
                })
                && std::fs::remove_file(&path).is_ok()
            {
                self.state.downloaded.retain(|x| x != &path);
                self.state.download_origins.remove(&path);
                self.files.metadata.remove(&path);
                n += 1;
            }
        }
        if n > 0 {
            self.save();
            if self.loading {
                self.rescan = true
            } else {
                self.scan(vec![], cx)
            }
        }
        n
    }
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
    fn parallel_selector(&self, cx: &Context<Player>) -> Div {
        select::trigger(
            (1..=8).map(|n| n.to_string()),
            self.state.download_parallelism.clamp(1, 8) - 1,
            |i| crate::shell::Action::Files(Op::Parallel(i + 1)),
            cx,
        )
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
        view.child(self.system_card(
            39,
            "同时下载",
            "修改后立即调度等待中的任务".into(),
            self.parallel_selector(cx),
        ))
        .child(
            self.system_card(
                29,
                "下载目录",
                self.destination()
                    .map_or_else(|| "未设置".into(), |p| storage::display_path(&p)),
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
        let total = self
            .state
            .downloaded
            .iter()
            .filter_map(|p| self.files.metadata.get(p))
            .map(|v| v.0)
            .sum::<u64>();
        let editing = self.field.kind == Some(input::Kind::RecentFilter);
        let inset = (width * 0.032).clamp(18., 44.);
        let inner = width - 2. * inset;
        let narrow = f32::from(win.viewport_size().width) <= 980. || inner < 620.;
        let search = row()
            .min_w_0()
            .when_else(
                narrow,
                |r| r.w_full(),
                |r| r.w(px((width * 0.24).clamp(180., 280.))),
            )
            .h(px(36.))
            .px_3()
            .gap_2()
            .rounded_xl()
            .bg(rgba(0x9999aa18))
            .child(symbol(27, 18.));
        let search = if editing {
            search
                .child(
                    self.field
                        .view(self.focus.clone(), cx)
                        .bg(gpui::transparent_black())
                        .p_0(),
                )
                .when(!self.field.value.is_empty(), |r| {
                    r.child(icon_button(76, false, Cancel, cx))
                })
        } else {
            search
                .cursor_text()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .opacity(0.65)
                        .text_size(px(13.))
                        .child("搜索歌曲、歌手或专辑"),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Edit(input::Kind::RecentFilter), cx)),
                )
        };
        let mut search = Some(search);
        // At minimum window height, wrapped controls and a live job can occupy
        // the entire viewport. Keep the result list reachable below them.
        let viewport = |body: Div| {
            column()
                .min_w_0()
                .min_h_0()
                .flex_1()
                .child(body.id("download-page").overflow_y_scroll())
        };
        let mut root = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(inset))
            .gap(px(if narrow { 8. } else { 12. }))
            .child(
                row()
                    .flex_none()
                    .when_else(
                        narrow,
                        |r| r.flex_col().items_start().pt_2().gap_2(),
                        |r| r.pt_4().mb_2(),
                    )
                    .child(
                        row()
                            .min_w_0()
                            .when_else(narrow, |r| r.w_full(), |r| r.flex_1())
                            .child(icon_button(42, false, Go(self.detail_back), cx))
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .text_size(px(24.))
                                            .font_weight(FontWeight::BOLD)
                                            .child("下载管理"),
                                    )
                                    .child(div().truncate().text_size(px(12.)).opacity(0.7).child(
                                        format!(
                                            "进行中 {active} · 已下载 {} 首 · {:.1} MiB",
                                            self.state.downloaded.len(),
                                            total as f64 / 1048576.
                                        ),
                                    )),
                            ),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .gap_2()
                            .when(narrow, |r| r.w_full())
                            .when(
                                jobs.iter().any(|j| !j.running && !j.waiting && !j.hidden),
                                |r| r.child(button("清除已结束", false, Files(Op::Clear), cx)),
                            )
                            .child(
                                row()
                                    .flex_none()
                                    .gap_2()
                                    .child("同时下载")
                                    .child(self.parallel_selector(cx)),
                            )
                            .child(icon_button(38, false, Scan, cx))
                            .when(active > 0, |r| {
                                r.child(
                                    button("全部取消", false, CancelAllDownloads, cx)
                                        .text_color(rgb(0xef747e)),
                                )
                            }),
                    ),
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
                        .min_h(px(78.))
                        .max_h(px(if narrow { 156. } else { 208. }))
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
                                                        .child(
                                                            [
                                                                song_row::artist(&j.track.artist),
                                                                j.status.as_str(),
                                                            ]
                                                            .into_iter()
                                                            .filter(|v| !v.is_empty())
                                                            .collect::<Vec<_>>()
                                                            .join(" · "),
                                                        ),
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
                .flex_none()
                .when(narrow, |r| r.flex_col().items_start())
                .gap_2()
                .child(
                    column()
                        .when(!narrow, |r| r.flex_1())
                        .min_w(px(110.))
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child("已下载"),
                        )
                        .child(div().text_size(px(12.)).opacity(0.7).child(
                            if editing && !self.field.value.trim().is_empty() {
                                format!("找到 {n} 首歌曲")
                            } else {
                                format!("共 {n} 首歌曲")
                            },
                        )),
                )
                .child(
                    row()
                        .min_w_0()
                        .flex_wrap()
                        .gap_2()
                        .when_else(
                            narrow,
                            |r| r.w_full(),
                            |r| r.justify_end().max_w(px((inner - 118.).max(0.))),
                        )
                        .child(select::trigger(
                            ["下载时间", "歌曲标题", "歌手", "文件大小"],
                            self.files.sort,
                            |i| Files(Op::Sort(i)),
                            cx,
                        ))
                        .child(button(
                            if self.files.ascending { "↑" } else { "↓" },
                            false,
                            Files(Op::Reverse),
                            cx,
                        ))
                        .when(!narrow, |r| r.children(search.take()))
                        .when(!self.state.downloaded.is_empty(), |r| {
                            if let Some(b) = &self.batch {
                                let all = n > 0
                                    && self
                                        .visible
                                        .iter()
                                        .all(|&i| b.urls.contains(&self.tracks[i].url));
                                r.child(button(
                                    if all { "取消全选" } else { "全选" },
                                    false,
                                    Batch(batch::Op::All),
                                    cx,
                                ))
                                .when_else(
                                    b.urls.is_empty(),
                                    |r| r.child(div().opacity(0.4).child("删除所选 (0)")),
                                    |r| {
                                        r.child(
                                            button(
                                                format!("删除所选 ({})", b.urls.len()),
                                                false,
                                                Files(Op::AskDelete(None)),
                                                cx,
                                            )
                                            .text_color(rgb(0xf45368)),
                                        )
                                    },
                                )
                                .child(button(
                                    "取消",
                                    false,
                                    Batch(batch::Op::Cancel),
                                    cx,
                                ))
                            } else {
                                r.child(
                                    row()
                                        .gap_1()
                                        .px_3()
                                        .h(px(36.))
                                        .rounded_full()
                                        .cursor_pointer()
                                        .hover(|d| d.bg(rgba(0x9999aa20)))
                                        .text_color(rgb(self.state.accent()))
                                        .child(symbol(43, 18.))
                                        .child("多选")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|p, _, _, cx| {
                                                p.act(Batch(batch::Op::Begin), cx)
                                            }),
                                        ),
                                )
                            }
                        })
                        .children(search),
                ),
        );
        if n == 0 {
            return viewport(
                root.child(
                    column()
                        .flex_1()
                        .min_h(px(100.))
                        .justify_center()
                        .items_center()
                        .gap_3()
                        .child(symbol(4, 48.).opacity(0.35))
                        .child(if self.state.downloaded.is_empty() {
                            "暂无下载 · 可从音乐服务器下载原文件"
                        } else {
                            "没有匹配的本地文件"
                        }),
                ),
            );
        }
        viewport(root.child(
            uniform_list(
                "completed-downloads",
                n,
                cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                    let s = p.shell.as_ref().unwrap();
                    range
                        .filter_map(|i| {
                            let key = *s.visible.get(i)?;
                            let t = s.tracks.get(key)?;
                            let info = s.files.metadata.get(Path::new(&t.url));
                            let origin = s.state.download_origins.get(Path::new(&t.url));
                            let source = match origin.map(|o| &o.track.source) {
                                Some(neri_model::TrackSource::Netease) => "网易云音乐",
                                Some(neri_model::TrackSource::Bilibili) => "哔哩哔哩",
                                Some(neri_model::TrackSource::Youtube) => "YouTube Music",
                                Some(neri_model::TrackSource::Mod) => "模组",
                                Some(_) => "音乐服务器",
                                None => "本地",
                            };
                            let picking = s.batch.is_some();
                            let playing = p
                                .audio
                                .as_ref()
                                .and_then(|a| a.queue.current())
                                .is_some_and(|current| current.url == t.url);
                            let line = row().when(!picking, |d| menu::track(d, i, None, cx));
                            let picked = s.batch.as_ref().is_some_and(|b| b.urls.contains(&t.url));
                            let hover = win.use_keyed_state(("download-hover", key), cx, |_, _| {
                                (false, RefCell::new([chrome::Transition::default(), chrome::Transition::default()]))
                            });
                            let (over, motion) = hover.read(cx);
                            let probe = s.files.row_probe.as_ref().filter(|_| i == 0);
                            let over = probe.map_or(*over, home::motion::RowProbe::over);
                            let ease = [0.25, 0.1, 0.25, 1.];
                            let fade = motion.borrow_mut()[0].sample(over, 150., ease, win);
                            let tools = motion.borrow_mut()[1].sample(over || picked, 150., ease, win);
                            let control = |id, op, enabled| {
                                row()
                                    .size(px(34.))
                                    .rounded_full()
                                    .justify_center()
                                    .child(symbol(id, 19.))
                                    .when(id == 26, |d| d.text_color(rgb(0xf45368)))
                                    .when_else(
                                        enabled,
                                        |d| d.cursor_pointer().hover(|d| d.bg(rgba(0x9999aa26))),
                                        |d| d.opacity(0.32),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| {
                                            cx.stop_propagation();
                                            if enabled {
                                                p.act(Files(op), cx)
                                            }
                                        }),
                                    )
                            };
                            let action = if s.batch.is_some() {
                                Batch(batch::Op::Toggle(i))
                            } else {
                                Play(i)
                            };
                            let meta = [song_row::artist(&t.artist), song_row::album(&t.album)]
                                .into_iter()
                                .filter(|v| !v.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ");
                            let cover = div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_none()
                                .size(px(52.))
                                .rounded(px(14.))
                                .overflow_hidden()
                                .bg(rgba(0x9999aa22));
                            let cover = if let Some(path) = &t.cover_url {
                                cover.child(img(PathBuf::from(path)).size_full().object_fit(ObjectFit::Cover))
                            } else {
                                cover.child(symbol(1, 22.))
                            };
                            Some(
                                line.relative().w_full()
                                    .when_some(probe, |d, probe| d.child(probe.sample([fade, tools])))
                                    .h(px(70.))
                                    .gap(px(if inner < 480. { 6. } else { 12. }))
                                    .px(px(10.))
                                    .rounded_xl()
                                    .id(("download-row", key))
                                    .on_hover(move |over, win, cx| {
                                        hover.update(cx, |v, _| v.0 = *over);
                                        win.refresh();
                                    })
                                    .cursor_pointer()
                                    .bg(rgba(0x9999aa00 | (32. * fade) as u32))
                                    .when(playing, |d| d.bg(rgba(s.state.accent() << 8 | 31)).border_1().border_color(rgba(s.state.accent() << 8 | 115)))
                                    .when(picked, |d| d.bg(rgba(s.state.accent() << 8 | 33)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                                            if picking
                                                || p.shell
                                                    .as_ref()
                                                    .unwrap()
                                                    .state
                                                    .prefs
                                                    .play_click(e.click_count)
                                            {
                                                p.act(action, cx)
                                            }
                                        }),
                                    )
                                    .when(s.batch.is_some(), |d| {
                                        d.child(batch::indicator(picked, s.state.accent()))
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
                                                .bg(rgba(0x00000061))
                                                .text_color(rgb(0xffffff))
                                                .opacity(fade)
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
                                                    .when(playing, |d| {
                                                        d.text_color(rgb(s.state.accent()))
                                                    })
                                                    .child(t.title.clone()),
                                            )
                                            .when(!meta.is_empty(), |v| {
                                                v.child(
                                                    div()
                                                        .text_size(px(12.))
                                                        .truncate()
                                                        .opacity(0.7)
                                                        .child(meta),
                                                )
                                            }),
                                    )
                                    .when(inner > 720., |d| {
                                        d.child(
                                            div()
                                                .w(px(112.))
                                                .text_size(px(12.))
                                                .opacity(0.7)
                                                .child(source),
                                        )
                                    })
                                    .when_some(info.filter(|_| inner > 480.), |d, (size, date)| {
                                        d.child(
                                            div().w(px(84.)).text_right().text_size(px(12.)).opacity(0.7).child(format!(
                                                "{:.1} MiB",
                                                *size as f64 / 1048576.
                                            )),
                                        )
                                        .when(
                                            inner > 590.,
                                            |d| {
                                                d.child(
                                                    div().w(px(116.)).text_right().opacity(0.7).text_size(px(12.)).child(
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
                                    .child(
                                        row()
                                            .flex_none()
                                            .opacity(tools)
                                            .gap(px(2.))
                                            .child(control(37, Op::Reveal(i), true))
                                            .child(control(
                                                38,
                                                Op::Again(i),
                                                origin
                                                    .is_some_and(|o| !s.downloads.active(&o.track)),
                                            ))
                                            .child(control(
                                                26,
                                                Op::AskDelete(Some(i)),
                                                origin.is_some(),
                                            )),
                                    ),
                            )
                        })
                        .collect()
                }),
            )
            .w_full()
            .min_h(px(70. * n.min(2) as f32))
            .flex_1(),
        ))
    }
}
impl Player {
    pub(in crate::shell) fn file_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        match op {
            Op::Reveal(i) | Op::Again(i) => {
                let Some(path) = s
                    .visible
                    .get(i)
                    .and_then(|&i| s.tracks.get(i))
                    .map(|t| Path::new(&t.url))
                else {
                    return;
                };
                if !s.state.downloaded.iter().any(|p| p == path) {
                    return;
                }
                if matches!(op, Op::Reveal(_)) {
                    cx.reveal_path(path)
                } else if let Some(origin) = s
                    .state
                    .download_origins
                    .get(path)
                    .filter(|o| !s.downloads.active(&o.track))
                {
                    let track = origin.track.clone();
                    if s.destination().is_none() {
                        s.show_notice("请先设置下载目录".into(), cx)
                    } else {
                        self.queue_downloads(vec![track], cx)
                    }
                }
                return;
            }
            Op::AskDelete(index) => {
                let paths: Vec<_> = if let Some(i) = index {
                    s.visible
                        .get(i)
                        .and_then(|&i| s.tracks.get(i))
                        .map(|t| PathBuf::from(&t.url))
                        .into_iter()
                        .collect()
                } else {
                    s.batch
                        .iter()
                        .flat_map(|b| b.urls.iter().map(PathBuf::from))
                        .collect()
                };
                s.files.pending = paths
                    .iter()
                    .filter_map(|p| Some((p.clone(), s.state.download_origins.get(p)?.clone())))
                    .collect();
                if s.files.pending.len() != paths.len() {
                    s.files.pending.clear();
                    s.show_notice("所选文件缺少下载记录，无法安全删除".into(), cx);
                }
                return;
            }
            Op::Dismiss => {
                s.files.pending.clear();
                return;
            }
            Op::Delete => {
                let files = std::mem::take(&mut s.files.pending);
                let total = files.len();
                if total == 0 || s.page != Page::Downloads {
                    return;
                }
                let n = s.remove_downloads(files, cx);
                s.batch = None;
                s.show_notice(
                    if n == total {
                        format!("已删除 {n} 个文件")
                    } else {
                        format!("已删除 {n} 个文件，{} 个文件已变更或无法删除", total - n)
                    },
                    cx,
                );
            }
            Op::ResetDir => {
                if !s.downloads.busy() {
                    s.state.download_dir = None;
                    s.save()
                }
            }
            Op::Sort(i) => s.files.sort = i.min(3),
            Op::Reverse => s.files.ascending = !s.files.ascending,
            Op::Parallel(n) => {
                s.state.download_parallelism = n.clamp(1, 8);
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
        for path in &s.state.downloaded {
            let (bytes, modified) = s.files.metadata[path];
            let mut track = s
                .tracks
                .iter()
                .find(|t| Path::new(&t.url) == path)
                .unwrap()
                .clone();
            track.source = neri_model::TrackSource::Netease;
            track.url = "netease:preview".into();
            s.state.download_origins.insert(
                path.clone(),
                Origin {
                    track,
                    bytes,
                    modified,
                },
            );
        }
        assert_eq!(s.files.metadata.len(), 2);
        self.act(Go(Page::Downloads), cx);
        self.act(Files(Op::Parallel(3)), cx);
        assert_eq!(self.shell.as_ref().unwrap().state.download_parallelism, 3);
        self.act(Files(Op::Sort(1)), cx);
        let first = self.item(0).unwrap().url.clone();
        self.act(Files(Op::Reverse), cx);
        assert_eq!(self.item(1).unwrap().url, first);
        self.act(Edit(input::Kind::RecentFilter), cx);
        self.shell.as_mut().unwrap().field.value = "missing__92746".into();
        self.refresh();
        assert!(self.item(0).is_none());
        self.act(Cancel, cx);
        assert!(self.item(1).is_some());
        self.act(Files(Op::AskDelete(Some(0))), cx);
        assert_eq!(self.shell.as_ref().unwrap().files.pending.len(), 1);
        self.act(Files(Op::Dismiss), cx);
        self.act(Batch(batch::Op::Begin), cx);
        self.act(Batch(batch::Op::All), cx);
        self.act(Files(Op::AskDelete(None)), cx);
        assert_eq!(self.shell.as_ref().unwrap().files.pending.len(), 2);
        self.act(Files(Op::Dismiss), cx);
        self.act(Batch(batch::Op::Cancel), cx);
        assert!(self.shell.as_ref().unwrap().files.pending.is_empty());
        assert!(
            self.shell
                .as_ref()
                .unwrap()
                .state
                .downloaded
                .iter()
                .all(|p| p.is_file())
        );
        println!("PASS cancel single and batch download removal, both files retained");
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
