# NeriPlayer Native 0.1.1

本次更新修复了 GPUI 播放页的切歌动画、加载封面时的闪屏和在线音频断流后意外跳歌的问题。

- **切歌动画**：上一首和下一首使用相反方向的封面滑动与缩放，歌名、歌手和专辑信息交叉淡入。
- **封面加载**：新封面下载期间保留原图和背景，快速切歌时忽略过期的图片请求。
- **断流恢复**：在线音频意外提前结束时，尝试重新获取播放地址并从原进度继续。恢复失败时保留当前曲目，点击播放可重试。

## 下载与安装

| 平台 | 文件 | 操作 |
| --- | --- | --- |
| Windows 10/11 x64 安装版 | `NeriPlayer-Native-0.1.1-win-x64-Setup.exe` | 双击运行安装向导，从开始菜单启动 |
| Windows 10/11 x64 便携版 | `NeriPlayer-Native-0.1.1-win-x64.zip` | 完整解压，双击 `NeriPlayer.exe` |
| Linux x64 | `neriplayer-native_0.1.1_amd64.deb` | `sudo apt install ./neriplayer-native_0.1.1_amd64.deb` |
| Linux AArch64 | `neriplayer-native_0.1.1_arm64.deb` | `sudo apt install ./neriplayer-native_0.1.1_arm64.deb` |

Linux 需要 Wayland、Vulkan 和 glibc 2.39 或更新版本。可运行 `dpkg --print-architecture` 查看架构，安装后从应用菜单启动「NeriPlayer 原生版」。

## 文件校验

下载 `SHA256SUMS` 和对应的安装包。在下载目录中，Windows 用 PowerShell 执行 `Get-FileHash .\NeriPlayer-Native-0.1.1-win-x64*` 并核对摘要；Linux 执行 `sha256sum -c --ignore-missing SHA256SUMS`。

可选的人声分离模型需另行下载。[构建说明与实测记录](https://github.com/zoinve/NeriPlayer-Desktop/tree/native-v0.1.1/experiments/gpui-player)
