// 评论（对齐 Android CommentRepository / NeteaseCommentMapper / BiliCommentMapper）：
// 网易云歌曲评论与 B 站视频评论的读取、发表、回复与点赞
use std::future::Future;

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};

use crate::platform_webview::netease_comment_token::mint_comment_token;
use crate::state::AppState;
use neri_common::error::{AppError, AppResult};

const PAGE_SIZE: u32 = 20;
const NETEASE_LENGTH_LIMIT: usize = 140;
const BILIBILI_LENGTH_LIMIT: usize = 1000;

pub use neri_platform::api::comments::*;
/// 写操作结果：业务失败按 Android CommentError 分类返回，网络层失败走 Err（结果不确定）
#[derive(Debug, Serialize, PartialEq)]
pub struct CommentActionResult {
    pub ok: bool,
    pub code: Option<i64>,
    /// permission | not_found | closed | server | verification | api
    pub reason: Option<&'static str>,
}

impl CommentActionResult {
    fn success() -> Self {
        Self {
            ok: true,
            code: None,
            reason: None,
        }
    }

    fn failure(reason: &'static str, code: Option<i64>) -> Self {
        Self {
            ok: false,
            code,
            reason: Some(reason),
        }
    }
}

/// 网易云业务码分类（对齐 Android neteaseCommentError；250 是易盾校验未通过）
fn netease_failure(code: i64) -> &'static str {
    match code {
        301 | 315 | 401 | 403 | -460 => "permission",
        250 => "verification",
        404 => "not_found",
        500..=599 => "server",
        _ => "api",
    }
}

fn netease_result(body: &Value) -> CommentActionResult {
    match i64_of(&body["code"]) {
        Some(200) => CommentActionResult::success(),
        code => CommentActionResult::failure(netease_failure(code.unwrap_or(-1)), code),
    }
}

// ---------- B 站 ----------
/// B 站业务码分类（对齐 Android biliCommentError）
fn bili_failure(code: i64) -> &'static str {
    match code {
        -101 | -102 | -111 | -403 | -412 | 12004 => "permission",
        -404 | 12006 => "not_found",
        12061 | 12002 => "closed",
        500..=599 => "server",
        _ => "api",
    }
}

fn bili_result(body: &Value) -> CommentActionResult {
    match i64_of(&body["code"]) {
        Some(0) => CommentActionResult::success(),
        code => CommentActionResult::failure(bili_failure(code.unwrap_or(-1)), code),
    }
}

async fn bili_aid(state: &AppState, video: &str) -> AppResult<u64> {
    if let Ok(aid) = video.trim_start_matches("av").parse::<u64>() {
        return Ok(aid);
    }
    let info = state.bilibili().get_video_info(video).await?;
    if info.aid == 0 {
        return Err(AppError::Api("bilibili video has no aid".into()));
    }
    Ok(info.aid)
}

fn parse_id(value: &str, what: &str) -> AppResult<u64> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| AppError::Other(format!("invalid {what}")))
}

fn validate_content(content: &str, limit: usize) -> AppResult<()> {
    // 与前端一致按 UTF-16 码元计长度（Android String.length 同口径）
    if content.trim().is_empty() || content.encode_utf16().count() > limit {
        return Err(AppError::Other("invalid comment content".into()));
    }
    Ok(())
}

// ---------- 命令 ----------

/// platform: netease（target = 歌曲 id）| bilibili（target = BV 号或 av 号）
/// sort: hot | newest | recommended（B 站没有推荐，按热门处理）
#[tauri::command]
pub async fn get_comments(
    platform: String,
    target: String,
    sort: String,
    page: Option<u32>,
    cursor: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<CommentPage> {
    let page = page.unwrap_or(1).max(1);
    match platform.as_str() {
        "netease" => {
            let song_id = parse_id(&target, "netease song id")?;
            let sort_type = match sort.as_str() {
                "newest" => 3,
                "recommended" => 99,
                _ => 2,
            };
            let body = state
                .netease()
                .get_song_comments(song_id, page, PAGE_SIZE, sort_type, cursor.as_deref())
                .await?;
            let data = &body["data"];
            let items = netease_items(data);
            Ok(CommentPage {
                total: u64_of(&data["totalCount"]).unwrap_or(0),
                has_more: data["hasMore"].as_bool().unwrap_or(false) && !items.is_empty(),
                cursor: data["cursor"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| data["cursor"].as_i64().map(|value| value.to_string())),
                items,
            })
        }
        "bilibili" => {
            let aid = bili_aid(&state, &target).await?;
            let body = state
                .bilibili()
                .get_video_comments(aid, page, PAGE_SIZE, if sort == "newest" { 0 } else { 1 })
                .await?;
            let data = &body["data"];
            let items = bili_items(data);
            let total = u64_of(&data["page"]["count"]).unwrap_or(0);
            Ok(CommentPage {
                has_more: !items.is_empty() && u64::from(page) * u64::from(PAGE_SIZE) < total,
                total,
                cursor: None,
                items,
            })
        }
        other => Err(AppError::Other(format!(
            "comments are not available for {other}"
        ))),
    }
}

/// 楼中楼：网易云用时间游标，B 站用页码（cursor 里放页码）
#[tauri::command]
pub async fn get_comment_replies(
    platform: String,
    target: String,
    comment_id: String,
    cursor: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<CommentPage> {
    let root = parse_id(&comment_id, "comment id")?;
    match platform.as_str() {
        "netease" => {
            let song_id = parse_id(&target, "netease song id")?;
            let body = state
                .netease()
                .get_song_comment_replies(song_id, root, PAGE_SIZE, cursor.as_deref())
                .await?;
            let data = &body["data"];
            let items = netease_items(data);
            // 楼中楼按时间翻页：优先取 data.time，缺失时退回本页最后一条的时间
            let next_cursor = i64_of(&data["time"])
                .filter(|time| *time > 0)
                .or_else(|| {
                    items
                        .last()
                        .map(|item| item.time_ms)
                        .filter(|time| *time > 0)
                })
                .map(|time| time.to_string());
            let has_more = data["hasMore"].as_bool().unwrap_or(false)
                && !items.is_empty()
                && next_cursor.is_some()
                && next_cursor != cursor;
            Ok(CommentPage {
                total: u64_of(&data["totalCount"]).unwrap_or(0),
                has_more,
                cursor: next_cursor,
                items,
            })
        }
        "bilibili" => {
            let aid = bili_aid(&state, &target).await?;
            let page: u32 = cursor
                .as_deref()
                .and_then(|value| value.parse().ok())
                .unwrap_or(1);
            let body = state
                .bilibili()
                .get_video_comment_replies(aid, root, page, PAGE_SIZE)
                .await?;
            let data = &body["data"];
            let items: Vec<CommentItem> = data["replies"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|reply| bili_comment(reply, false))
                        .collect()
                })
                .unwrap_or_default();
            let total = u64_of(&data["page"]["count"]).unwrap_or(0);
            let has_more = !items.is_empty() && u64::from(page) * u64::from(PAGE_SIZE) < total;
            Ok(CommentPage {
                has_more,
                total,
                cursor: has_more.then(|| (page + 1).to_string()),
                items,
            })
        }
        other => Err(AppError::Other(format!(
            "comments are not available for {other}"
        ))),
    }
}

/// 返回核对过的账号和令牌；写请求只以这个账号的凭据快照发出
async fn netease_comment_token(
    state: &AppState,
    app: &AppHandle,
) -> Result<(String, String), CommentActionResult> {
    mint_for_same_account(
        || state.netease().comment_account(),
        || mint_comment_token(app),
    )
    .await
}

/// 取易盾令牌最长要等几十秒，期间退出或换号就放弃，避免以另一个账号身份发出写操作
/// （对齐 Android 评论写操作取令牌后核对会话）
async fn mint_for_same_account<A, M, F>(
    account: A,
    mint: M,
) -> Result<(String, String), CommentActionResult>
where
    A: Fn() -> Option<String>,
    M: FnOnce() -> F,
    F: Future<Output = AppResult<String>>,
{
    let Some(before) = account() else {
        return Err(CommentActionResult::failure("permission", Some(301)));
    };
    let Ok(token) = mint().await else {
        return Err(CommentActionResult::failure("verification", None));
    };
    if account().as_deref() != Some(before.as_str()) {
        return Err(CommentActionResult::failure("permission", Some(301)));
    }
    Ok((before, token))
}

/// 发表评论：root_id / reply_to_id 都为空时是一级评论；回复楼中楼时 root_id 为所在一级评论
#[tauri::command]
pub async fn send_comment(
    platform: String,
    target: String,
    content: String,
    root_id: Option<String>,
    reply_to_id: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<CommentActionResult> {
    let content = content.trim().to_string();
    match platform.as_str() {
        "netease" => {
            validate_content(&content, NETEASE_LENGTH_LIMIT)?;
            let song_id = parse_id(&target, "netease song id")?;
            let reply_to = reply_to_id
                .as_deref()
                .map(|id| parse_id(id, "comment id"))
                .transpose()?;
            let (account, token) = match netease_comment_token(&state, &app).await {
                Ok(minted) => minted,
                Err(result) => return Ok(result),
            };
            let body = state
                .netease()
                .send_song_comment(&account, song_id, &content, reply_to, &token)
                .await?;
            Ok(netease_result(&body))
        }
        "bilibili" => {
            validate_content(&content, BILIBILI_LENGTH_LIMIT)?;
            let reply = match (root_id.as_deref(), reply_to_id.as_deref()) {
                (Some(root), Some(parent)) => Some((
                    parse_id(root, "comment id")?,
                    parse_id(parent, "comment id")?,
                )),
                (None, None) => None,
                _ => {
                    return Err(AppError::Other(
                        "bilibili replies need both root and parent".into(),
                    ));
                }
            };
            if !state.bilibili().has_comment_login() {
                return Ok(CommentActionResult::failure("permission", Some(-101)));
            }
            let aid = bili_aid(&state, &target).await?;
            let body = state
                .bilibili()
                .send_video_comment(aid, &content, reply)
                .await?;
            Ok(bili_result(&body))
        }
        other => Err(AppError::Other(format!(
            "comments are not available for {other}"
        ))),
    }
}

#[tauri::command]
pub async fn set_comment_liked(
    platform: String,
    target: String,
    comment_id: String,
    liked: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<CommentActionResult> {
    let comment_id = parse_id(&comment_id, "comment id")?;
    match platform.as_str() {
        "netease" => {
            let song_id = parse_id(&target, "netease song id")?;
            let (account, token) = match netease_comment_token(&state, &app).await {
                Ok(minted) => minted,
                Err(result) => return Ok(result),
            };
            let body = state
                .netease()
                .set_song_comment_liked(&account, song_id, comment_id, liked, &token)
                .await?;
            Ok(netease_result(&body))
        }
        "bilibili" => {
            if !state.bilibili().has_comment_login() {
                return Ok(CommentActionResult::failure("permission", Some(-101)));
            }
            let aid = bili_aid(&state, &target).await?;
            let body = state
                .bilibili()
                .set_video_comment_liked(aid, comment_id, liked)
                .await?;
            Ok(bili_result(&body))
        }
        other => Err(AppError::Other(format!(
            "comments are not available for {other}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn netease_emotes_expand_known_markers_once() {
        let emotes = netease_emotes("[大笑][大笑] [未知] [[可爱] 文本[");
        assert_eq!(
            emotes
                .iter()
                .map(|emote| emote.placeholder.as_str())
                .collect::<Vec<_>>(),
            ["[大笑]", "[可爱]"]
        );
        assert_eq!(
            emotes[0].url,
            "https://s1.music.126.net/style/web2/emt/emoji_86.png"
        );
        assert!(netease_emotes("没有表情").is_empty());
    }

    #[test]
    fn netease_comment_maps_quotes_preview_and_reply_count() {
        let comment = json!({
            "commentId": 11, "content": "好听[爱心]", "time": 1700000000000i64, "likedCount": 5, "liked": true,
            "user": {"nickname": "A", "avatarUrl": "http://p1.music.126.net/a.jpg"},
            "beReplied": [{"user": {"nickname": "B"}, "content": "原文"}, {"user": {"nickname": "C"}, "content": null, "status": -5}],
            "showFloorComment": {"replyCount": 2, "comments": [{"commentId": 12, "content": "楼中楼", "user": {"nickname": "D"}}]},
        });
        let item = netease_comment(&comment, true).unwrap();
        assert_eq!(item.reply_count, Some(2));
        assert!(item.liked);
        assert_eq!(
            item.avatar_url.as_deref(),
            Some("https://p1.music.126.net/a.jpg")
        );
        assert_eq!(
            item.quotes,
            vec![
                CommentQuote {
                    user_name: "B".into(),
                    content: Some("原文".into())
                },
                CommentQuote {
                    user_name: "C".into(),
                    content: None
                },
            ]
        );
        assert_eq!(item.preview_replies.len(), 1);
        assert_eq!(item.emotes.len(), 1);
        assert_eq!(
            netease_comment(&json!({"commentId": 1, "content": ""}), true)
                .unwrap()
                .reply_count,
            None
        );
    }

    #[test]
    fn bili_comment_maps_emotes_images_level_and_like_state() {
        let reply = json!({
            "rpid": 7, "ctime": 1700000000, "like": 3, "action": 1, "rcount": 4,
            "member": {"uname": "U", "avatar": "//i0.hdslb.com/a.jpg", "level_info": {"current_level": 6}},
            "content": {
                "message": "哈[doge]",
                "emote": {"[doge]": {"url": "//i0.hdslb.com/bfs/emote/doge.png"}, "[bad]": {"url": ""}},
                "pictures": [{"img_src": "//i0.hdslb.com/p.jpg", "img_width": 1200, "img_height": 800}],
            },
            "replies": [{"rpid": 8, "member": {"uname": "R"}, "content": {"message": "回复"}}],
        });
        let item = bili_comment(&reply, true).unwrap();
        assert_eq!(item.time_ms, 1_700_000_000_000);
        assert_eq!(item.user_level, Some(6));
        assert!(item.liked);
        assert_eq!(item.reply_count, Some(4));
        assert_eq!(
            item.emotes,
            vec![CommentEmote {
                placeholder: "[doge]".into(),
                url: "https://i0.hdslb.com/bfs/emote/doge.png".into()
            }]
        );
        assert_eq!(
            item.images,
            vec![CommentImage {
                url: "https://i0.hdslb.com/p.jpg".into(),
                width: 1200,
                height: 800
            }]
        );
        assert_eq!(item.preview_replies[0].id, "8");
        assert!(item.preview_replies[0].preview_replies.is_empty());
    }

    #[test]
    fn action_results_classify_platform_codes() {
        assert_eq!(
            netease_result(&json!({"code": 200})),
            CommentActionResult::success()
        );
        assert_eq!(
            netease_result(&json!({"code": 301})),
            CommentActionResult::failure("permission", Some(301))
        );
        assert_eq!(
            netease_result(&json!({"code": 250})).reason,
            Some("verification")
        );
        assert_eq!(
            bili_result(&json!({"code": 0})),
            CommentActionResult::success()
        );
        assert_eq!(bili_result(&json!({"code": 12061})).reason, Some("closed"));
        assert_eq!(
            bili_result(&json!({"code": -101})).reason,
            Some("permission")
        );
        assert_eq!(bili_result(&json!({})).reason, Some("api"));
    }

    /// 回放取令牌前后读到的账号摘要，并记录是否真的去取了令牌
    async fn mint_with_accounts(
        accounts: [Option<&str>; 2],
        token: AppResult<String>,
    ) -> (Result<(String, String), CommentActionResult>, bool) {
        let reads = std::cell::Cell::new(0);
        let minted = std::cell::Cell::new(false);
        let result = mint_for_same_account(
            || {
                let index = reads.get();
                reads.set(index + 1);
                accounts[index].map(str::to_string)
            },
            || {
                minted.set(true);
                std::future::ready(token)
            },
        )
        .await;
        (result, minted.get())
    }

    #[tokio::test]
    async fn netease_comment_token_is_used_only_by_the_account_that_requested_it() {
        let (result, minted) =
            mint_with_accounts([Some("account-a"), Some("account-a")], Ok("token".into())).await;
        assert_eq!(result, Ok(("account-a".into(), "token".into())));
        assert!(minted);

        let permission = Err(CommentActionResult::failure("permission", Some(301)));
        for after in [Some("account-b"), None] {
            let (result, _) =
                mint_with_accounts([Some("account-a"), after], Ok("token".into())).await;
            assert_eq!(result, permission);
        }

        let (result, minted) = mint_with_accounts([None, None], Ok("token".into())).await;
        assert_eq!(result, permission);
        assert!(!minted, "未登录时不应弹出易盾令牌窗口");

        let (result, _) = mint_with_accounts(
            [Some("account-a"), Some("account-a")],
            Err(AppError::Other("fixture timeout".into())),
        )
        .await;
        assert_eq!(
            result,
            Err(CommentActionResult::failure("verification", None))
        );
    }

    #[test]
    fn content_length_counts_utf16_units() {
        assert!(validate_content("  ", 10).is_err());
        assert!(validate_content(&"字".repeat(140), NETEASE_LENGTH_LIMIT).is_ok());
        assert!(validate_content(&"字".repeat(141), NETEASE_LENGTH_LIMIT).is_err());
        assert!(validate_content(&"😀".repeat(71), NETEASE_LENGTH_LIMIT).is_err());
    }
}
