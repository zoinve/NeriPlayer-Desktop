use super::*;
type Texture = Arc<RenderImage>;
#[derive(Default)]
pub(super) struct Cache {
    loaded: HashMap<String, Option<Texture>>,
    pending: HashMap<String, Receiver<Option<Texture>>>,
}
impl Cache {
    pub(super) fn poll(&mut self) -> bool {
        let before = self.pending.len();
        self.pending.retain(|k, rx| {
            let value = match rx.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Closed) => None,
                Err(TryRecvError::Empty) => return true,
            };
            self.loaded.insert(k.clone(), value);
            false
        });
        before != self.pending.len()
    }
    pub(super) fn verified(&self) -> bool {
        self.loaded
            .iter()
            .filter(|(k, v)| k.starts_with("icon:80:") && v.is_some())
            .count()
            == 3
            && ["image:", "icon:92:"].iter().all(|prefix| {
                self.loaded
                    .iter()
                    .any(|(k, v)| k.starts_with(prefix) && v.is_some())
            })
    }
}
fn glyph(name: &str) -> Option<&'static str> {
    static GLYPHS: OnceLock<HashMap<String, String>> = OnceLock::new();
    let data = GLYPHS.get_or_init(|| {
        let rows: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../../../src/modules/mods/page/glyphs.json"
        ))
        .unwrap();
        rows.iter()
            .filter_map(|v| Some((v["key"].as_str()?.into(), v["outline"].as_str()?.into())))
            .collect()
    });
    data.get(name)
        .or_else(|| data.get("Extension"))
        .map(String::as_str)
}
// Build the SVG from numeric attributes and path commands only. No documents,
// URLs or markup from the sandbox reach the SVG parser.
fn icon(icon: &Value, side: u32, ink: u32, accent: u32) -> Option<Texture> {
    use resvg::tiny_skia::{Pixmap, Transform};
    let mut svg =
        String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">"#);
    let layers = icon.get("layers").unwrap_or(icon);
    let layers = layers
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(layers));
    for layer in layers.iter().take(16) {
        let mut path = layer.as_str().or_else(|| layer["path"].as_str())?;
        if path.bytes().all(|b| b.is_ascii_alphabetic()) {
            path = glyph(path)?
        }
        if path.len() > 16384
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" .,+-\r\t\n".contains(&b))
        {
            return None;
        }
        let c = layer["color"].as_str().map_or(ink, |s| color(s, accent));
        let paint = if layer["stroke"].is_number() {
            format!(
                "fill=\"none\" stroke=\"#{:06x}\" stroke-width=\"{}\"",
                c >> 8,
                num(&layer["stroke"], 1., 24.)
            )
        } else {
            format!("fill=\"#{:06x}\"", c >> 8)
        };
        let alpha = (c & 255) as f32 / 255. * num(&layer["alpha"], 1., 1.);
        let rule = if layer["evenOdd"] == true {
            "evenodd"
        } else {
            "nonzero"
        };
        let n = |k: &str, default: f64| layer[k].as_f64().unwrap_or(default).clamp(-360., 360.);
        svg.push_str(&format!(r#"<path d="{path}" {paint} fill-rule="{rule}" opacity="{alpha}" stroke-linejoin="round" stroke-linecap="round" transform="translate({} {}) rotate({}) scale({})"/>"#,n("x",0.),n("y",0.),n("rotate",0.),n("scale",1.)));
    }
    svg.push_str("</svg>");
    let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &Default::default()).ok()?;
    if tree.root().children().is_empty() {
        return None;
    }
    let mut pix = Pixmap::new(side, side)?;
    let scale = side as f32 / 24.;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pix.as_mut(),
    );
    Some(crate::controls::texture(image::RgbaImage::from_fn(
        side,
        side,
        |x, y| {
            let p = pix.pixel(x, y).unwrap().demultiply();
            image::Rgba([p.red(), p.green(), p.blue(), p.alpha()])
        },
    )))
}
async fn load(service: Arc<Mods>, owner: String, src: String, size: u32) -> Option<Texture> {
    const MAX: usize = 5 * 1024 * 1024;
    let allowed = || {
        service
            .find(&owner)
            .is_some_and(|m| m.running() && m.is_granted(Permission::Page))
    };
    if !allowed() {
        return None;
    }
    let bytes = if let Ok(url) = reqwest::Url::parse(&src) {
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || !service.allows_url(&owner, &src)
        {
            return None;
        }
        let local = service.admits(&owner, &url, true).ok()?;
        let mut res = Bridge
            .client(local)
            .ok()?
            .get(url)
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            return None;
        }
        let mut data = vec![];
        while let Some(chunk) = res.chunk().await.ok()? {
            if data.len() + chunk.len() > MAX {
                return None;
            }
            data.extend_from_slice(&chunk)
        }
        if !service.allows_url(&owner, &src) {
            return None;
        }
        data
    } else {
        if src.contains(['\\', ':']) || src.split('/').any(|p| p == ".." || p.is_empty()) {
            return None;
        }
        service.file(&owner, &src).await.ok()??
    };
    if !allowed() || bytes.len() > MAX {
        return None;
    }
    tokio::task::spawn_blocking(move || {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(48 << 20);
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        reader.limits(limits);
        let decoded = reader.decode().ok()?;
        Some(crate::controls::texture(
            decoded.thumbnail(size, size).to_rgba8(),
        ))
    })
    .await
    .ok()?
}
impl View {
    pub(super) fn picture(&self, b: &Value, key: &str, size: f32, accent: u32) -> Div {
        let mut cache = self.pictures.borrow_mut();
        let src = b[key].as_str().filter(|s| !s.is_empty() && s.len() <= 4096);
        let side = if key == "url" {
            960
        } else {
            (size * 2.) as u32
        };
        let ink = color(b["color"].as_str().unwrap_or("primary"), accent);
        let raw = &b["icon"];
        let id = if let Some(src) = src {
            format!("image:{side}:{src}")
        } else {
            format!("icon:{side}:{ink}:{raw}")
        };
        let mut d = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(!key.is_empty(), |d| d.bg(rgba(0x99999918)));
        if let Some(Some(tex)) = cache.loaded.get(&id) {
            return d.child(img(tex.clone()).size_full().object_fit(ObjectFit::Cover));
        }
        if cache.loaded.len() < 128
            && cache.pending.len() < 4
            && !cache.pending.contains_key(&id)
            && !cache.loaded.contains_key(&id)
            && (side < 900
                || cache
                    .loaded
                    .keys()
                    .filter(|k| k.starts_with("image:960:"))
                    .count()
                    < 12)
        {
            let (tx, rx) = oneshot::channel();
            cache.pending.insert(id, rx);
            if let Some(src) = src {
                let job = load(
                    self.service.clone(),
                    self.owner.clone(),
                    src.to_owned(),
                    side,
                );
                runtime().spawn(async move {
                    let _ = tx.send(job.await);
                });
            } else {
                let raw = raw.clone();
                runtime().spawn_blocking(move || {
                    let _ = tx.send(icon(&raw, side, ink, accent));
                });
            }
        }
        if !key.is_empty() {
            d = d.child(symbol(52, size.min(24.)))
        }
        d
    }
}
