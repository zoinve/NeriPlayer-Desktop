use super::*;
use neri_platform::api::youtube::{client::SearchCollectionKind, playlist};
use serde_json::Value;

pub(super) struct Link {
    id: String,
    title: String,
    subtitle: String,
    artist: bool,
    cover: Option<String>,
}

type Links = (Vec<Link>, Option<SearchCursor>);

async fn find(p: Provider, query: &str, cursor: Option<&SearchCursor>) -> Result<Links, String> {
    let api = YouTubeClient::with_transport(client()?);
    if p == Provider::Artist {
        let page = api
            .search_creators_page(query, cursor)
            .await
            .map_err(|_| "歌手搜索失败")?;
        return Ok((
            page.items
                .into_iter()
                .map(|r| Link {
                    id: r.browse_id,
                    title: r.title,
                    subtitle: r.subtitle,
                    artist: true,
                    cover: r.cover_url,
                })
                .collect(),
            page.next,
        ));
    }
    let kind = match p {
        Provider::Album => SearchCollectionKind::Album,
        Provider::Featured => SearchCollectionKind::FeaturedPlaylist,
        Provider::Community => SearchCollectionKind::CommunityPlaylist,
        _ => return Err("无效分类".into()),
    };
    let page = api
        .search_collections_page(query, kind, cursor)
        .await
        .map_err(|_| "专辑或歌单搜索失败")?;
    Ok((
        page.items
            .into_iter()
            .map(|r| Link {
                id: r.browse_id,
                title: r.title,
                subtitle: r.subtitle,
                artist: false,
                cover: r.cover_url,
            })
            .collect(),
        page.next,
    ))
}
pub(super) fn entries(body: &Value) -> Vec<(TrackInfo, u64)> {
    playlist::browse_tracks(body)
        .into_iter()
        .map(|r| {
            let cover = r.thumbnail_url.filter(|s| !s.is_empty()).or_else(|| {
                (r.video_id.len() == 11
                    && r.video_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
                .then(|| format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", r.video_id))
            });
            (
                track(
                    TrackSource::Youtube,
                    r.video_id,
                    r.title,
                    r.artist,
                    r.album,
                    r.duration_ms,
                    cover,
                ),
                0,
            )
        })
        .collect()
}
pub(super) async fn detail(api: YouTubeClient, id: &str, artist: bool) -> Result<Results, String> {
    let (body, _) = if artist {
        api.get_creator_detail(id, None).await
    } else {
        let normalized = playlist::ensure_browse_id(id).map_err(|_| "无效的歌单 ID")?;
        playlist::fetch_playlist_detail_pages(&api, &normalized, None, 10).await
    }
    .map_err(|_| "无法读取公开曲目")?;
    Ok((entries(&body), None, ""))
}
impl Explore {
    pub(in crate::shell) fn home_detail(
        &mut self,
        id: String,
        title: String,
        cover: String,
        artist: bool,
        cx: &mut Context<Player>,
    ) {
        self.search(Provider::Detail(artist), id, false, cx);
        self.profile.cover = Some(cover);
        self.heading = title;
    }
    pub(in crate::shell) fn open_link(&mut self, i: usize, cx: &mut Context<Player>) {
        let Some(link) = self.links.get(i) else {
            return;
        };
        let (id, title, artist) = (link.id.clone(), link.title.clone(), link.artist);
        let cover = link.cover.clone();
        let subtitle = link.subtitle.clone();
        self.search(Provider::Detail(artist), id, false, cx);
        self.profile.cover = cover;
        self.profile.subtitle = subtitle;
        self.heading = title;
    }
    fn accept_links(&mut self, serial: u64, response: Result<Links, String>) {
        if self.serial != serial {
            return;
        }
        match response {
            Err(msg) => self.message = msg,
            Ok((links, next)) => {
                let mut seen = self
                    .links
                    .iter()
                    .map(|l| l.id.clone())
                    .collect::<HashSet<_>>();
                self.links.extend(
                    links
                        .into_iter()
                        .filter(|l| !l.id.is_empty() && seen.insert(l.id.clone())),
                );
                self.next = next.map(Continuation::Youtube);
                self.message = if self.links.is_empty() {
                    "没有匹配的内容".into()
                } else {
                    String::new()
                };
            }
        }
    }
    pub(super) fn find_links(&self, cx: &mut Context<Player>) {
        let (p, q, serial) = (self.provider, self.query.clone(), self.serial);
        let cursor = match &self.next {
            Some(Continuation::Youtube(c)) => Some(c.clone()),
            _ => None,
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| "网络初始化失败")?
                        .block_on(find(p, &q, cursor.as_ref()))
                })
                .await;
            let _ = this.update(cx, |player, cx| {
                player
                    .shell
                    .as_mut()
                    .unwrap()
                    .explore
                    .accept_links(serial, result);
                cx.notify();
            });
        })
        .detach();
    }
    pub(in crate::shell) fn catalog(&self, cx: &mut Context<Player>) -> impl IntoElement {
        column()
            .id("youtube-catalog")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(self.links.iter().enumerate().map(|(i, l)| {
                row()
                    .py_2()
                    .child(button("查看曲目", false, Action::ExploreOpen(i), cx))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(l.title.clone()))
                            .child(div().truncate().text_sm().child(l.subtitle.clone())),
                    )
            }))
    }
}
pub(super) fn verify() {
    use serde_json::json;
    let row = json!({"musicResponsiveListItemRenderer":{"playlistItemData":{"videoId":"test-id"},"flexColumns":[{"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Test"}]}}}],"fixedColumns":[{"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"2:03"}]}}}]}});
    let rows = entries(&json!({"contents":[row.clone(),{"musicCarouselShelfRenderer":{}},row]}));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0.url, "youtube:test-id");
    assert_eq!(rows[0].0.duration_ms, 123000);
    let mut e = Explore::default();
    let link = || Link {
        id: "UC1".into(),
        title: "Test".into(),
        subtitle: String::new(),
        artist: true,
        cover: None,
    };
    e.accept_links(0, Ok((vec![link(), link()], None)));
    assert_eq!(e.links.len(), 1);
    assert!(e.rows.is_empty());
    eprintln!(
        "PASS YouTube artist and playlist navigation excluded from queues, duration and duplicate rows"
    );
}
