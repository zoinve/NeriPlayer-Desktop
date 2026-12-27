use image::{ImageReader, RgbaImage};
use std::{io::Cursor, sync::Arc};
pub(crate) mod disk;
#[derive(Default)]
pub struct Backdrop {
    source: std::sync::Weak<gpui::RenderImage>,
    current: Option<Arc<Vec<u8>>>,
    previous: Option<Arc<Vec<u8>>>,
    start: f32,
}
impl Backdrop {
    pub fn frame(
        &mut self,
        cover: &mut Cover,
        blur: u8,
        dark: u8,
        size: [f32; 2],
        t: f32,
    ) -> Option<gpui_renderer_wgpu::CoverFrame> {
        // CSS object-fit: cover on a box expanded on every edge before filtering.
        let radius = f32::from(blur) * 3.;
        let edge = size[0].max(size[1]) + 2. * (radius * 2.5).ceil().max(140.);
        let current = cover.background(radius * 192. / edge, dark)?;
        let source = Arc::downgrade(&cover.image);
        if !self.source.ptr_eq(&source) {
            self.source = source;
            self.previous = self.current.take();
            self.start = t;
        }
        self.current = Some(current.clone());
        let opacity = if self.previous.is_some() {
            crate::shell::ease((t - self.start) / 0.72, [0.22, 1., 0.36, 1.])
        } else {
            1.
        };
        if opacity >= 1. {
            self.previous = None;
        }
        Some(gpui_renderer_wgpu::CoverFrame {
            current,
            previous: self.previous.clone(),
            opacity,
            scale: size.map(|v| v / edge),
        })
    }
}
pub struct Cover {
    pub image: Arc<gpui::RenderImage>,
    pub colors: [[f32; 4]; 5],
    backdrop: Option<RgbaImage>,
    cached: Option<(f32, u8, Arc<Vec<u8>>)>,
}
impl Cover {
    pub fn background(&mut self, blur: f32, dark: u8) -> Option<Arc<Vec<u8>>> {
        if let Some((b, d, image)) = &self.cached
            && (*b, *d) == (blur, dark)
        {
            return Some(image.clone());
        }
        let src = self.backdrop.as_ref()?;
        let mut image = if blur == 0. {
            src.clone()
        } else {
            image::imageops::fast_blur(src, blur)
        };
        for p in image.pixels_mut() {
            for v in &mut p.0[..3] {
                *v = (*v as u16 * (100 - dark.min(100)) as u16 / 100) as u8
            }
            p.0[3] = 255;
        }
        let bytes = Arc::new(image.into_raw());
        self.cached = Some((blur, dark, bytes.clone()));
        Some(bytes)
    }
}
const MAX: usize = 12 * 1024 * 1024;
pub fn local(path: Option<&str>) -> Option<Cover> {
    let path = path?;
    if std::fs::metadata(path).ok()?.len() > MAX as u64 {
        return None;
    }
    decode(&std::fs::read(path).ok()?)
}
pub(crate) fn address(raw: &str) -> Option<reqwest::Url> {
    let raw = raw.trim();
    let mut url = if raw.starts_with("//") {
        reqwest::Url::parse(&format!("https:{raw}"))
    } else {
        reqwest::Url::parse(raw)
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || ![
            ".music.126.net",
            ".hdslb.com",
            ".ytimg.com",
            ".googleusercontent.com",
            ".ggpht.com",
        ]
        .iter()
        .any(|suffix| url.host_str().is_some_and(|h| h.ends_with(suffix)))
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_scheme("https").ok()?;
    if url.host_str()?.ends_with(".music.126.net") {
        url.set_query(Some("param=680y680"));
    }
    Some(url)
}
pub fn remote(raw: &str) -> Option<Cover> {
    remote_size(raw, 680)
}
pub fn thumbnail(raw: &str, size: u32) -> Option<Arc<gpui::RenderImage>> {
    address(raw)?;
    Some(remote_size(raw, size)?.image)
}
fn remote_size(raw: &str, size: u32) -> Option<Cover> {
    use neri_platform::api::subsonic::{cover::CoverReference, resource};
    let url = if CoverReference::parse(raw).is_some() {
        raw.to_owned()
    } else {
        let mut url = address(raw)?;
        if url.host_str()?.ends_with(".music.126.net") {
            url.set_query(Some(&format!("param={size}y{size}")));
        }
        url.to_string()
    };
    let path = address(&url).and_then(|_| disk::key(&url));
    if let Some(file) = &path
        && let Some(cover) = local_size(file, size)
    {
        return Some(cover);
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let bytes = rt.block_on(async {
        let client = crate::shell::http()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(9))
            .build()
            .ok()?;
        let mut res = resource::get(&client, &url, |r| r)
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.ok()? {
            if bytes.len() + chunk.len() > MAX {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        Some(bytes)
    })?;
    let cover = decode_size(&bytes, size)?;
    if let Some(path) = path {
        disk::save(&path, &bytes)
    }
    Some(cover)
}
fn local_size(path: &std::path::Path, size: u32) -> Option<Cover> {
    let m = path.symlink_metadata().ok()?;
    if !m.is_file() || m.len() > MAX as u64 {
        return None;
    }
    decode_size(&std::fs::read(path).ok()?, size)
}
fn decode(data: &[u8]) -> Option<Cover> {
    decode_size(data, 680)
}
fn decode_size(data: &[u8], size: u32) -> Option<Cover> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(100 * 1024 * 1024);
    reader.limits(limits);
    let pic =
        reader
            .decode()
            .ok()?
            .resize_to_fill(size, size, image::imageops::FilterType::Triangle);
    Some(Cover {
        backdrop: (size >= 680).then(|| pic.thumbnail(192, 192).into_rgba8()),
        cached: None,
        colors: palette(&pic.thumbnail(64, 64).into_rgba8()),
        image: crate::controls::texture(pic.into_rgba8()),
    })
}
type Rgb = [f32; 3];
fn hsl([r, g, b]: Rgb) -> Rgb {
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let d = hi - lo;
    let l = (hi + lo) / 2.;
    if d == 0. {
        return [0., 0., l];
    }
    let h = if hi == r {
        (g - b) / d
    } else if hi == g {
        2. + (b - r) / d
    } else {
        4. + (r - g) / d
    };
    [h.rem_euclid(6.), d / (1. - (2. * l - 1.).abs()), l]
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
// Dark-mode role weights from src/utils/paletteExtractor.ts.
fn soften(raw: Rgb, base: Rgb, i: usize) -> [f32; 4] {
    let [h, s, _] = hsl(raw);
    let [bh, bs, _] = hsl(base);
    let d = (h - bh).abs();
    let conflict = d.min(6. - d) * 60. > 105. && s > 0.28 && bs > 0.2;
    let anchor = if conflict {
        [0.08, 0.18, 0.24, 0.42, 0.2]
    } else {
        [0.08, 0.04, 0.08, 0.22, 0.2]
    };
    let [h, s, l] = hsl(mix(raw, base, anchor[i]));
    let floor = if i == 1 {
        0.3
    } else if s < 0.05 {
        0.
    } else if i == 3 {
        0.1
    } else {
        0.14
    };
    let s = (s * [0.94, 1.14, 1.02, 0.76, 0.96][i]).clamp(floor, if i == 1 { 0.7 } else { 0.64 });
    let l = (l + ([0.34, 0.48, 0.62, 0.18, 0.46][i] - l) * [0.18, 0.18, 0.24, 0.34, 0.2][i])
        .clamp(0.12, 0.66);
    let channel = |n: f32| {
        let k = (n + h * 2.) % 12.;
        (255. * (l - s * l.min(1. - l) * (k - 3.).min(9. - k).clamp(-1., 1.))).round()
    };
    [channel(0.), channel(8.), channel(4.), 1.]
}
fn palette(image: &RgbaImage) -> [[f32; 4]; 5] {
    let mut pixels = image
        .pixels()
        .filter(|p| p[3] >= 8)
        .map(|p| [p[0], p[1], p[2]])
        .collect::<Vec<_>>();
    if pixels.is_empty() {
        pixels.push([60, 56, 80]);
    }
    let mut buckets = vec![pixels];
    while buckets.len() < 16 {
        let Some((spread, index, ch)) = buckets
            .iter()
            .enumerate()
            .flat_map(|(i, v)| {
                (0..3).map(move |c| {
                    let (lo, hi) = v
                        .iter()
                        .fold((255u8, 0u8), |(a, b), p| (a.min(p[c]), b.max(p[c])));
                    ((hi - lo) as usize * v.len(), i, c)
                })
            })
            .max()
        else {
            break;
        };
        if spread == 0 {
            break;
        }
        let v = &mut buckets[index];
        v.sort_unstable_by_key(|p| p[ch]);
        let rest = v.split_off(v.len() / 2);
        buckets.push(rest);
    }
    let colors = buckets
        .iter()
        .map(|v| {
            let rgb: Rgb = std::array::from_fn(|i| {
                v.iter().map(|p| p[i] as f32).sum::<f32>() / (v.len() as f32 * 255.)
            });
            (rgb, v.len())
        })
        .collect::<Vec<_>>();
    let &(base, n) = colors.iter().max_by_key(|v| v.1).unwrap();
    let pick = |l: f32| {
        colors
            .iter()
            .max_by_key(|(c, size)| {
                let [_, s, y] = hsl(*c);
                ((0.24 * s - 0.52 * (l - y).abs() + 0.24 * (*size as f32 / n as f32)) * 10000.)
                    as i32
            })
            .unwrap()
            .0
    };
    let (accent, light, dark) = (pick(0.5), pick(0.74), pick(0.26));
    let raw = [
        base,
        accent,
        light,
        dark,
        mix(mix(accent, light, 0.5), base, 0.24),
    ];
    std::array::from_fn(|i| soften(raw[i], base, i))
}
pub fn verify() {
    let solid = |color| {
        let pixels = RgbaImage::from_pixel(192, 192, image::Rgba(color));
        Cover {
            image: crate::controls::texture(pixels.clone()),
            backdrop: Some(pixels),
            cached: None,
            colors: [[0.; 4]; 5],
        }
    };
    let mut bg = Backdrop::default();
    let mut red = solid([255, 0, 0, 255]);
    let mut blue = solid([0, 0, 255, 255]);
    let mut sample = |cover: &mut Cover, t| bg.frame(cover, 42, 40, [1600., 900.], t).unwrap();
    let first = sample(&mut red, 0.);
    assert_eq!(first.scale, [1600. / 2230., 900. / 2230.]);
    assert_eq!(first.current[0], 153);
    let middle = sample(&mut blue, 1.);
    assert!(Arc::ptr_eq(
        &first.current,
        middle.previous.as_ref().unwrap()
    ));
    assert_eq!(middle.opacity, 0.);
    assert!((0.9..1.).contains(&sample(&mut blue, 1.36).opacity));
    let end = sample(&mut blue, 1.73);
    assert!(end.previous.is_none() && Arc::ptr_eq(&middle.current, &end.current));
    println!("PASS cover crop, darkening and 720ms crossfade with cached textures");
    assert!(address("https://p1.music.126.net.invalid/1").is_none());
    assert_eq!(
        address("http://p1.music.126.net/a.jpg").unwrap().as_str(),
        "https://p1.music.126.net/a.jpg?param=680y680"
    );
    let colors = palette(&RgbaImage::from_fn(16, 16, |x, _| {
        if x < 8 {
            image::Rgba([0, 0, 255, 7])
        } else {
            image::Rgba([255, 20, 0, 255])
        }
    }));
    assert!(colors.iter().all(|c| c[0] > c[2] && c[0] <= 255.));
    assert_ne!(colors[2], colors[3]);
    println!("PASS bounded cover URL, alpha exclusion and five shader roles");
}
