use super::*;
use serde_json::Value;

#[derive(Clone, Default)]
struct Content {
    shelf: Shelf,
    reasons: HashMap<String, String>,
}
impl Content {
    fn parse(id: usize, data: &Value) -> Self {
        let mut reasons = HashMap::new();
        if id == 1 {
            for (path, key) in [
                ("recommendReasons", "songId"),
                ("dailySongs", "id"),
                ("songs", "id"),
            ] {
                for item in data["data"][path].as_array().into_iter().flatten() {
                    let key = item[key]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| item[key].to_string());
                    if let Some(text) = ["reason", "recommendReason"]
                        .iter()
                        .filter_map(|k| item[*k].as_str())
                        .map(str::trim)
                        .find(|s| !s.is_empty() && *s != "null")
                    {
                        reasons.entry(key).or_insert_with(|| text.to_owned());
                    }
                }
            }
        }
        Self {
            shelf: Shelf::parse_limit(id, data, 100),
            reasons,
        }
    }
}

pub(in crate::shell) struct Full {
    id: usize,
    current: Content,
    dates: Vec<String>,
    shown: usize,
    history: HashMap<usize, Content>,
    request: Arc<()>,
    loading: bool,
    failed: bool,
    entered: Instant,
}
impl Full {
    pub(in crate::shell) fn check(&self) -> bool {
        if self.loading || self.entered.elapsed().as_millis() < 2400 {
            return false;
        }
        assert!(!self.failed && (1..=100).contains(&self.current.shelf.len()));
        let rows = (1..=110)
            .map(|i| serde_json::json!({"id":i,"name":"test","reason":"fallback"}))
            .collect::<Vec<_>>();
        let parsed = Content::parse(
            1,
            &serde_json::json!({"data":{"songs":rows,"recommendReasons":[{"songId":"1","reason":"preferred"}]}}),
        );
        assert_eq!(parsed.shelf.len(), 100);
        assert_eq!(parsed.reasons["1"], "preferred");
        assert_eq!(parsed.reasons["2"], "fallback");
        println!(
            "PASS online {} count={} and daily fixture limit/reasons",
            BLOCKS[self.id].0,
            self.current.shelf.len()
        );
        true
    }
    pub(in crate::shell) fn tracks(&self) -> &[TrackInfo] {
        &self.current.shelf.songs
    }
    pub(in crate::shell) fn indices(&self, field: &input::Field) -> Vec<usize> {
        let query = if field.kind == Some(input::Kind::PlaylistFilter) {
            field.value.trim().to_lowercase()
        } else {
            String::new()
        };
        let shelf = &self.current.shelf;
        (0..shelf.len())
            .filter(|&i| {
                if query.is_empty() {
                    return true;
                }
                let text = if let Some(t) = shelf.songs.get(i) {
                    format!("{} {} {}", t.title, t.artist, t.album)
                } else {
                    shelf.lists[i].title.clone()
                }
                .to_lowercase();
                query.split_whitespace().all(|k| text.contains(k))
            })
            .collect()
    }
}

impl Player {
    pub(in crate::shell::home) fn open_full(&mut self, id: usize, cx: &mut Context<Self>) {
        if !matches!(id, 1 | 6 | 9..=13) {
            return;
        }
        let s = self.shell.as_mut().unwrap();
        if matches!(id, 1 | 10) && s.cloud.session.is_none() {
            return self.act(Action::Go(Page::Netease), cx);
        }
        let shelf = if id == 1 {
            Shelf {
                songs: s.home.daily.clone(),
                ..Default::default()
            }
        } else {
            s.home.browse.sections.get(&id).cloned().unwrap_or_default()
        };
        s.field = Default::default();
        s.batch = None;
        s.home.full = Some(Full {
            id,
            current: Content {
                shelf,
                ..Default::default()
            },
            dates: vec![String::new()],
            shown: 0,
            history: HashMap::new(),
            request: Arc::new(()),
            loading: false,
            failed: false,
            entered: Instant::now(),
        });
        self.refresh();
        self.load_full(None, cx);
    }
    pub(in crate::shell::home) fn load_full(
        &mut self,
        select: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let s = self.shell.as_mut().unwrap();
        let Some(f) = s.home.full.as_mut() else {
            return;
        };
        let i = select.unwrap_or(f.shown);
        let Some(date) = f.dates.get(i).cloned() else {
            return;
        };
        f.request = Arc::new(());
        let token = f.request.clone();
        f.failed = false;
        if select.is_some()
            && let Some(content) = f.history.get(&i)
        {
            f.current = content.clone();
            f.shown = i;
            f.loading = false;
            self.refresh();
            return;
        }
        f.loading = true;
        let id = f.id;
        let dates = id == 1 && f.dates.len() == 1;
        let session = s.cloud.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let api = session.or_else(|| cloud::session().ok())?;
                    cloud::runtime().ok()?.block_on(async {
                        let fetch = async {
                            if date.is_empty() {
                                api.get_home_section(BLOCKS[id].0, Some(100), false).await
                            } else {
                                api.get_daily_history_songs(&date).await
                            }
                        };
                        let (data, history) = tokio::join!(fetch, async {
                            if dates {
                                api.get_daily_history_dates().await.ok()
                            } else {
                                None
                            }
                        });
                        let data = data.ok()?;
                        if data["code"].as_i64().is_some_and(|v| v != 200) {
                            return None;
                        }
                        let mut days: Vec<_> = history
                            .as_ref()
                            .and_then(|v| v["data"]["dates"].as_array())
                            .into_iter()
                            .flatten()
                            .filter_map(|d| d.as_str()?.trim().parse::<chrono::NaiveDate>().ok())
                            .collect();
                        days.sort_unstable();
                        days.dedup();
                        Some((Content::parse(id, &data), days))
                    })
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let Some(f) = p
                    .shell
                    .as_mut()
                    .and_then(|s| s.home.full.as_mut())
                    .filter(|f| Arc::ptr_eq(&f.request, &token))
                else {
                    return;
                };
                f.loading = false;
                if let Some((content, days)) = result {
                    f.dates
                        .extend(days.into_iter().rev().map(|d| d.to_string()));
                    if i != 0 {
                        f.history.insert(i, content.clone());
                    }
                    f.shown = i;
                    f.current = content;
                } else {
                    f.failed = true
                }
                p.refresh();
                cx.notify()
            });
        })
        .detach();
    }
}

impl Shell {
    pub(in crate::shell::home) fn full_view(
        &mut self,
        width: f32,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        let f = self.home.full.as_ref().unwrap();
        let shelf = &f.current.shelf;
        let songs = matches!(f.id, 1 | 6);
        let gutter = (width * 0.026).clamp(18., 36.).max((width - 1480.) / 2.);
        let w = (width - 2. * gutter).max(120.);
        let elapsed = f.entered.elapsed().as_secs_f32() * 1000.;
        let mut search = row()
            .h(px(36.))
            .max_w(px(360.))
            .flex_1()
            .rounded_full()
            .px_3()
            .bg(rgba(0x9999aa22))
            .child(symbol(27, 18.));
        search = if self.field.kind == Some(input::Kind::PlaylistFilter) {
            search
                .child(self.field.view(self.focus.clone(), cx))
                .child(button("关闭", false, Action::Cancel, cx))
        } else {
            search
                .cursor_text()
                .child(div().opacity(0.65).child(if songs {
                    "搜索歌曲、歌手或专辑"
                } else {
                    "搜索歌单"
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Action::Edit(input::Kind::PlaylistFilter), cx)),
                )
        };
        let header = row()
            .flex_none()
            .h(px(48.))
            .child(icon_button(42, false, Action::Home(Op::CloseFull), cx))
            .child(search);
        let size = if w < 560. {
            108.
        } else {
            (w * 0.2).clamp(156., 232.)
        };
        let title = if f.shown == 0 {
            BLOCKS[f.id].1.to_owned()
        } else {
            format!("每日推荐 · {}", f.dates[f.shown])
        };
        let minutes = shelf.songs.iter().map(|t| t.duration_ms).sum::<u64>() / 60000;
        let count = if songs {
            format!(
                "{} 首歌曲 · {}{} 分钟",
                shelf.len(),
                if minutes >= 60 {
                    format!("{} 小时 ", minutes / 60)
                } else {
                    String::new()
                },
                minutes % 60
            )
        } else {
            format!("{} 个歌单", shelf.len())
        };
        let mut actions = row().flex_wrap();
        if songs && !shelf.songs.is_empty() {
            actions = actions
                .child(button("播放全部", true, Action::Home(Op::PlayFull), cx))
                .child(button("随机播放", false, Action::PlaylistShuffle, cx))
                .child(button("多选", false, Action::Batch(batch::Op::Begin), cx));
        }
        actions = actions.child(button(
            if f.loading {
                "加载中…"
            } else if f.failed {
                "重试"
            } else {
                "刷新"
            },
            false,
            Action::Home(Op::Reload),
            cx,
        ));
        let mut hero = row().gap(px((w * 0.03).clamp(20., 36.)));
        if songs {
            let url = shelf
                .songs
                .iter()
                .find_map(|t| t.cover_url.as_deref())
                .unwrap_or_default();
            hero = hero.child(self.home.browse.art(url, size, 0., cx))
        }
        hero = hero.child(
            column()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(
                    div()
                        .text_size(px((w * 0.034).clamp(24., 40.)))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(title),
                )
                .child(div().opacity(0.7).child(count))
                .child(actions),
        );
        let mut body = column()
            .id(("netease-full", f.id * 1000 + f.shown))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_4()
            .py_4()
            .child(block(elapsed, 0, win).child(hero));
        if f.dates.len() > 1 {
            body = body.child(row().flex_wrap().children(f.dates.iter().enumerate().map(
                |(i, date)| {
                    button(
                        if i == 0 { "今天" } else { date.as_str() }.to_owned(),
                        i == f.shown,
                        Action::Home(Op::Date(i)),
                        cx,
                    )
                },
            )))
        }
        if f.failed {
            body = body.child("加载失败，请检查网络或登录状态")
        }
        let indices = f.indices(&self.field);
        if indices.is_empty() && !f.loading && !f.failed {
            body = body.child(if shelf.len() == 0 {
                "暂无内容"
            } else {
                "没有匹配结果"
            })
        }
        if songs {
            let mut list = column().gap(px(1.));
            if self.batch.is_some() {
                list = list.child(self.batch_toolbar(indices.len(), cx))
            }
            for (n, &i) in indices.iter().enumerate() {
                let t = &shelf.songs[i];
                let picking = self.batch.is_some();
                let checked = self.batch.as_ref().is_some_and(|b| b.urls.contains(&t.url));
                let mut line = row()
                    .h(px(56.))
                    .px_2()
                    .gap(px(12.))
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0x9999aa22)))
                    .child(div().w(px(28.)).opacity(0.65).child(if checked {
                        "✓".to_string()
                    } else {
                        (n + 1).to_string()
                    }))
                    .child(self.home.browse.art(
                        t.cover_url.as_deref().unwrap_or_default(),
                        44.,
                        0.,
                        cx,
                    ))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(t.title.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .opacity(0.65)
                                    .child(t.artist.clone()),
                            ),
                    );
                if w >= 760. {
                    line = line.child(
                        div()
                            .w(px(w * 0.28))
                            .truncate()
                            .opacity(0.7)
                            .child(t.album.clone()),
                    )
                }
                if let Some(reason) = f.current.reasons.get(&t.id) {
                    line = line.child(
                        div()
                            .max_w(px(w * 0.18))
                            .truncate()
                            .text_xs()
                            .child(reason.clone()),
                    )
                }
                line = line.child(time(t.duration_ms)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        p.act(
                            if picking {
                                Action::Batch(batch::Op::Toggle(n))
                            } else {
                                Action::Play(n)
                            },
                            cx,
                        )
                    }),
                );
                list = list.child(menu::track(line, n, None, cx));
            }
            body = body.child(block(elapsed, 1, win).child(list))
        } else {
            let cols = ((w + 18.) / 166.).floor().max(1.) as usize;
            let side = ((w + 18.) / cols as f32 - 18.).floor();
            for (n, chunk) in indices.chunks(cols).enumerate() {
                let mut line = row().gap(px(18.)).pb(px(6.));
                for &i in chunk {
                    let item = &shelf.lists[i];
                    let action = item.action;
                    let mut card = column()
                        .w(px(side))
                        .gap_2()
                        .cursor_pointer()
                        .hover(|d| d.opacity(0.85))
                        .child(self.home.browse.art(&item.cover, side, 0., cx))
                        .child(div().truncate().child(item.title.clone()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(action, cx)),
                        );
                    if let Action::Load(target) = action {
                        card = menu::netease(card, target, cx)
                    }
                    line = line.child(card)
                }
                body = body.child(block(elapsed, n + 1, win).child(line))
            }
        }
        column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(gutter))
            .child(header)
            .child(body)
    }
}
