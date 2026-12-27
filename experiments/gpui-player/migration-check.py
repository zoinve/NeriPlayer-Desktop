"""Rebuild the inventory from upstream sources; preserve manual checkmarks by key."""
from pathlib import Path
import re
import sys

here = Path(__file__).resolve().parent
root = here.parents[1]
dest = here / "MIGRATION.md"
old = dest.read_text(encoding="utf8") if dest.exists() else ""
checked = set(re.findall(r"^- \[x\] `([^`]+)`", old, re.M))
lines = ["# 原生迁移核对清单", "",
         "由 `python migration-check.py` 按原版源码生成。`--check` 检查漂移。"
         "勾选须另有验证记录：页面核对入口、数据、空态、返回、布局、深浅色和动画；"
         "设置核对操作、持久化和恢复；宿主核对返回结构、授权、错误与取消。映射不代表验收。", ""]

def read(path):
    return (root / path).read_text(encoding="utf8")

def row(key, note):
    lines.append(f"- [{'x' if key in checked else ' '}] `{key}` — {note}")

routes = dict(re.findall(r"path: '([^']+)', name: '([^']+)'", read("src/main.ts")))
pages = dict(zip(
    "home netease-home-list explore library settings downloads recent playback-stats netease-playlist netease-album netease-manage netease-cloud netease-artist bili-artist youtube-artist bili-playlist youtube-playlist local-playlist local-artist hot-playlist server-album server-playlist server-artist favorite-playlist mod-page mod-collection debug".split(),
    ["Home", "Home / Netease，更多列表待补", "Explore / Netease", "Library", "Settings", "Downloads",
     "Recent", "Stats", "Netease / Playlist", "Netease / Album", "Netease / manage", "Netease / Drive",
     "Netease / Artist", "Explore / Uploader", "Explore / Artist", "BiliLibrary / Folder",
     "YoutubeLibrary / Detail", "Lists", "Library / 本地歌手", "WeekHot / MonthHot",
     "Server / Albums，详情待核", "Server / Playlists，详情待核", "Server / Artists，详情待补",
     "Collections / Favorites，收藏集合待核", "ModPage", "ModCollection", "Debug，操作待补"], strict=True))
lines.append(f"## 路由 · src/main.ts（{len(routes)}）\n")
for path, name in routes.items():
    row(name, f"`{path}` → {pages.get(name, '缺映射')}")

ids = re.findall(r"\{ id: '(\w+)', label:", read("src/components/settings/useSettingsSections.ts"))
tabs = dict(zip("general home shortcuts mods appearance now_playing lyrics desktop_lyrics playback quality audio audio_effects accounts backup listen_together downloads storage network performance about".split(),
                "General Home Keys Mods Appearance Player Lyrics Desktop Playback Quality Audio Playback/Audio/Vocal Accounts/Local Backup Together Downloads Storage Network Performance About".split(), strict=True))
lines.append(f"\n## 设置分区 · useSettingsSections.ts（{len(ids)}）\n")
for key in ids:
    row("settings/" + key, "Tab::" + tabs.get(key, "缺映射"))

titles = []
for path in [root / "src/views/SettingsView.vue", *sorted((root / "src/components/settings").rglob("*.vue"))]:
    for i, line in enumerate(path.read_text(encoding="utf8").splitlines(), 1):
        if 'class="setting-title"' in line:
            key = re.search(r"t\('([^']+)'", line)
            titles.append((path, i, key[1] if key else f"动态标题:{i}"))
lines.append(f"\n## 设置控件 · setting-title（{len(titles)}，动态子选项随所在控件验收）\n")
seen = {}
for path, i, key in titles:
    name = f"{path.stem}/{key}"
    seen[name] = seen.get(name, 0) + 1
    suffix = f"#{seen[name]}" if seen[name] > 1 else ""
    row(name + suffix, f"`{path.relative_to(root).as_posix()}:{i}`")

ops = re.findall(r'"([a-z]+\.[a-zA-Z]+)"', read("src-tauri/crates/neri-mod/src/broker/table.rs"))
files = sorted((here / "src/shell/mods").rglob("*.rs"))
sources = {f.relative_to(here).as_posix(): f.read_text(encoding="utf8").splitlines() for f in files}
notes = {"audio.listenState": "PCM 分析、前后台与授权：play 回归", "ui.homeSections": "当前布局顺序与可见性：play 回归", "platform.create": "未实现：仅权限分类",
         "platform.remove": "受限：仅取消喜欢", "platform.add": "受限：网易云",
         "platform.setLiked": "受限：网易云", "platform.match": "需实测登录后跨源搜索及第二次检索",
         "songs.closest": "离线 Vue 样例对照：match-check.mjs", "ui.share": "仅剪贴板",
         "ui.snackbar": "仅状态提示，返回 dismissed", "ui.show": "歌词、封面均打开播放页"}
lines.append(f"\n## 宿主 · broker/table.rs（{len(ops)}）\n")
for op in ops:
    hits = [f"`{f}:{i}`" for f, source in sources.items() for i, line in enumerate(source, 1) if f'"{op}"' in line]
    row(op, notes.get(op, "待核" if hits else "缺失：未找到分支") + (" · " + hits[0] if hits else ""))

text = "\n".join(lines) + "\n"
if "--check" in sys.argv:
    if old != text:
        sys.exit("MIGRATION.md out of date")
else:
    dest.write_text(text, encoding="utf8")
print(f"routes={len(routes)} sections={len(ids)} controls={len(titles)} broker={len(ops)}")
