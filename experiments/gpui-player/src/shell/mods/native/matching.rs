//! Native counterpart of src/modules/mods/app/songMatch.ts.
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;

static SIMPLE: LazyLock<HashMap<char, char>> = LazyLock::new(|| {
    let from = "愛個們來時會過這開關讓說話聲歲誰夢淚戀獨單雙飛風雲電燈場紅綠藍遠還邊難離傷憶記終給緣陽陰龍鳳馬鳥魚聽見觀覺樂無為與從後頭顏臉語請謝讀寫書畫車輪運動靜國際東華麗現實間問題總結約純練習舊萬億師團轉變歡樣機會極橋權歸殘滿滅燒爾戰爭鐘錢銀鐵錯長門閃陳陸隨險雖雜霧靈響頁順預領頻願類顯驚體鬥魯鮮黃點齊";
    let to = "爱个们来时会过这开关让说话声岁谁梦泪恋独单双飞风云电灯场红绿蓝远还边难离伤忆记终给缘阳阴龙凤马鸟鱼听见观觉乐无为与从后头颜脸语请谢读写书画车轮运动静国际东华丽现实间问题总结约纯练习旧万亿师团转变欢样机会极桥权归残满灭烧尔战争钟钱银铁错长门闪陈陆随险虽杂雾灵响页顺预领频愿类显惊体斗鲁鲜黄点齐";
    from.chars().zip(to.chars()).collect()
});
macro_rules! pattern {
    ($name:ident,$s:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($s).unwrap());
    };
}
pattern!(PUNCT, r"[^\p{L}\p{N}]+");
pattern!(NOTE, r"[(（\[【][^)）\]】]*[)）\]】]");
pattern!(DASH, r"\s+[-–—]\s+.*$");
pattern!(FEAT, r"(?i)\s+(?:feat\.?|ft\.?|featuring)\s.*$");
pattern!(
    BY,
    r"(?i)[/、,，;；&+|]|\s+(?:feat\.?|ft\.?|featuring|with|vs\.?|x|×)\s+"
);
pattern!(
    PART,
    r"\s+[-–—−~]+\s+|\s*——\s*|\s+[|｜]\s+|\s*｜\s*|\s+·\s+"
);
fn norm(s: &str) -> String {
    let plain: String = s
        .nfkc()
        .collect::<String>()
        .to_lowercase()
        .chars()
        .map(|c| *SIMPLE.get(&c).unwrap_or(&c))
        .collect();
    PUNCT.replace_all(&plain, " ").trim().to_owned()
}
fn core(s: &str) -> String {
    let cut = norm(&FEAT.replace(&DASH.replace(&NOTE.replace_all(s, " "), " "), " "));
    if cut.is_empty() { norm(s) } else { cut }
}
fn artists(s: &str) -> Vec<String> {
    let mut a = Vec::new();
    for part in BY.split(&NOTE.replace_all(s, " ")) {
        let name = norm(part);
        if !name.is_empty() && !a.contains(&name) {
            a.push(name)
        }
    }
    a
}
fn versions(s: &str) -> u16 {
    const GROUPS: [&str; 10] = [
        "live|现场|演唱会|concert|音乐节",
        "remix|mix|dj|混音|bootleg|mashup",
        "伴奏|instrumental|inst|karaoke|off vocal|纯音乐|ktv",
        "翻唱|cover|翻自|原唱",
        "acoustic|不插电|unplugged",
        "demo|试听",
        "sped up|speed up|nightcore|加速|slowed|降调|升调|变调|reverb",
        "女声|男声|童声|女版|男版|戏腔|烟嗓",
        "piano|钢琴|吉他|guitar|八音盒|交响|orchestra",
        "铃声|片段|cut|tv size|short ver",
    ];
    let text = norm(s);
    let mut mask = 0;
    for (i, g) in GROUPS.iter().enumerate() {
        if g.split('|').any(|word| {
            text.match_indices(word).any(|(at, _)| {
                !word.is_ascii()
                    || (!text[..at]
                        .as_bytes()
                        .last()
                        .is_some_and(u8::is_ascii_alphanumeric)
                        && !text
                            .as_bytes()
                            .get(at + word.len())
                            .is_some_and(u8::is_ascii_alphanumeric))
            })
        }) {
            mask |= 1 << i
        }
    }
    if mask==0 && NOTE.find_iter(s).chain(DASH.find_iter(s)).any(|m|{
        let note=norm(m.as_str()).replace(' ',"");
        note.ends_with('版')&&!"完整版 原版 正式版 专辑版 录音室版 单曲版 重制版 新版 标准版 豪华版 纪念版 精选版 高清版 无损版 电影版 电视剧版 剧场版 动画版 游戏版 原声版".split_whitespace().any(|v|note.ends_with(v))
    }){mask=1<<10}
    mask
}
fn len(s: &str) -> usize {
    s.encode_utf16().count()
}
fn shorter<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if len(a) <= len(b) { (a, b) } else { (b, a) }
}
fn dice(a: &str, b: &str) -> f64 {
    if a == b {
        return if a.is_empty() { 0. } else { 1. };
    }
    if len(a) < 2 || len(b) < 2 {
        return 0.;
    }
    let mut counts = HashMap::new();
    for pair in a.encode_utf16().collect::<Vec<_>>().windows(2) {
        *counts.entry((pair[0], pair[1])).or_insert(0) += 1;
    }
    let mut shared = 0;
    for pair in b.encode_utf16().collect::<Vec<_>>().windows(2) {
        if let Some(n) = counts.get_mut(&(pair[0], pair[1]))
            && *n > 0
        {
            *n -= 1;
            shared += 1;
        }
    }
    (2 * shared) as f64 / (len(a) + len(b) - 2) as f64
}
struct Reading {
    full: String,
    base: String,
    versions: u16,
    by: Vec<String>,
    has_artist: bool,
}
impl Reading {
    fn new(title: &str, artist: &str, wanted: bool) -> Self {
        let mut mask = versions(title);
        if wanted {
            mask |= versions(
                &NOTE
                    .find_iter(artist)
                    .map(|m| m.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        }
        Self {
            full: norm(title).replace(' ', ""),
            base: core(title).replace(' ', ""),
            versions: mask,
            by: artists(artist)
                .into_iter()
                .map(|s| s.replace(' ', ""))
                .collect(),
            has_artist: !artist.trim().is_empty(),
        }
    }
    fn score(&self, c: &Self, bonus: f64) -> u8 {
        let same = self.versions == c.versions;
        let title = if self.full.is_empty() || c.full.is_empty() {
            0.
        } else if self.full == c.full {
            1.
        } else if self.base == c.base {
            if same { 0.97 } else { 0.45 }
        } else {
            let (a, b) = shorter(&self.base, &c.base);
            let ratio = len(a) as f64 / len(b) as f64;
            let overlap = if len(a) >= 2 && ratio >= 0.6 && b.contains(a) {
                0.5 + 0.35 * ratio
            } else {
                dice(a, b) * 0.8
            };
            overlap * if same { 1. } else { 0.8 }
        };
        let matched = |artist: &String| {
            c.by.iter().any(|other| {
                let (a, b) = shorter(artist, other);
                a == b || (len(a) >= 2 && b.contains(a)) || (len(a) >= 4 && dice(a, b) >= 0.8)
            })
        };
        let count = self.by.iter().filter(|a| matched(a)).count();
        let score = if self.has_artist {
            let weight = if self.by.is_empty() {
                0.
            } else if c.by.is_empty() {
                0.3
            } else if count == self.by.len() {
                1.
            } else if count == 0 {
                0.
            } else if matched(&self.by[0]) {
                0.9
            } else {
                0.75
            };
            62. * title + 38. * weight
        } else {
            let mut score = 80. * title;
            if same
                && len(&c.base) >= 2
                && len(&self.full) > len(&c.base)
                && self.full.contains(&c.base)
            {
                let rest = self.full.replacen(&c.base, "", 1);
                if c.by.iter().any(|a| {
                    len(a) >= 2 && (rest.contains(a) || (len(&rest) >= 2 && a.contains(&rest)))
                }) {
                    score = score.max(96.)
                }
            }
            score
        };
        let cap = if !same || (!self.by.is_empty() && count == 0) {
            69.
        } else {
            100.
        };
        (score + bonus).round().clamp(0., cap) as u8
    }
}
fn artist(v: &Value) -> String {
    for key in ["artist", "artists"] {
        let a = &v[key];
        let name = |x: &Value| {
            x.as_str()
                .or_else(|| x["name"].as_str())
                .unwrap_or_default()
                .to_owned()
        };
        let value = if let Some(rows) = a.as_array() {
            rows.iter().map(name).collect::<Vec<_>>().join(" / ")
        } else {
            name(a)
        };
        if !value.trim().is_empty() {
            return value.chars().take(512).collect();
        }
    }
    String::new()
}
pub(super) fn queries(w: &Value) -> (String, Option<String>) {
    let title = w["title"].as_str().unwrap_or_default().trim();
    let by = artist(w);
    let main = format!("{title} {}", by.trim()).trim().to_owned();
    let plain = format!(
        "{} {}",
        core(title),
        artists(&by).first().cloned().unwrap_or_default()
    )
    .trim()
    .to_owned();
    let retry = !plain.is_empty() && norm(&main) != norm(&plain);
    (main, retry.then_some(plain))
}
pub(super) fn closest(w: &Value, items: &[Value]) -> Result<Value, String> {
    fn title(v: &Value) -> Result<&str, String> {
        v["title"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or("expected a song with a title".into())
    }
    let name = title(w)?;
    let mut readings = vec![Reading::new(name, &artist(w), true)];
    let parts = PART
        .split(name)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if let [a, b] = parts.as_slice() {
        readings.extend([Reading::new(a, b, true), Reading::new(b, a, true)])
    }
    let album = norm(w["album"].as_str().unwrap_or_default());
    let duration = w["durationMs"].as_f64().unwrap_or_default();
    let mut best = 44;
    let mut hit = Value::Null;
    for (index, t) in items.iter().enumerate() {
        let c = Reading::new(title(t)?, &artist(t), false);
        let ms = t["durationMs"].as_f64().unwrap_or_default();
        let delta = (ms - duration).abs();
        let mut bonus = if duration <= 0. || ms <= 0. {
            0.
        } else if delta <= 3000. {
            4.
        } else if delta <= 8000. {
            2.
        } else if delta <= 15000. {
            0.
        } else if delta <= 30000. {
            -6.
        } else {
            -14.
        };
        if !album.is_empty() && album == norm(t["album"].as_str().unwrap_or_default()) {
            bonus += 3.
        }
        for (i, r) in readings.iter().enumerate() {
            let score = r.score(&c, bonus + if i == 0 { 2. } else { 0. });
            if score > best {
                best = score;
                hit = json!({"index":index,"score":score,"sure":score>=70})
            }
        }
    }
    Ok(hit)
}
