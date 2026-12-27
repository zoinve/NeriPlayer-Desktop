//! Comment mapping shared by native and Tauri clients.
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CommentQuote {
    pub user_name: String,
    /// None 表示被回复的评论已删除
    pub content: Option<String>,
}

/// 正文里的内联表情：placeholder 是正文中出现的标记文本（`[doge]` / `[大笑]`）
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CommentEmote {
    pub placeholder: String,
    pub url: String,
}

/// 评论配图；宽高未知时为 0，前端回退 1:1 占位
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CommentImage {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CommentItem {
    pub id: String,
    pub user_name: String,
    pub avatar_url: Option<String>,
    pub user_level: Option<u32>,
    pub content: String,
    pub time_ms: i64,
    pub like_count: u64,
    pub liked: bool,
    /// None 表示接口没给回复数（不能当成 0 条）
    pub reply_count: Option<u64>,
    pub quotes: Vec<CommentQuote>,
    pub preview_replies: Vec<CommentItem>,
    pub emotes: Vec<CommentEmote>,
    pub images: Vec<CommentImage>,
}

#[derive(Debug, Serialize)]
pub struct CommentPage {
    pub items: Vec<CommentItem>,
    pub total: u64,
    pub has_more: bool,
    pub cursor: Option<String>,
}

fn https(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    Some(if let Some(rest) = url.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        url.replacen("http://", "https://", 1)
    })
}

fn str_of(value: &Value) -> String {
    value.as_str().map(str::to_string).unwrap_or_else(|| {
        if value.is_number() {
            value.to_string()
        } else {
            String::new()
        }
    })
}

pub fn u64_of(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|value| value.trim().parse().ok()))
}

pub fn i64_of(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|value| value.trim().parse().ok()))
}

// ---------- 网易云 ----------

/// 网易云网页版内置表情「名称 -> CDN 图片 id」（对齐 Android NeteaseEmoteCatalog，取自 web core.js）
const NETEASE_EMOTE_IDS: &[(&str, &str)] = &[
    ("大笑", "86"),
    ("可爱", "85"),
    ("憨笑", "359"),
    ("色", "95"),
    ("亲亲", "363"),
    ("惊恐", "96"),
    ("流泪", "356"),
    ("亲", "362"),
    ("呆", "352"),
    ("哀伤", "342"),
    ("呲牙", "343"),
    ("吐舌", "348"),
    ("撇嘴", "353"),
    ("怒", "361"),
    ("奸笑", "341"),
    ("汗", "97"),
    ("痛苦", "346"),
    ("惶恐", "354"),
    ("生病", "350"),
    ("口罩", "351"),
    ("大哭", "357"),
    ("晕", "355"),
    ("发怒", "115"),
    ("开心", "360"),
    ("鬼脸", "94"),
    ("皱眉", "87"),
    ("流感", "358"),
    ("爱心", "33"),
    ("心碎", "34"),
    ("钟情", "303"),
    ("星星", "309"),
    ("生气", "314"),
    ("便便", "89"),
    ("强", "13"),
    ("弱", "372"),
    ("拜", "14"),
    ("牵手", "379"),
    ("跳舞", "380"),
    ("禁止", "374"),
    ("这边", "262"),
    ("爱意", "106"),
    ("示爱", "376"),
    ("嘴唇", "367"),
    ("狗", "81"),
    ("猫", "78"),
    ("猪", "100"),
    ("兔子", "459"),
    ("小鸡", "450"),
    ("公鸡", "461"),
    ("幽灵", "116"),
    ("圣诞", "411"),
    ("外星", "101"),
    ("钻石", "52"),
    ("礼物", "107"),
    ("男孩", "0"),
    ("女孩", "1"),
    ("蛋糕", "337"),
    ("圈", "312"),
    ("叉", "313"),
];

static NETEASE_EMOTES: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
    NETEASE_EMOTE_IDS
        .iter()
        .map(|(name, id)| {
            (
                *name,
                format!("https://s1.music.126.net/style/web2/emt/emoji_{id}.png"),
            )
        })
        .collect()
});

/// 只展开表里有的 `[名称]`，未知标记留作纯文本；同一标记只产出一次
pub fn netease_emotes(content: &str) -> Vec<CommentEmote> {
    let mut emotes: Vec<CommentEmote> = Vec::new();
    let mut rest = content;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(']') else { break };
        let inner = &after[..end];
        if inner.is_empty() || inner.contains('[') {
            rest = after;
            continue;
        }
        if let Some(url) = NETEASE_EMOTES.get(inner) {
            let placeholder = format!("[{inner}]");
            if !emotes.iter().any(|emote| emote.placeholder == placeholder) {
                emotes.push(CommentEmote {
                    placeholder,
                    url: url.clone(),
                });
            }
        }
        rest = &after[end + 1..];
    }
    emotes
}

/// 回复数在老接口放顶层 replyCount，新接口放 showFloorComment.replyCount；都没有时为 None
fn netease_reply_count(comment: &Value) -> Option<u64> {
    u64_of(&comment["replyCount"]).or_else(|| u64_of(&comment["showFloorComment"]["replyCount"]))
}

pub fn netease_comment(comment: &Value, include_preview: bool) -> Option<CommentItem> {
    let id = u64_of(&comment["commentId"]).filter(|id| *id > 0)?;
    let content = str_of(&comment["content"]);
    let user = &comment["user"];
    Some(CommentItem {
        id: id.to_string(),
        user_name: str_of(&user["nickname"]),
        avatar_url: user["avatarUrl"].as_str().and_then(https),
        user_level: u64_of(&user["level"])
            .filter(|level| *level > 0)
            .map(|level| level as u32),
        time_ms: i64_of(&comment["time"]).unwrap_or(0),
        like_count: u64_of(&comment["likedCount"]).unwrap_or(0),
        liked: comment["liked"].as_bool().unwrap_or(false),
        reply_count: netease_reply_count(comment),
        quotes: comment["beReplied"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|quote| CommentQuote {
                        user_name: str_of(&quote["user"]["nickname"]),
                        content: (i64_of(&quote["status"]) != Some(-5)
                            && !quote["content"].is_null())
                        .then(|| str_of(&quote["content"])),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        preview_replies: if include_preview {
            comment["showFloorComment"]["comments"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|reply| netease_comment(reply, false))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        },
        emotes: netease_emotes(&content),
        images: Vec::new(),
        content,
    })
}

pub fn netease_items(data: &Value) -> Vec<CommentItem> {
    data["comments"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|comment| netease_comment(comment, true))
                .collect()
        })
        .unwrap_or_default()
}

fn bili_emotes(content: &Value) -> Vec<CommentEmote> {
    content["emote"]
        .as_object()
        .map(|emotes| {
            emotes
                .iter()
                .filter_map(|(placeholder, emote)| {
                    let url = emote["url"].as_str().and_then(https)?;
                    Some(CommentEmote {
                        placeholder: placeholder.clone(),
                        url,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn bili_images(content: &Value) -> Vec<CommentImage> {
    content["pictures"]
        .as_array()
        .map(|pictures| {
            pictures
                .iter()
                .filter_map(|picture| {
                    Some(CommentImage {
                        url: picture["img_src"].as_str().and_then(https)?,
                        width: u64_of(&picture["img_width"]).unwrap_or(0) as u32,
                        height: u64_of(&picture["img_height"]).unwrap_or(0) as u32,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn bili_comment(reply: &Value, include_preview: bool) -> Option<CommentItem> {
    let id = u64_of(&reply["rpid"]).filter(|id| *id > 0)?;
    let member = &reply["member"];
    let content = &reply["content"];
    Some(CommentItem {
        id: id.to_string(),
        user_name: str_of(&member["uname"]),
        avatar_url: member["avatar"].as_str().and_then(https),
        user_level: u64_of(&member["level_info"]["current_level"])
            .filter(|level| *level > 0)
            .map(|level| level as u32),
        content: str_of(&content["message"]),
        time_ms: i64_of(&reply["ctime"]).unwrap_or(0) * 1000,
        like_count: u64_of(&reply["like"]).unwrap_or(0),
        liked: i64_of(&reply["action"]) == Some(1),
        // rcount 为楼中楼数量，缺失时回退 count
        reply_count: u64_of(&reply["rcount"]).or_else(|| u64_of(&reply["count"])),
        quotes: Vec::new(),
        preview_replies: if include_preview {
            reply["replies"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|reply| bili_comment(reply, false))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        },
        emotes: bili_emotes(content),
        images: bili_images(content),
    })
}

pub fn bili_items(data: &Value) -> Vec<CommentItem> {
    data["replies"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|reply| bili_comment(reply, true))
                .collect()
        })
        .unwrap_or_default()
}
