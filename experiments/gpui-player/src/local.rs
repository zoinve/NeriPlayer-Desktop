use image::{GrayImage, Rgba, RgbaImage};
use neri_library::lyrics::{manager::load_local_sidecar_lyrics, parser::LyricLine};
use std::sync::{
    Arc,
    mpsc::{self, Receiver, Sender},
};
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source},
};

// Keep a moving window, not one GPU texture per line of the song.
pub struct Lyrics {
    pub source: neri_library::lyrics::LyricSource,
    pub lines: Arc<Vec<LyricLine>>,
    slots: [Option<usize>; 16],
    widths: [f32; 16],
    timings: [Vec<(u64, u64, f32, f32)>; 16],
    pub hits: Vec<(f32, u64)>,
    pub word_sync: bool,
    pub size: f32,
    pub blur_strength: f32,
    pub advanced: bool,
    pub threshold: u64,
    face: usize,
    translation_size: i16,
    pub spacing: f32,
    pub centered: bool,
    browse: Option<(f32, std::time::Instant)>,
    languages: (bool, bool),
    target: Option<usize>,
    requests: Sender<usize>,
    results: Receiver<(usize, Vec<u8>, Vec<(u64, u64, f32, f32)>, f32)>,
}

impl Lyrics {
    pub fn matched(
        id: u64,
        title: &str,
        artist: &str,
        album: &str,
        duration_ms: u64,
    ) -> Option<Self> {
        use neri_library::lyrics::manager::LyricsManager;
        use std::time::Duration;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok()?;
        let client = crate::shell::http().build().ok()?;
        let result = runtime.block_on(async {
            let manager = LyricsManager::new(&client).with_match_preferences(album, true);
            tokio::time::timeout(
                Duration::from_secs(15),
                manager.fetch_lyrics(
                    title,
                    artist,
                    duration_ms / 1000,
                    None,
                    Some(id),
                    None,
                    None,
                ),
            )
            .await
        });
        let Ok(Ok(fetched)) = result else {
            eprintln!("Lyrics lookup failed; using local metadata");
            return None;
        };
        let lines = fetched.lines;
        eprintln!(
            "lyrics source={:?} lines={} translated={} roman={} complete={}",
            fetched.source,
            lines.len(),
            lines.iter().filter(|l| l.translation.is_some()).count(),
            lines.iter().filter(|l| l.roman.is_some()).count(),
            lines
                .iter()
                .filter(|l| l.translation.is_some() && l.roman.is_some())
                .count()
        );
        (!lines.is_empty()).then(|| Self::sourced(lines, fetched.source))
    }

    pub fn new(path: &str) -> Self {
        Self::from_lines(load_local_sidecar_lyrics(path).unwrap_or_default())
    }

    pub fn from_lines(lines: Vec<LyricLine>) -> Self {
        Self::sourced(lines, None)
    }
    pub fn sourced(
        mut lines: Vec<LyricLine>,
        source: Option<neri_library::lyrics::LyricSource>,
    ) -> Self {
        lines.retain(|l| !l.text.trim().is_empty());
        lines.sort_by_key(|l| l.start_ms);
        Self::build(
            Arc::new(lines),
            (true, true),
            100,
            0,
            source.unwrap_or(neri_library::lyrics::LyricSource::Local),
        )
    }
    pub fn configure(
        &mut self,
        translation: bool,
        roman: bool,
        words: bool,
        translation_size: i16,
        face: usize,
    ) {
        if self.languages != (translation, roman)
            || self.translation_size != translation_size
            || self.face != face
        {
            *self = Self::build(
                self.lines.clone(),
                (translation, roman),
                translation_size,
                face,
                self.source,
            );
        }
        self.word_sync = words;
    }
    fn build(
        lines: Arc<Vec<LyricLine>>,
        languages: (bool, bool),
        translation_size: i16,
        face: usize,
        origin: neri_library::lyrics::LyricSource,
    ) -> Self {
        let source = lines.clone();
        let (requests, rx) = mpsc::channel::<usize>();
        let (tx, results) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            let mut loaded = [None; 16];
            let mut ctx = ScaleContext::new();
            while let Ok(mut index) = rx.recv() {
                'refresh: loop {
                    for offset in [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, 7, 8, 9, 10] {
                        if let Some(next) = rx.try_iter().last() {
                            index = next;
                            continue 'refresh;
                        }
                        let Some(i) = index.checked_add_signed(offset) else {
                            continue;
                        };
                        let Some(line) = source.get(i) else { continue };
                        if loaded[i % 16] == Some(i) {
                            continue;
                        }
                        let mut line = line.clone();
                        if !languages.0 {
                            line.translation = None
                        }
                        if !languages.1 {
                            line.roman = None
                        }
                        let (tile, words, width) =
                            raster(&mut ctx, &line, translation_size as f32 / 100., face);
                        if tx.send((i, tile, words, width)).is_err() {
                            return;
                        }
                        loaded[i % 16] = Some(i);
                    }
                    break;
                }
            }
        });
        Self {
            source: origin,
            lines,
            slots: [None; 16],
            widths: [0.; 16],
            timings: Default::default(),
            hits: vec![],
            word_sync: true,
            size: 40.,
            blur_strength: 1.,
            face,
            advanced: true,
            threshold: 700,
            translation_size,
            spacing: 85.,
            centered: false,
            browse: None,
            languages,
            target: None,
            requests,
            results,
        }
    }

    pub fn follow(&mut self) {
        self.browse = None;
    }
    pub fn browsing(&self) -> bool {
        self.browse.is_some()
    }
    pub fn scroll(&mut self, t: f32, pixels: f32) {
        if self.lines.is_empty() || !pixels.is_finite() || pixels == 0. {
            return;
        }
        let current = self
            .lines
            .partition_point(|l| l.start_ms <= (t * 1000.) as u64)
            .saturating_sub(1);
        let old = self.browse.map_or(current as f32, |b| b.0);
        let next = (old - pixels / self.spacing).clamp(0., (self.lines.len() - 1) as f32);
        self.browse = Some((next, std::time::Instant::now()));
    }
    pub fn anchor(&self, current: i32) -> (i32, f32) {
        match self.browse {
            Some((at, _)) => (at.round() as i32, (at.round() - at) * self.spacing),
            None => (current, 0.),
        }
    }
    pub fn update(&mut self, t: f32) -> (i32, f32) {
        let ms = (t * 1000.) as u64;
        let at = self.lines.partition_point(|l| l.start_ms <= ms);
        let index = at.saturating_sub(1);
        if self
            .browse
            .is_some_and(|(_, last)| last.elapsed().as_secs() >= 4)
        {
            self.follow();
        }
        let requested = self.anchor(index as i32).0 as usize;
        if self.target != Some(requested) {
            self.target = Some(requested);
            let _ = self.requests.send(requested);
        }
        self.hits.clear();
        for (i, pixels, words, width) in self.results.try_iter() {
            self.widths[i % 16] = width;
            self.timings[i % 16] = words;
            self.slots[i % 16] = Some(i);
            gpui_renderer_wgpu::NERI_TILES
                .lock()
                .unwrap()
                .push((i % 16, pixels));
        }
        if at == 0 {
            return (-1, 2.);
        }
        (
            index as i32,
            (ms - self.lines[index].start_ms) as f32 / 1000.,
        )
    }

    pub fn width(&self, slot: usize) -> f32 {
        self.widths[slot].max(1.)
    }
    pub fn slot(&self, i: i32) -> Option<usize> {
        let i = usize::try_from(i).ok()?;
        (self.slots[i % 16] == Some(i)).then_some(i % 16)
    }
    pub fn emphasis(&self, i: usize, ms: u64) -> f32 {
        if !self.advanced || !self.word_sync {
            return 0.;
        }
        self.timings[i % 16]
            .iter()
            .find_map(|&(start, duration, _, _)| {
                (duration >= self.threshold && ms >= start && ms - start < duration)
                    .then(|| (std::f32::consts::PI * (ms - start) as f32 / duration as f32).sin())
            })
            .unwrap_or(0.)
    }
    pub fn cursor(&self, i: usize, ms: u64) -> Option<(f32, f32)> {
        if !self.word_sync {
            return None;
        }
        let words = &self.timings[i % 16];
        let mut cursor = words.first()?.2 - 14.;
        for &(start, duration, left, right) in words {
            if ms < start {
                break;
            }
            let f = ((ms - start) as f32 / duration.max(1) as f32).min(1.);
            cursor = left + (right - left) * f;
        }
        if cursor >= words.last()?.3 {
            cursor += 14.;
        }
        let line = &self.lines[i];
        let count = [
            (self.languages.0, &line.translation),
            (self.languages.1, &line.roman),
        ]
        .iter()
        .filter(|(show, text)| *show && text.as_ref().is_some_and(|t| !t.trim().is_empty()))
        .count();
        Some((cursor, [1., 0.58, 0.435][count]))
    }
}

fn raster(
    ctx: &mut ScaleContext,
    line: &LyricLine,
    translation_scale: f32,
    face: usize,
) -> (Vec<u8>, Vec<(u64, u64, f32, f32)>, f32) {
    let bytes: &[u8] = match face {
        1 => include_bytes!(concat!(env!("NERI_ASSETS"), "/Regular.ttf")),
        2 => include_bytes!(concat!(env!("NERI_ASSETS"), "/Semibold.ttf")),
        _ => include_bytes!(concat!(env!("NERI_ASSETS"), "/Bold.ttf")),
    };
    let font = FontRef::from_index(bytes, 0).unwrap();
    let mut mask = GrayImage::new(1664, 160);
    let mut timing = vec![];
    let mut extent = 0_f32;
    let mut draw = |text: &str, size: f32, baseline: i32, opacity: f32| {
        let metrics = font.glyph_metrics(&[]).scale(1.);
        let chars = font.charmap();
        let glyphs: Vec<_> = text.chars().take(512).map(|c| chars.map(c)).collect();
        let advance = |g| (metrics.advance_width(g) - 0.025).max(0.);
        let width = glyphs.iter().map(|&g| advance(g)).sum::<f32>();
        let size = size.min(1570. / width.max(1.));
        extent = extent.max(width * size * 0.5);
        if opacity == 1. && !line.words.is_empty() {
            let mut pen = 20.;
            for word in &line.words {
                let left = pen;
                pen += word
                    .text
                    .chars()
                    .map(|c| advance(chars.map(c)))
                    .sum::<f32>()
                    * size
                    * 0.5;
                timing.push((word.start_ms, word.duration_ms, left, pen));
            }
            if (pen - 20. - width * size * 0.5).abs() > 1. {
                timing.clear()
            }
        }
        let mut scaler = ctx.builder(font).size(size).build();
        let mut pen = 40_f32;
        for g in glyphs {
            if let Some(glyph) = Render::new(&[Source::Outline]).render(&mut scaler, g) {
                let p = glyph.placement;
                for y in 0..p.height {
                    for x in 0..p.width {
                        let dx = pen.round() as i32 + p.left + x as i32;
                        let dy = baseline - p.top + y as i32;
                        if let Some(pixel) = mask.get_pixel_mut_checked(dx as u32, dy as u32) {
                            pixel[0] = pixel[0].max(
                                (glyph.data[(y * p.width + x) as usize] as f32 * opacity) as u8,
                            );
                        }
                    }
                }
            }
            pen += advance(g) * size;
        }
    };
    let roman = line.roman.as_deref().filter(|s| !s.trim().is_empty());
    let translation = line.translation.as_deref().filter(|s| !s.trim().is_empty());
    match (roman, translation) {
        (Some(r), Some(tr)) => {
            draw(&line.text, 54., 57, 1.);
            draw(tr, 36. * translation_scale, 103, 0.78);
            draw(r, 30., 143, 0.8);
        }
        (Some(r), None) => {
            draw(&line.text, 68., 80, 1.);
            draw(r, 34., 132, 0.8);
        }
        (None, Some(tr)) => {
            draw(&line.text, 68., 80, 1.);
            draw(tr, 38. * translation_scale, 132, 0.7);
        }
        (None, None) => draw(&line.text, 80., 110, 1.),
    }
    let blurred = [6., 9., 10.].map(|sigma| image::imageops::blur(&mask, sigma));
    let tile = RgbaImage::from_fn(1664, 160, |x, y| {
        Rgba([
            mask[(x, y)][0],
            blurred[0][(x, y)][0],
            blurred[1][(x, y)][0],
            blurred[2][(x, y)][0],
        ])
    })
    .into_raw();
    (tile, timing, extent)
}
