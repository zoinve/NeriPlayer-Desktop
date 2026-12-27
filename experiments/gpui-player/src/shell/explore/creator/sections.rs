use super::*;

#[derive(Clone)]
pub(super) struct Link {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub cover: String,
    pub artist: bool,
}
#[derive(Clone)]
pub(super) struct Endpoint {
    id: String,
    params: Option<String>,
    cursor: Option<String>,
}
#[derive(Default)]
pub(super) struct Section {
    pub title: String,
    pub links: Vec<Link>,
    pub tracks: Vec<TrackInfo>,
    pub more: Option<Endpoint>,
    seen: HashSet<String>,
}
fn nodes(root: &Value) -> Vec<&Value> {
    let mut q = vec![root];
    let mut i = 0;
    while i < q.len() && q.len() < 12000 {
        let n = q[i];
        i += 1;
        match n {
            Value::Object(m) => q.extend(m.values().filter(|v| v.is_object() || v.is_array())),
            Value::Array(a) => q.extend(a),
            _ => {}
        }
    }
    q
}
fn text(v: &Value) -> String {
    if let Some(s) = v.as_str().or_else(|| v["simpleText"].as_str()) {
        return s.into();
    }
    v["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["text"].as_str())
        .collect()
}
fn cover(r: &Value) -> Option<String> {
    ["thumbnail", "thumbnailRenderer"]
        .into_iter()
        .find_map(|k| {
            nodes(&r[k]).into_iter().find_map(|v| {
                let url = v["thumbnails"].as_array()?.last()?["url"].as_str()?;
                Some(if url.starts_with("//") {
                    format!("https:{url}")
                } else {
                    url.replace("http://", "https://")
                })
            })
        })
}
fn endpoint(v: &Value) -> Option<Endpoint> {
    nodes(v).into_iter().find_map(|n| {
        Some(Endpoint {
            id: n["browseId"].as_str()?.into(),
            params: n["params"].as_str().map(String::from),
            cursor: None,
        })
    })
}
fn duration(s: &str) -> Option<u64> {
    let s = s.trim();
    if !s.contains(':') || s.len() > 10 {
        return None;
    }
    s.split(':')
        .try_fold(0u64, |t, p| Some(t * 60 + p.parse::<u64>().ok()?))
        .map(|v| v * 1000)
}
impl Section {
    fn append(&mut self, root: &Value, artist: &str) {
        let mut seen = self
            .tracks
            .iter()
            .map(|t| t.id.clone())
            .chain(self.links.iter().map(|l| l.id.clone()))
            .collect::<HashSet<_>>();
        for item in ["contents", "items", "continuationItems"]
            .into_iter()
            .find_map(|k| root[k].as_array())
            .into_iter()
            .flatten()
        {
            let Some(r) = item
                .get("musicResponsiveListItemRenderer")
                .or_else(|| item.get("musicTwoRowItemRenderer"))
            else {
                continue;
            };
            let col = |i: usize| {
                &r["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"]
            };
            let title_node = r.get("title").unwrap_or_else(|| col(0));
            let title = text(title_node);
            if title.trim().is_empty() {
                continue;
            }
            let sub = r.get("subtitle").unwrap_or_else(|| col(1));
            let subtitle = text(sub);
            let video=r["playlistItemData"]["videoId"].as_str()
                .or_else(||r["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str())
                .or_else(||r.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId")?.as_str())
                .or_else(||nodes(title_node).into_iter().find_map(|n|n["watchEndpoint"]["videoId"].as_str()));
            if let Some(id) = video.filter(|id| !id.is_empty()) {
                if !seen.insert(id.to_owned()) {
                    continue;
                }
                let runs = |prefix: &str| {
                    sub["runs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|v| {
                            v["navigationEndpoint"]["browseEndpoint"]["browseId"]
                                .as_str()
                                .is_some_and(|s| s.starts_with(prefix))
                        })
                        .filter_map(|v| v["text"].as_str())
                        .collect::<Vec<_>>()
                        .join(" / ")
                };
                let singer = runs("UC");
                let album = runs("MPRE");
                let ms = r["fixedColumns"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find_map(|c| {
                        duration(&text(
                            &c["musicResponsiveListItemFixedColumnRenderer"]["text"],
                        ))
                    })
                    .or_else(|| subtitle.split(['•', '·']).find_map(duration))
                    .unwrap_or_default();
                self.tracks.push(track(
                    TrackSource::Youtube,
                    id.into(),
                    title,
                    if singer.is_empty() {
                        artist.into()
                    } else {
                        singer
                    },
                    if album.is_empty() {
                        text(col(2))
                    } else {
                        album
                    },
                    ms,
                    cover(r).or_else(|| Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))),
                ));
            } else if let Some(ep) =
                endpoint(&r["navigationEndpoint"]).or_else(|| endpoint(title_node))
                && seen.insert(ep.id.clone())
            {
                self.links.push(Link {
                    artist: ep.id.starts_with("UC"),
                    id: ep.id,
                    title,
                    subtitle,
                    cover: cover(r).unwrap_or_default(),
                })
            }
        }
    }
    fn extend_page(&mut self, raw: &Value, artist: &str) -> Result<(), String> {
        let container = nodes(raw)
            .into_iter()
            .find_map(|n| {
                [
                    "musicShelfContinuation",
                    "musicPlaylistShelfContinuation",
                    "gridContinuation",
                    "appendContinuationItemsAction",
                    "musicShelfRenderer",
                    "musicPlaylistShelfRenderer",
                    "gridRenderer",
                    "musicCarouselShelfRenderer",
                ]
                .into_iter()
                .find_map(|k| n.get(k))
            })
            .ok_or("分区读取失败")?;
        self.append(container, artist);
        let cursor = nodes(container).into_iter().find_map(|n| {
            n["nextContinuationData"]["continuation"]
                .as_str()
                .or_else(|| n["continuationCommand"]["token"].as_str())
        });
        if let Some(token) = cursor.filter(|v| !v.is_empty())
            && self.seen.insert(token.into())
        {
            if let Some(ep) = &mut self.more {
                ep.cursor = Some(token.into())
            }
        } else {
            self.more = None
        }
        Ok(())
    }
}
impl Explore {
    fn parse_sections(&mut self, raw: &Value) -> Result<(), String> {
        let all = nodes(raw);
        if let Some(h) = all.iter().find_map(|n| {
            [
                "musicImmersiveHeaderRenderer",
                "musicVisualHeaderRenderer",
                "musicDetailHeaderRenderer",
                "musicResponsiveHeaderRenderer",
            ]
            .into_iter()
            .find_map(|k| n.get(k))
        }) {
            let title = text(&h["title"]);
            if !title.is_empty() {
                self.heading = title
            }
            if self.profile.cover.is_none()
                && let Some(url) = cover(h)
            {
                self.profile.cover = Some(url)
            }
            let desc = [
                text(&h["shortSubscriberCountText"]),
                text(&h["monthlyListenerCount"]),
                text(&h["description"]),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            if !desc.is_empty() {
                self.profile.subtitle = desc
            }
        }
        for shelf in all.into_iter().filter_map(|n| {
            n.get("musicShelfRenderer")
                .or_else(|| n.get("musicCarouselShelfRenderer"))
        }) {
            let basic = &shelf["header"]["musicCarouselShelfBasicHeaderRenderer"];
            let title = [&shelf["title"], &basic["title"], &shelf["header"]["title"]]
                .into_iter()
                .map(text)
                .find(|s| !s.is_empty())
                .unwrap_or_else(|| "歌曲".into());
            let more = [
                &shelf["bottomEndpoint"],
                &basic["moreContentButton"],
                &basic["title"],
                &shelf["title"],
            ]
            .into_iter()
            .find_map(endpoint);
            let mut section = Section {
                title,
                more,
                ..Default::default()
            };
            section.append(shelf, &self.heading);
            if !section.tracks.is_empty() || !section.links.is_empty() {
                self.profile.sections.push(section)
            }
        }
        if self.profile.sections.is_empty() {
            return Err("歌手分区读取失败".into());
        }
        self.select_section(
            self.profile
                .sections
                .iter()
                .position(|s| !s.tracks.is_empty())
                .unwrap_or(0),
        );
        Ok(())
    }
    pub(super) fn select_section(&mut self, index: usize) {
        let Some(sec) = self.profile.sections.get(index) else {
            return;
        };
        self.profile.tab = index;
        self.rows = sec.tracks.clone();
        self.mids = vec![0; self.rows.len()];
        self.message.clear();
    }
    pub(in crate::shell::explore) fn load_sections(
        &mut self,
        index: Option<usize>,
        cx: &mut Context<Player>,
    ) {
        let ep = if let Some(i) = index {
            let Some(ep) = self.profile.sections.get(i).and_then(|s| s.more.clone()) else {
                return;
            };
            ep
        } else {
            Endpoint {
                id: self.query.clone(),
                params: None,
                cursor: None,
            }
        };
        self.profile.busy = true;
        let serial = self.serial;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| "网络初始化失败")?;
                    rt.block_on(async move {
                        let api = YouTubeClient::with_transport(client()?);
                        api.get_creator_items(
                            &ep.id,
                            ep.params.as_deref(),
                            ep.cursor.as_deref(),
                            None,
                        )
                        .await
                        .map(|v| v.0)
                        .map_err(|_| String::from("歌手分区加载失败"))
                    })
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let e = &mut p.shell.as_mut().unwrap().explore;
                if e.serial != serial || e.provider != Provider::Detail(true) {
                    return;
                }
                e.profile.busy = false;
                let status = result.and_then(|raw| {
                    if let Some(i) = index {
                        e.profile.sections[i].extend_page(&raw, &e.heading)?;
                        if i == e.profile.tab {
                            e.select_section(i)
                        }
                        Ok(())
                    } else {
                        e.parse_sections(&raw)
                    }
                });
                if let Err(err) = status {
                    e.message = err
                }
                p.refresh();
                cx.notify()
            });
        })
        .detach();
    }
}
