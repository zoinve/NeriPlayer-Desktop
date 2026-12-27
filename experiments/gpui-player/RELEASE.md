# NeriPlayer Native 0.1.0

本次发布使用 GPUI 原生界面和 Rust 播放引擎。首次启动默认进入网易云音乐库，也可以添加本地音乐文件夹。设置和播放队列独立保存。

- **音乐库**：网易云红心同步、指定歌单、批量管理、本地目录变动监听。
- **播放**：逐字歌词、动态背景、封面模糊、队列排序、心动推荐标记和播放页评论。
- **桌面**：托盘、快捷键、桌面歌词，Windows 支持系统媒体控件。

## 下载与安装

| 平台 | 文件 | 操作 |
| --- | --- | --- |
| Windows 10/11 x64 安装版 | `NeriPlayer-Native-0.1.0-win-x64-Setup.exe` | 双击运行安装向导，从开始菜单启动 |
| Windows 10/11 x64 便携版 | `NeriPlayer-Native-0.1.0-win-x64.zip` | 完整解压，双击 `NeriPlayer.exe` |
| Linux x64 | `neriplayer-native_0.1.0_amd64.deb` | `sudo apt install ./neriplayer-native_0.1.0_amd64.deb` |
| Linux AArch64 | `neriplayer-native_0.1.0_arm64.deb` | `sudo apt install ./neriplayer-native_0.1.0_arm64.deb` |

Linux 需要 Wayland、Vulkan 和 glibc 2.39 或更新版本。可运行 `dpkg --print-architecture` 查看架构，安装后从应用菜单启动「NeriPlayer 原生版」。

## 文件校验

下载 `SHA256SUMS` 和对应的安装包。在下载目录中，Windows 用 PowerShell 执行 `Get-FileHash .\NeriPlayer-Native-0.1.0-win-x64*` 并核对摘要；Linux 执行 `sha256sum -c --ignore-missing SHA256SUMS`。

可选的人声分离模型需另行下载。[构建说明与实测记录](https://github.com/zoinve/NeriPlayer-Desktop/tree/native-v0.1.0/experiments/gpui-player)
