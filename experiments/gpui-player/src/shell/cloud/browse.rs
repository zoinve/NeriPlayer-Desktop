use super::*;
use Section::*;

pub(super) const LIMIT: u32 = 50;
impl Section {
    pub(in crate::shell) fn is_search(self) -> bool {
        matches!(self, Search | FindArtists | FindAlbums | FindLists)
    }
}

fn links(v: &Value, path: &str, target: fn(u64) -> Section) -> Result<Vec<Entry>, String> {
    Ok(v.pointer(path)
        .and_then(Value::as_array)
        .ok_or(ERROR)?
        .iter()
        .filter_map(|item| {
            let id = number(&item["id"]).filter(|n| *n > 0)?;
            Some(Entry {
                id,
                target: Some(target(id)),
                count: number(&item["trackCount"])
                    .or_else(|| number(&item["size"]))
                    .or_else(|| number(&item["musicSize"])),
                cover: [
                    "picUrl",
                    "coverImgUrl",
                    "img1v1Url",
                    "coverUrl",
                    "avatarUrl",
                ]
                .into_iter()
                .filter_map(|k| item[k].as_str())
                .map(str::trim)
                .find(|s| !s.is_empty())
                .map(str::to_owned),
                name: item["name"].as_str()?.into(),
                artist: ["/artist/name", "/creator/nickname", "/artists/0/name"]
                    .iter()
                    .find_map(|k| item.pointer(k)?.as_str())
                    .unwrap_or_default()
                    .into(),
                ..Default::default()
            })
        })
        .collect())
}
pub(super) async fn fetch_page(
    api: &NeteaseClient,
    s: Section,
    q: &str,
    offset: u32,
) -> Result<Vec<Entry>, String> {
    match s {
        Discover => links(
            &api.get_recommended_playlists(50).await.map_err(|_| ERROR)?,
            "/result",
            Playlist,
        ),
        Featured => links(
            &api.get_high_quality_playlists(if q.is_empty() { "全部" } else { q }, 30)
                .await
                .map_err(|_| ERROR)?,
            "/playlists",
            Playlist,
        ),
        Artist(id) => parse(
            &api.get_artist_songs(id, "hot", offset, LIMIT)
                .await
                .map_err(|_| ERROR)?,
            "/songs",
        ),
        ArtistAlbums(id) => links(
            &api.get_artist_albums(id, offset, LIMIT)
                .await
                .map_err(|_| ERROR)?,
            "/hotAlbums",
            Album,
        ),
        Following => links(
            &api.get_followed_artists(offset, LIMIT)
                .await
                .map_err(|_| ERROR)?,
            "/data",
            Artist,
        ),
        Saved => links(
            &api.get_user_stared_albums(offset, LIMIT)
                .await
                .map_err(|_| ERROR)?,
            "/data",
            Album,
        ),
        Search | FindArtists | FindAlbums | FindLists => {
            let kind = match s {
                FindArtists => 100,
                FindAlbums => 10,
                FindLists => 1000,
                _ => 1,
            };
            let data = api
                .cloudsearch(q, kind, LIMIT, offset)
                .await
                .map_err(|_| ERROR)?;
            match s {
                FindArtists => links(&data, "/result/artists", Artist),
                FindAlbums => links(&data, "/result/albums", Album),
                FindLists => links(&data, "/result/playlists", Playlist),
                _ => {
                    let mut rows = match parse(&data, "/result/songs") {
                        Ok(rows) => rows,
                        Err(_)
                            if data["result"].is_object() && number(&data["code"]) == Some(200) =>
                        {
                            vec![]
                        }
                        Err(e) => return Err(e),
                    };
                    let ids = rows
                        .iter()
                        .filter(|r| r.cover.as_deref().unwrap_or_default().is_empty())
                        .map(|r| r.id)
                        .collect::<Vec<_>>();
                    if !ids.is_empty()
                        && let Ok(Ok(extra)) =
                            tokio::time::timeout(Duration::from_secs(3), api.get_song_detail(&ids))
                                .await
                    {
                        let covers = parse(&extra, "/songs")
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|v| Some((v.id, v.cover?)))
                            .collect::<std::collections::HashMap<_, _>>();
                        for row in &mut rows {
                            if let Some(cover) = covers.get(&row.id) {
                                row.cover = Some(cover.clone())
                            }
                        }
                    }
                    Ok(rows)
                }
            }
            .or_else(|e| {
                if data["result"].is_object() && number(&data["code"]) == Some(200) {
                    Ok(vec![])
                } else {
                    Err(e)
                }
            })
        }
        _ => Err(ERROR.into()),
    }
}
impl Cloud {
    pub(in crate::shell) fn navigate(&mut self, delta: i8, cx: &mut Context<Player>) {
        if delta == 0 {
            if let Some((section, q, offset)) = self.back.pop() {
                self.searched = q.clone();
                self.query = q;
                self.page(section, offset, cx);
            } else if self.playlist() {
                self.close_playlist();
            }
        } else if let Some(section) = self.section {
            let offset = if delta < 0 {
                self.offset.saturating_sub(LIMIT)
            } else {
                self.offset.saturating_add(LIMIT)
            };
            self.page(section, offset, cx);
        }
    }
    pub(super) fn nav(&self, page: Page, cx: &mut Context<Player>) -> Div {
        let mut bar = row().child(self.message.clone());
        if page == Page::Stats {
            return bar;
        }
        if !self.back.is_empty() && !self.playlist() {
            bar = bar.child(button("返回", false, Action::Browse(0), cx))
        }
        if let Some(Artist(id) | ArtistAlbums(id)) = self.section {
            for tab in [Artist(id), ArtistAlbums(id)] {
                bar = bar.child(button(
                    tab.title(),
                    self.section == Some(tab),
                    Action::Load(tab),
                    cx,
                ));
            }
        }
        if self.section.is_some_and(|v| {
            v.is_search() || matches!(v, Following | Saved | Artist(_) | ArtistAlbums(_))
        }) {
            if self.offset > 0 {
                bar = bar
                    .child(button("上一页", false, Action::Browse(-1), cx))
                    .child(format!("第 {} 页", self.offset / LIMIT + 1))
            }
            if self.rows.len() >= LIMIT as usize {
                bar = bar.child(button("下一页", false, Action::Browse(1), cx))
            }
        }
        bar
    }
    pub(super) fn verify_browse(&mut self) {
        let v = serde_json::json!({"result":[{"name":"List","id":"7"},{"id":0}],"songs":[{"id":13,"name":"Song","ar":[{"id":8}],"al":{"id":9,"picUrl":"mock-cover"}}]});
        self.rows = links(&v, "/result", Playlist).unwrap();
        assert!(matches!(
            self.rows.as_slice(),
            [Entry {
                target: Some(Playlist(7)),
                ..
            }]
        ));
        assert!(self.tracks().is_empty());
        self.rows = parse(&v, "/songs").unwrap();
        assert_eq!(
            (self.rows[0].artist_id, self.rows[0].album_id),
            (Some(8), Some(9))
        );
        assert_eq!(self.tracks()[0].cover_url.as_deref(), Some("mock-cover"));
        println!("PASS discovery links excluded from queue; artist/album IDs and cover retained");
    }
}
