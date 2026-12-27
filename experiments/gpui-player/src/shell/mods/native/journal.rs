use super::*;
use chrono::{Datelike, Local, NaiveDate, Timelike};
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize)]
pub(in crate::shell) struct Journal(BTreeMap<NaiveDate, Day>);
#[derive(Default, Serialize, Deserialize)]
struct Day {
    hours: [u64; 24],
    rows: BTreeMap<String, Row>,
}
#[derive(Default, Serialize, Deserialize)]
struct Row {
    song: Value,
    ms: u64,
    plays: u64,
    first: i64,
    last: i64,
}
fn key(v: &Value) -> String {
    json!([v["source"], v["id"]]).to_string()
}
impl Row {
    fn add(&mut self, ms: u64, plays: u64, first: i64, last: i64) {
        self.ms += ms;
        self.plays += plays;
        if self.first == 0 || first < self.first {
            self.first = first
        }
        self.last = self.last.max(last);
    }
    fn stats(&self) -> Value {
        json!({"plays":self.plays,"listenMs":self.ms,"firstAt":self.first,"lastAt":self.last})
    }
    fn item(&self) -> Value {
        let mut x = self.stats();
        x["song"] = self.song.clone();
        x
    }
}
impl Journal {
    pub(in crate::shell) fn add(
        &mut self,
        t: &TrackInfo,
        now: chrono::DateTime<Local>,
        ms: u64,
        plays: u64,
    ) {
        let song = share(t);
        let mut end = now.timestamp_millis();
        let mut left = ms;
        loop {
            let at = chrono::DateTime::from_timestamp_millis(end - i64::from(left > 0))
                .unwrap()
                .with_timezone(&Local);
            let chunk = left.min(
                (at.minute() * 60000 + at.second() * 1000 + at.timestamp_subsec_millis() + 1)
                    as u64,
            );
            let day = self.0.entry(at.date_naive()).or_default();
            day.hours[at.hour() as usize] += chunk;
            let row = day.rows.entry(key(&song)).or_default();
            row.song = song.clone();
            row.add(
                chunk,
                if left == ms { plays } else { 0 },
                end - chunk as i64,
                end,
            );
            left -= chunk;
            if left == 0 {
                break;
            }
            end -= chunk as i64;
        }
    }
    pub(super) fn query(&self, op: &str, v: &Value, owner: &str) -> Result<Value, CallError> {
        let date = |k: &str| -> Result<Option<NaiveDate>, CallError> {
            if v[k].is_null() {
                return Ok(None);
            }
            let t = v[k].as_str().ok_or("日期错误")?;
            Ok(Some(
                t.parse::<NaiveDate>()
                    .ok()
                    .filter(|d| d.to_string() == t)
                    .ok_or("日期错误")?,
            ))
        };
        let number = |k: &str, default: u64, min: u64, max: u64| -> Result<u64, CallError> {
            if v[k].is_null() {
                return Ok(default);
            }
            Ok(v[k]
                .as_u64()
                .filter(|x| (min..=max).contains(x))
                .ok_or("范围错误")?)
        };
        let n = number("days", 0, 1, 36600)?;
        let (from, to) = if n > 0 {
            (
                Some(Local::now().date_naive() - chrono::Days::new(n - 1)),
                None,
            )
        } else {
            (date("from")?, date("to")?)
        };
        if from.zip(to).is_some_and(|(a, b)| a > b) {
            return Err("日期范围错误".into());
        }
        let sort = v["sort"].as_str().unwrap_or("plays");
        if !matches!(sort, "plays" | "time" | "recent" | "first") {
            return Err("排序错误".into());
        }
        let mut songs = BTreeMap::<String, Row>::new();
        let mut days = vec![];
        let mut records = vec![];
        let mut hours = [0u64; 24];
        let mut weekdays = [0u64; 7];
        let mut total = Row::default();
        for (d, day) in self.0.iter().rev() {
            if from.is_some_and(|a| *d < a) || to.is_some_and(|b| *d > b) {
                continue;
            }
            for (sum, x) in hours.iter_mut().zip(day.hours) {
                *sum += x
            }
            let mut ms = 0;
            let mut plays = 0;
            let start = records.len();
            for (id, r) in &day.rows {
                ms += r.ms;
                plays += r.plays;
                let row = songs.entry(id.clone()).or_default();
                if row.song.is_null() {
                    row.song = r.song.clone()
                }
                row.add(r.ms, r.plays, r.first, r.last);
                total.add(r.ms, r.plays, r.first, r.last);
                if op == "history.records" {
                    let mut x = r.item();
                    x["day"] = json!(d);
                    records.push(x)
                }
            }
            records[start..].sort_by_key(|x| std::cmp::Reverse(x["lastAt"].as_i64()));
            weekdays[d.weekday().num_days_from_monday() as usize] += ms;
            days.push(json!({"day":d,"songs":day.rows.len(),"plays":plays,"listenMs":ms}))
        }
        if op == "history.of" {
            let items = v["songs"]
                .as_array()
                .filter(|a| a.len() <= 500)
                .ok_or("歌曲列表错误")?;
            return Ok(Value::Array(
                items
                    .iter()
                    .map(|x| {
                        let mut x = x.clone();
                        if x.is_object() && x["source"].is_null() {
                            x["source"] = json!(owner)
                        }
                        songs.get(&key(&x)).map(Row::stats).unwrap_or_default()
                    })
                    .collect(),
            ));
        }
        let order = |a: &Row, b: &Row| match sort {
            "time" => b.ms.cmp(&a.ms),
            "first" => a.first.cmp(&b.first),
            "recent" => b.last.cmp(&a.last),
            _ => (b.plays, b.ms).cmp(&(a.plays, a.ms)),
        };
        let rank = |field: &str| {
            let mut groups = BTreeMap::<String, (Row, usize)>::new();
            for r in songs.values() {
                let name = r.song[field].as_str().unwrap_or("").trim();
                if name.is_empty() {
                    continue;
                }
                let (g, count) = groups.entry(name.into()).or_default();
                g.add(r.ms, r.plays, r.first, r.last);
                *count += 1
            }
            let mut groups = groups.into_iter().collect::<Vec<_>>();
            groups.sort_by(|(_, (a, _)), (_, (b, _))| order(a, b));
            groups.into_iter().map(|(name,(r,count))|json!({"name":name,"songs":count,"plays":r.plays,"listenMs":r.ms,"coverUrl":""})).collect::<Vec<_>>()
        };
        let rows = match op {
            "history.summary" => {
                return Ok(
                    json!({"songs":songs.len(),"artists":rank("artist").len(),"albums":rank("album").len(),"activeDays":days.len(),"listenMs":total.ms,"plays":total.plays,"firstAt":(total.first>0).then_some(total.first),"hours":hours,"weekdays":weekdays,"undated":false}),
                );
            }
            "history.records" => records,
            "history.days" => days,
            "history.artists" => rank("artist"),
            "history.albums" => rank("album"),
            "history.songs" => {
                let mut rows = songs.values().collect::<Vec<_>>();
                rows.sort_by(|a, b| order(a, b));
                rows.into_iter().map(Row::item).collect()
            }
            _ => return Err("未知统计".into()),
        };
        let after = number("after", 0, 0, u32::MAX as u64)? as usize;
        let end = after
            .saturating_add(number("limit", 100, 1, 500)? as usize)
            .min(rows.len());
        Ok(json!({"items":&rows[after.min(end)..end],"next":(end<rows.len()).then_some(end)}))
    }
}
