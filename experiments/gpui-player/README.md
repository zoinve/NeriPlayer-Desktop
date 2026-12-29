# NeriPlayer Native 0.1.1

[下载原生版](https://github.com/zoinve/NeriPlayer-Desktop/releases/tag/native-v0.1.1) · [界面验收记录](UI-CHECKLIST.md) · [迁移清单](MIGRATION.md)

Windows x64 运行 `Setup.exe` 安装，或解压 ZIP 后运行 `NeriPlayer.exe`。Linux 在下载目录运行 `sudo apt install ./neriplayer-native_0.1.1_$(dpkg --print-architecture).deb`，然后从应用菜单打开「NeriPlayer 原生版」。支持 `amd64` 与 `arm64`，需要 glibc 2.39 或更新版本、Wayland 和 Vulkan 驱动。原生版使用独立配置，首次使用请重新登录和添加本地音乐目录。

播放页切歌时，标题与作者交叉淡入，封面根据上一首、下一首的方向滑动。若新封面仍在下载，保留原封面和背景，图片就绪后再切换。

## MateBook 播放页开销对比

在已点亮并解锁的 Wayland 桌面、已阻止休眠的情况下，在独立目录放置 ARM64 Release `probe`、120 秒 `Benchmark.wav`、同名 `.png` 和 60 行 `.lrc`，执行 `timeout 195 python3 -u measure-linux-player.py`。脚本仅对子进程设置 `NERI_PROFILE_PLAYER=1`，按 Demo → 完整版 → 完整版 → Demo 启动同一二进制的 `--play` 和 `--library`，两者都全屏。预热 6 秒后采样 20 秒，暂停并稳定 2 秒后再采样 10 秒。完成后保留四份 JSON。

CPU 以单核 100% 计。GPU 按 MSM 驱动 `fdinfo` 的 `drm-client-id` 去重，仅统计播放器的引擎忙碌时间及周期。`busy_MHz` 是周期除以忙碌时间；DRM 驻留内存与进程内存不可直接相加。`callbacks` 是 GPUI 渲染回调频率，不代表屏幕实际呈现帧率。独立 Demo 暂停时仍申请动画帧，完整客户端有暂停停绘优化。

## Windows x64 一体包

在本目录执行 `python -X utf8 build-windows.py --release`，再执行 `python -X utf8 package-windows.py`。需要 MSVC、Windows SDK 和下方回归依赖。Windows 平台补丁会调整 Cargo.lock，建议在独立源码目录构建。脚本检查 GUI 子系统、图标、版本信息和 DLL 导入，解压到含中文与空格的临时目录后校验文件哈希。包内程序用独立配置启动，首次导入本地文件，第二次无参数启动并恢复队列。回归通过后才将 ZIP 和 SHA256 放入 `dist`。

## Windows 桌面集成回归

用 Windows 调试版或 Release 版运行 `python -X utf8 check-windows-desktop.py <客户端.exe> <证据目录>`。依赖 Pillow、winrt-Windows.Media.Control、winrt-Windows.Media、winrt-Windows.Foundation.Collections。需可见桌面和空闲的 F23。脚本在临时配置中生成两段静音 WAV，截取两种窗口尺寸，最小化后触发 F23，并通过系统媒体会话控制播放、切歌，再关闭和重启进程核对队列位置。托盘注册和释放通过 `Shell_NotifyIconGetRect` 核验，左键和中键通过向本进程窗口投递托盘回调测试。日志和截图在证据目录中。

## 在线音频断流回归

`python -X utf8 check-stream-recovery.py <调试版客户端路径>` 在临时目录生成静音 WAV，由本机 HTTP Range 服务模拟播放地址过期。旧地址在分段读取时返回 403，检查客户端是否重新取流、保留队列并从断流处继续。无需登录。此项模拟唤醒后的断流，不触发系统休眠。

Linux 测试需要按实时速率播放的音频输出。ALSA `null` 会快速消耗整首音频，可能在检查恢复位置前就自然切歌。

已知时长的在线歌曲在距结尾超过 5 秒、进度不足 98% 时提前耗尽，会用当前音质重新请求播放地址。恢复失败或恢复后 10 秒内再次断流，保留当前曲目，点击播放可重试。

## Windows 网易云实机回归

`python -X utf8 build-windows.py` 构建 MSVC 调试版，使用独立的 GPUI Windows/WGPU 适配层。开发配置单独优化 `neri-playback`，避免未优化的引擎在实时播放时落后于实际时间。

`neri-gpui-probe.exe --check-netease-live next.wav` 仅限 Windows 调试版，**会向当前真实账号提交听歌记录**。需要桌面版已有登录态、近期播放列表中可见且通过完整性检查的本地缓存歌曲，以及用于切歌的本地 WAV。测试使用临时配置和队列，通过 Win32 消息点击网易云、最近播放、歌曲、暂停、继续和下一首。切歌后核对常规回传线程的成功次数，并重新读取服务端同一首歌的 `playTime`。音频来自缓存和本地文件，此项不覆盖在线音频流。

`python -X utf8 check-windows-stream.py <调试版exe路径>` 使用独立临时配置，关闭听歌回传。需要 FFmpeg、已登录账号和单个通过校验的 FLAC 缓存，歌曲在最近播放首屏且有下一首。列表及播放地址请求访问网易云；解析后改用回环 HTTP Range 服务提供同一缓存歌曲的 128 kbps MP3 和原始 FLAC，下一首用测试音。换流首次返回 HTTP 503，检查原流继续播放，再由客户端重新选择无损并检查进度和完整队列。此项不验证外部 CDN 传输或自动重连。

**Linux 双架构打包**：在 Debian 构建机运行 `bash build-arm.sh --x64` 或 `bash build-arm.sh`（交叉编译 ARM64）。将 `$HOME/neri-gpui-target/<目标三元组>/release/neri-gpui-probe` 传给 `bash package-arm.sh`，脚本按 ELF 头识别架构，在 `dist` 生成 DEB 和 SHA-256 文件。目标机回归需要将包及校验文件、`check-package.sh`、`measure.py`、`A.flac`、`B.flac`、`B.png`、`signal.wav` 放在同一测试目录，执行 `bash check-package.sh 包文件名.deb`。

设置 → 模组：使用 `neri-mod` 沙箱。从文件或剪贴板预览脚本、授权、安装或更新，查看日志、启停、卸载。启动时加载已有的 `mods/index.json`。支持基础页面块、整页替换、按版本更新内容块、探索分区、歌单、歌手作品、专辑、分页去重和返回。表单、二维码和网页登录会话按模组 ID 写入原生客户端独立命名的加密凭据，退出时删除。Linux 网页登录单独启动临时 WebKit 窗口，需要 Python 3、PyGObject、GTK 3 和 WebKit2 4.1。地址及 Cookie 范围由 `neri-mod` 判定。

宿主支持当前播放、队列、歌词、播放模式、倍速、限速音量调整、本地歌单编辑、收藏和剪贴板。删除歌单时核对授权及歌单快照，需用户确认。集合点歌和播放全部使用 `ModSongRef`。

播放及下载解析 `source.url` 返回的 `url`、`urls` 和 `headers`。最多核对 16 个去重地址，任一越权则拒绝整组；跳过 M3U8，打开失败顺序尝试备用地址。共用 `neri-platform::mod_media`，每个 Range 请求和每次重定向重新校验模组、主机、端口与局域网授权，最多跟随 5 次。请求头按解析实例保存在内存中，Host、Range 等由客户端管理。跨协议、主机或端口时不转发 Cookie、Authorization、X-Api-Key 和 X-Auth-Token。

`NERI_MOD_VIEW=play` 和 `download` 配合 `NERI_MOD_CAPTURE=1 python3 measure.py --client` 使用三个隔离回环端口，分别作为原站、授权目标和未授权目标。服务检查同源相对跳转、跨端口请求头、实际分段读取或文件传输；下载用例另检查循环跳转、非 HTTP 地址、含用户信息的地址和撤权。

模组平台接口按网易云、B 站、YouTube Music 分发。`platform.list` 和 `offers` 可在未登录时查询；同源匹配直接返回。`songs.closest` 无需账号授权，最多比较 200 项；`platform.match` 最多并发三首，保留原序，未确定时用简化标题和首位歌手再搜一次。两者共享简繁、版本、歌手、时长和专辑评分。`node match-check.mjs` 用 Vue 原函数生成回归样例，重新编译后由 `NERI_MOD_VIEW=download` 沙箱核对。写入限网易云已支持的歌单添加和喜欢状态变更，取消喜欢需确认；创建歌单及从普通歌单移除暂不可用。线上账号写入和真实搜索结果仍待验证。

[逐项迁移清单](MIGRATION.md)：`python migration-check.py --check` 对照 Vue 路由、设置与 Broker 表检查漂移。

`downloads.list/has` 查询有来源记录的下载，`downloads.start/delete` 需确认。模组下载使用 `source.url` 的 `reason=download`；下载管理页接收进度并提供取消、重试，成功发布文件后发送 `download.finished`。删除时复核来源、大小及修改时间。`NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=download python3 measure.py --client` 使用隔离目录和回环合成音频，验证撤权、未登录平台查询、Wayland 操作、传输中断、重试、完成通知及删除清理。

`ui.dialog` 支持普通和宽版弹窗、分组列表、文本、开关、选项、滑块、单选、多选、搜索和自定义按钮。`ui.progress` 支持取消和按模组及 handle 更新进度。

内嵌页面（`blocks` / `page`）同时要求 `ui.dialog` 和 `ui.page`。弹窗有独立的视图编号，支持顶层文本、按钮及按钮组、输入、搜索、开关、滑块、选择、标签和选项卡，支持 `page.run` 回调、`page.show` 替换、同版本 `page.update` 和 `page.back` 返回结果。确认时合并具名控件和表单值；取消、请求失效或撤权时关闭视图。

普通页面与内嵌页面共用 `mods/blocks.rs`：行、列、换行、叠放、网格、分页标签、嵌套按 ID 更新、列表和封面横排。`page.more` 从第 2 页开始，失败可重试，末页停止。`blocks/pictures.rs` 异步加载包内图片和获授权的 HTTP(S) 图片，使用原版 `glyphs.json` 和 24×24 多图层矢量图标。

独立模组页面和内嵌对话框共用 `mods/native/dialog/embedded.rs` 的表单状态和控件。支持在 view、grid 和 pager 内使用输入、搜索、开关、滑块、选择、tabs 和 chips。每个视图单独保存状态；按 ID 和控件类型匹配重排后的字段，没有显式覆盖值时保留编辑内容。Enter 等待变更回调后提交，Escape 退出独立页面的输入焦点。页面被覆盖时发送 `page.shown`，返回或撤权时释放视图并发送 `page.close`。

`NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=standalone python3 measure.py --client` 使用隔离测试模组，Wayland 点击区域和开关，输入 `la` 触发两列交换，继续输入 `ke`、提交并退出焦点，检查返回重开与撤权清理。`client.png` 捕获提交后的表单。

`blocks/motion.rs` 处理最多 6 色的渐变、带 ID 卡片的 320ms 过渡和列表左右拖动。`prepare-window.py` 和 `prepare-renderer.py` 需配套使用：在独立 GPUI 副本里按容器中心组合平移、旋转和缩放，变换背景、文字、图片及图表路径，命中测试使用逆矩阵，不改变布局。当前验证范围是 Linux WGPU；复杂裁剪、阴影和旋转后拖动坐标尚未逐项对照 Vue。

列表更多按钮和右键在指针处打开浮动菜单，距窗口边缘至少 8px，支持禁用、危险项、Esc 和外部点击关闭。`blocks/chart.rs` 按 `BlockChart.vue` 的 11px 字宽估计、12px 间隔、实际画布宽度和末点优先规则选取横轴标签，再按字形宽度对齐；圆环图使用纵向图例和右对齐数值。

`NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=gallery python3 measure.py --client` 使用 Wayland 点击旋转卡片、双向拖动和操作菜单，检查中间帧、列表位置、7/31 个横轴标签的抽稀步长及沙箱回调顺序，保留含三种图表的 `client.png`。另设 `NERI_MENU_FRAME=1` 捕获菜单打开帧。`NERI_MOD_VIEW=embedded` 覆盖嵌套城市选择、整页替换、网格内键盘输入及提交、撤权和关闭清理。

`NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=blocks python3 measure.py --client` 需要测试目录中的 `B.png`，用回环图片与 Wayland 点击验证双列卡片、嵌套文字更新、图标及第 2、3 页追加。`NERI_MOD_VIEW=embedded` 另测弹窗内续页失败、原页重试、点击追加行返回结果及关闭清理。

`NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=embedded python3 measure.py --client` 验证页面权限拒绝、Wayland 选择后动态更新按钮、整页替换、键入与提交、Escape、脚本返回及运行中撤权。沙箱检查 `page.closed`、`cleanup` 执行次数和定时器是否停止。

`NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=dialog python3 measure.py --client` 通过隔离沙箱和 Wayland 键鼠事件验证撤销授权、重复字段拒绝、Escape 取消后阻止连续弹窗、列表对象返回、表单提交、多选上限和顺序、进度更新及取消。`client.png` 捕获提交前的表单。

`NERI_MOD_CAPTURE=1 NERI_MOD_VIEW=play python3 measure.py --client` 使用隔离数据目录、测试模组和回环合成音频，验证 Wayland 安装与歌单点击、授权与撤销、原生解码、进程重启后恢复会话及退出清理。

模组电台通过 `source.radio` 或带种子的 `source.similar` 取歌，按批去重、接近队尾时续载。停止电台只停止续载；切换队列、账号变化或撤销授权会丢弃待返回批次。`library.saved` 与客户端关注和收藏快照共用数据，收藏专辑或歌单需要额外的 `platform.read`。`history.*` 读取原生播放计时生成的本地日记录，按小时统计时长，支持日期筛选、排名、分页和单曲查询；不会从旧版周榜反推出历史明细。`play` 回归覆盖电台及本地歌手收藏，平台账号歌单快照需另行在线验证。

`play` 还检查 `ui.homeSections` 国内/国际布局顺序和隐藏状态，以及 `audio.read` 授权后的 `neri.audio.listen` 和 `listenState`。使用回环合成音频实际解码，检查频带、波形、节拍、暂停状态、撤权停发、重新授权及退订释放分析器。监听使用最近的 2048 个采样点，每个模组最多一个待完成的回调；后台回调需要 `background: true`。

改用 `NERI_MOD_VIEW=qr` 捕获扫码待确认界面；`NERI_MOD_VIEW=login` 使用模拟票据和临时回环 HTTPS 服务，验证过期刷新、扫码确认、沙箱歌单编辑、Wayland 删除确认、网页登录、HttpOnly Cookie 范围、重启恢复及跨模组隔离。

`NERI_MOD_CAPTURE=1` 配合 `measure.py --client` 在临时目录安装示例脚本。`NERI_MOD_VIEW=manage|page|collection|back|album` 选择截图终点；`album` 覆盖 Wayland 点击安装和打开歌单、磁盘索引校验、启停、分页去重、返回及歌手到专辑的跳转。

可拖入文件和目录，Ctrl+O 选文件、Ctrl+Shift+O 选目录；列表支持 Ctrl+A 多选、Esc 退出，批量播放、插入下一首、收藏和加入歌单。个人服务器下载默认并发两项，可调至 1–8 项，可重试或取消。恢复播放时保留随机顺序。

设置页按常规、首页与内容、快捷键、外观、正在播放、歌词、桌面歌词、播放与音效、音质、音频输出、卡拉 OK、账号、本地音乐、备份与恢复、一起听、下载、存储、网络、性能及关于分区。窄窗口使用横向标签。Ctrl+F 搜索分区与选项关键词，回车进入首个匹配分区。「音质」可分别设置网易云、YouTube Music 和哔哩哔哩的默认档位，当前平台复用播放页的换流逻辑。「正在播放」可选卡片或黑胶封面，分别隐藏音源徽标、顶部标题和底部工具栏。

一起听保存服务器和昵称；下载设置复用任务队列、并发数和目录；存储显示下载文件和首页封面内存估算，可释放首页缓存。低性能模式暂停动态背景。可选诊断日志写入 `NeriPlayer-native/diagnostics/client.log`，记录页面和连通性，达到 1 MiB 后轮换。

设置 → 网络：自定义 HTTP / SOCKS5 代理优先，关闭后恢复原来的系统代理偏好。地址不支持内嵌账号或密码。DNS 可选择系统、预设或自定义 HTTPS 端点。改动保存至原生配置并重置解析缓存和路由记忆，新请求使用新配置。网易云、哔哩哔哩、YouTube、Subsonic 的 API 使用平台后端的失败回退，取流沿用平台最近成功的出口。局域网房间文件传输保持直连。

在 Linux 测试目录中将可执行文件命名为 `probe`，运行 `python3 route-check.py`。脚本在临时目录建立本地 HTTP、SOCKS5 和 TLS DNS 测试服务，用两个独立进程保存、恢复配置，按服务端收到的请求验证路由。临时证书仅传给测试子进程。`NERI_ROUTE_CAPTURE=1 python3 measure.py --client` 检查网络设置界面。

关于页连续点击顶部卡片七次（间隔小于 3 秒）开启开发者模式，再点进入调试页。提供概览、网络、日志、原生 panic 位置和一起听状态。`NERI_DEBUG_CAPTURE=1` 配合 `measure.py --client` 用 Wayland 点击验证，默认使用回环 HTTP；加 `NERI_DEBUG_ONLINE=1` 访问真实站点，`NERI_SYSTEM_TAB=room|downloads|storage|network|performance|about` 选取设置截图。

「外观」支持跟随系统、浅色、深色，旧配置从 `light` 迁移。强调色可选九种预设、封面或 Linux 桌面门户，动态来源不可用时回退到所选预设。主题和选色采用 320 ms 交叉淡化。背景偏色可跟随强调色、保持中性或指定 RGB。文字大小（85%–150%）、界面缩放、应用字体、背景图片及模糊、不透明度和暗化保存在 `client.json` 的 `appearance` 中。`build-arm.sh` 通过 `prepare-window.py` 在构建目录为 GPUI 加入窗口级缩放，统一调整逻辑视口、绘制和输入坐标，不修改共享 Cargo 缓存。

应用图标复用 `public` 中的九套资源，更新侧栏和 Linux 托盘；Wayland 系统窗口图标由桌面决定。增强毛玻璃默认 36px（12–64px，步长 4），启用壁纸时设置卡片、搜索框和统计切换栏实时采样底层，半径调整不再重新解码壁纸。`NERI_LOOK_CAPTURE=1` 配合 `measure.py --client` 检查 Wayland 选色、过渡中间帧、滑杆拖动和配置落盘；加 `NERI_LIGHT=1` 验证浅色，或加 `NERI_GLASS_CAPTURE=1` 验证 90% 缩放、律动图标、条纹背景及 48px 玻璃半径。

设置 → 首页与内容和首页右上角共用栏目编辑器。可拖动雷达、继续收听、热力与榜单、推荐歌单、哔哩哔哩音乐、我的音乐，也可展开后拖动子栏目；眼睛按钮切换显示，恢复默认会清除栏目排序和隐藏偏好。关闭搜索历史会暂停记录并隐藏已有关键词，重新开启后可见。MateBook 用 `NERI_LAYOUT_CAPTURE=1 python3 measure.py --client` 验证真实拖动和配置落盘；叠加 `NERI_HOME_CAPTURE=1 NERI_HOME_ONLINE=1` 可检查拖动后的在线首页。

首页「哔哩哔哩音乐」提供热门榜、原创榜切换和音乐分区热门视频，榜单分别缓存 10 分钟。「我的音乐」展示最近播放、本地音乐（各最多 24 首）、B 站自建收藏夹及网易云账号歌单（各最多 12 个），空栏目自动省略。`NERI_MEDIA_CAPTURE=1 python3 measure.py --client` 用本地音频和模拟账号验证媒体库；叠加 `NERI_HOME_ONLINE=1` 改为实取 B 站榜单并通过 Mutter Wayland 点击原创榜。

收藏页「热点」按本地自然周、月分别统计累计收听满 10、30 分钟且至少计次一次的歌曲，按次数、时长、最近播放和曲目标识排序。连续播放满 30 秒或自然结束计一次，暂停期间不计时。数据从原生客户端开始记录，独立于网易云听歌同步。`NERI_HOT_CAPTURE=1` 和 `NERI_LEVEL_CAPTURE=1` 分别用于 `measure.py --client` 的榜单与音质设置测试。

播放页支持 480 ms 可反向滑动过渡，封面快照独立飞向卡片或黑胶中心，到达后淡出 200 ms。黑胶播放时每 25 秒旋转一周，暂停时停止。设置 → 正在播放 → 音频信息可选择显示格式、码率、声道、采样率和位深，解码器未提供的字段自动隐藏。

右上角「更多」可直接调整全局歌词偏移和字号，点击数值复位；提供复制分享信息、评论（网易云和 B 站）、一起听、播放统计、添加到歌单和设置入口。子面板支持歌曲详情、全局/平台/单曲歌词校准、歌词排版、倍速与五段均衡器、卡拉 OK 混音。Esc 从子面板返回主菜单，再按一次关闭；点击面板外直接关闭。

桌面歌词可选单句、双句交替或前后句布局，支持七套配色、逐字高亮和翻译/注音。设置中的卡拉 OK 使用 `neri-neural`，需要先导入对应模型才能分离人声与伴奏。

首页：未登录时加载网易云公开雷达、榜单及推荐歌单，登录后增加私人漫游、每日推荐和每日推荐歌单。通过顶部栏目按钮切换可见性。`NERI_HOME_CAPTURE=1 NERI_HOME_ONLINE=1 python3 measure.py --client` 可在测试目录验证公开接口并截取首页；默认回归不访问这些接口。

一起听 → 在线房间：先播放可共享的平台曲目，再创建房间并复制邀请链接。听众可粘贴原版邀请链接加入。房间通过 WebSocket 推送状态，断线时回退到 HTTP 并自动重连。开启「跟随房间队列与播放」后会替换本机播放队列，跟随切歌、播放、暂停和进度；支持网易云、Bilibili 和 YouTube Music 的可映射曲目。仅共享曲目标识与元数据，音频由各自的客户端解析。

一起听 → 局域网：房主先打开本地歌曲（每首最大 1 GiB），创建房间时共享播放队列中的本地曲目，超过 2000 首时只共享当前曲。成员通过 mDNS 或局域网 IP:端口加入，凭会话令牌下载当前音源至临时文件，校验 SHA-256 后独立解码。队列使用房间内的随机曲目标识，不发送本地路径。房主可分别控制播放/暂停和进度/队列权限。支持选曲、上下首、重排、移除、房主重新加入、循环和随机模式。成员断线后按原地址和房间 ID 最多重试 5 次，重新校时并接收房主快照。

`python3 measure.py --lan` 启动两个 Wayland 进程，仅房主传入 `A.flac` 和 `B.flac`（两首不同标题、至少 15 秒）。比较队列摘要、实际解码、权限拒绝和断线期间编辑后的恢复，生成 `lan-host.png`、`lan-guest.png`。`NERI_LAN_LARGE=1` 扩展至 402 个队列条目以验证超出 64 KiB 的分片传输。

跨设备：分别用 `bash build-arm.sh` 和 `bash build-arm.sh --x64` 构建 ARM64 和 x86_64 Linux 客户端，在两台设备的独立测试目录放置可执行的 `probe`，仅房主目录放两个测试音频。两端启用名为 `GPUI-test` 的休眠抑制后执行：

```sh
python lan-devices.py --host matebook /tmp/host-dir --guest nas /tmp/guest-dir --out results --large
```

默认连接两端 `wayland-0`；访客目录如有解压至 `stage/` 的 Ubuntu x86_64 Weston 14 和 libweston-14-0，使用私有无头 Wayland 与 Lavapipe。每次使用新输出目录保存双端日志和截图。按播放指令版本对齐，在计划播放约 800 ms 后分别测量「解码位置 − 起始位置 − 自计划播放点经过的时间」，比较两端差值，另测暂停位置差。该值包含校时和解码计时误差，不测量声卡或扬声器延迟。断线通过测试客户端主动中断连接触发。

`measure.py --client` 使用回环服务测试断线重连、状态版本过滤、队列映射与实际切歌。单独运行 `./probe --check-room-online` 会在默认线上服务器创建临时房间，用两个独立会话验证邀请、成员和 WebSocket 进度同步，然后退出。

播放页「更多」可编辑歌曲名称、歌手和受支持平台的封面地址，或恢复原信息。歌词编辑器分原文、翻译、音译三轨，支持 LRC、逐字 YRC，回车换行，Ctrl+Enter 应用。编辑保存在原生客户端配置，切换歌曲后旧草稿不能提交。网易云提供五档音质，B 站和 YouTube Music 可选择优先兼容的高码率、接近 128 kbps 或最低码率；新流打开成功后才替换当前解码器并保存偏好。

播放页可调字号、行距和居中，默认字号 40 px。短句按实际字宽布局，长句在可用宽度内缩放。滚轮或触控板浏览歌词时暂停自动跟随，点按某行可跳转，停止滚动 4 秒后恢复跟随。

设置 → 读取备份：可选择原版 JSON、压缩 Protobuf 或旧版备份，也可从 GitHub 仓库、WebDAV 目录只读预览后合并。远程凭据仅用于本次读取。导出 `backup.json` 或 `backup.bin` 保留支持的在线歌曲、歌单顺序、喜欢、最近播放及关联单曲偏移，不覆盖同名文件。本地文件使用歌单页 M3U8 导入导出。

设置 → 备份与恢复 → 双向同步：配置一个已有 GitHub 仓库（`owner/repo`）或 HTTPS WebDAV 目录，使用「立即同步」合并并写回。可选 10、15、30 分钟自动同步，网络出错后自动模式一分钟重试。旧协议升级需确认。断开会移除本机凭据和该目标的同步基线。同步使用原版 `neri-library` 归档与合并逻辑，`client.json` 保存版本、歌单标识和上次合并结果，凭据由独立密钥保存，归档数据库为 `archive.db`。当前映射在线歌单曲目、喜欢、最近播放和关联单曲歌词偏移，本地音频留在各自设备。

`sync-devices.py --arm <SSH别名> <测试目录> --x64 <SSH别名> <测试目录>` 在两台设备的独立临时配置中反复启动 `probe --check-sync`。每台设备需有对应架构的可执行文件 `probe` 和 `GPUI-test` 防休眠锁。通过 SSH 回环转发访问一次性的 GitHub REST/GraphQL 和 WebDAV 协议测试服务，模拟断线及并发写冲突；`--provider ui` 使用 ARM 设备上的 `measure.py --client` 音频素材与 Wayland 会话验证设置页面。

探索页的网易云、哔哩哔哩和 YouTube Music 共用搜索框和历史记录，切换平台时沿用输入中的关键词。B 站支持扫码登录、个人收藏夹和稍后再看，会话仅保留在内存中。网易云与 B 站曲目可查看评论及楼中楼。歌词支持按来源和单曲校准、导入本地 LRC/YRC/TTML、手动搜索并替换当前播放歌词。原版数据库预览可合并单曲偏移。

本地音乐分类提供歌单、歌手网格和文件。歌手可按名称、歌曲数量排序，可点击头像查看歌曲或悬停播放。`NERI_ARTIST_CAPTURE=1 python3 measure.py --client` 截取歌手网格；`NERI_VIDEO_CAPTURE=1 python3 measure.py --client` 在线验证从 B 站输入框切到 YouTube Music、加载封面和清空搜索。两种模式均输出 `client.png`。

在「本地音乐 → 歌单」点「多选」，拖动右侧手柄可调整歌单顺序，侧栏同步更新。支持全选和二次确认删除。拖动时先为重叠行实时应用 2.8px 模糊，再合成 28px 模糊、1.42 倍饱和度的浮层。

`NERI_LIST_CAPTURE=1 python3 measure.py --client` 验证排序回调、选中项和详情返回。GNOME Wayland 单屏全屏测试用 `NERI_POINTER_CAPTURE=1 python3 measure.py --client`：通过 Mutter 移动系统鼠标，确认手柄悬停后按下并从第一行拖到第三行，截图保存为 `client.png`。松手后从临时目录重新读取序列化的客户端配置并核对歌单顺序。

歌曲列表右键可播放、插队、追加队列、加入歌单、复制信息或定位本地文件。网易云专辑、歌手和歌单，以及 B 站与 YouTube Music 创作者页的合集卡片支持右键打开、复制链接和浏览器跳转。菜单使用 24px 背景模糊、14px 圆角、120ms 进入和 80ms 退出，支持方向键、Home/End、回车和 Esc。

WGPU 同帧多层合成：`src/glass.rs` 和 `src/glass.wgsl` 交替使用两张场景纹理，将各层底图降采样到 1/8 宽高，横纵高斯模糊后按裁剪区、圆角、透明度和饱和度合成，再绘制前景。模组对话框遮罩使用 6px 模糊和 1.1 倍饱和度。玻璃渲染不回读 CPU。

MateBook 全屏 1536×960 逻辑像素：在 `probe` 旁执行 `python3 glass-check.py`（需 Pillow），检查动态背景和模拟滚动列表各两个时刻，保存原图、GPU 合成、Pillow 参考三列 `glass-review.png`，以及带中间色带和前景标记的双层 `stack-*.png`。`NERI_GLASS_SCENE=stack ./probe --benchmark` 依次运行两场景的关闭/开启移动双层玻璃对照，每组 5 秒，前 1.25 秒预热，统计 GPUI 回调间隔。

GNOME Wayland 下 `NERI_MENU_CAPTURE=1 python3 measure.py --client` 通过 Mutter 右键第一首歌并点击“下一首播放”，核对当前索引与插入位置。追加 `NERI_UP_CAPTURE=1` 则右键模拟 UP 主的合集，检查链接、窗口右侧避让及 Esc 关闭后保留分区。两种模式都生成 `client.png`。

「音乐库 → 哔哩哔哩」提供扫码登录、稍后再看、自建和订阅收藏夹、合集及分页。列表按可见行加载封面，点击松手后进入详情。`NERI_BILI_LIBRARY_CAPTURE=1 python3 measure.py --client` 使用离线合集数据截图。

「音乐库 → YouTube Music」可切换账号歌单和本机收藏。点击「使用本机登录」从本机原版加密存储读取 YouTube Music 会话，刷新歌单和打开详情时自动翻页，播放解析使用同一会话。会话更新只保留在内存中，「断开」清除原生客户端的会话与账号歌单。`NERI_YT_LIBRARY_CAPTURE=1 python3 measure.py --client` 使用模拟会话、两页歌单、在线缩略图和回环音频验证点击详情、选曲与返回。

设置 → 预览原桌面版数据：以只读事务读取当前设备原版 `NeriPlayer/neri_user_data.db`，确认合并时保留已有歌单、收藏和历史，导入可用本地文件、支持的远程曲目与最近 200 条记录。同名且内容不同的歌单另存。探索支持 B 站热榜、公开收藏夹、UP 主投稿，以及 YouTube Music 歌手、专辑和歌单浏览。

无参数启动客户端，`--library 路径…` 添加文件或文件夹。原生壳复用 `neri-library`、`neri-playback`、`neri-platform`，配置与本地歌单独立保存到系统配置目录 `NeriPlayer-native/client.json`。网易云扫码会话默认仅保存在内存中，Release 可在设置开启「记住网易云登录」，通过 `neri-common` 独立加密保存并在恢复时校验账号。`--benchmark` 单独运行渲染基准。

本地音乐库支持标题、歌手、专辑和时长排序，点击歌手或专辑筛选。移除扫描来源只影响索引。音频设置包括变速、变调、左右平衡、均衡器、增益、音量归一化、输出设备和网易云音质。Linux 使用系统输出时，选择设备会更改系统默认输出。

[MateBook 原生客户端截图](client-preview.png)。`--check-client A.flac B.flac` 用临时内存状态验证本地曲库、队列、歌单和播放控件。`python3 measure.py --client` 还需下方的 `signal.wav`，以回环 HTTP 服务代替平台音频地址，验证换歌与会话取消。

[固定帧对照](comparison.png)：左为 Vue `NowPlaying`，右为 MateBook E Go 上 GPUI 的渲染结果。两侧使用同一份合成封面、中文测试文本和暗色调色板。逻辑尺寸为 1536×960，右侧由 2560×1600 缩小。背景时间为 13/12 秒，歌词时间为 1.1 秒。独立 Vue 页面没有收到播放器进度事件，进度条保持在 0:00，当前行整行点亮；GPUI 固定帧保留逐字遮罩。

`--play` 单独启动宽屏播放页，读取本地标签、同名或内嵌封面及歌词，通过 `PlayerEngine` 和 `PlayQueue` 顺序播放。点击中央按钮播放或暂停，点击两侧按钮切歌，点击波形跳转，点击左上角退出。

[MateBook 自动续播截图](queue-preview.png)：两段带标签的测试噪声，分别配有同名 PNG 和 LRC。第二段使用橙色测试图。现在 `src/artwork.rs` 会从实际封面提取五组着色器颜色，缺图时回退到基准色。普通 LRC 按行高亮，带词时间的 YRC/TTML 按字形宽度推进遮罩；翻译在上，注音在下。点击歌词跳转。设置中可以单独开关逐字、翻译、注音和调节时间偏移。

最近播放 → Ctrl+F 按标题、歌手或专辑定位歌曲。点击结果从该曲开始播放，队列保留完整历史顺序。支持相对时间、播放律动条、随机播放和多选；`NERI_RECENT_CAPTURE=1` 配合 `measure.py --client` 验证筛选、队列和时间显示并截图。

网易云支持推荐、精品、每日推荐、云盘、关注歌手、收藏专辑、云端最近播放和周/总统计。搜索可切换单曲、歌手、专辑和歌单。`--client` 用离线响应验证解析和队列隔离，不需要账号。真实登录与云端操作不在自动测试范围。听歌记录同步默认关闭，开启后按实际播放满一秒结算。

网易云歌单管理包括创建、重命名、增删歌曲、删除与收藏；操作受登录会话、所有者和特殊歌单限制。探索页提供哔哩哔哩与 YouTube Music 的访客搜索、翻页及队列入口。音乐服务器页使用原有 `AccountStore` 和 `SubsonicClient`，支持添加账号、专辑、歌手、歌单、收藏、随机与歌曲搜索；播放队列只保留未签名引用。`measure.py --client` 在本机模拟 OpenSubsonic 响应，测试不使用真实服务器账号。

下载页可保存个人服务器的原始音频，支持目录选择、取消、格式校验和自动重新扫描，不覆盖同名文件。队列和播放位置保存在独立的 `queue.json`，启动后按播放键恢复。迷你播放器与桌面歌词是独立 GPUI 窗口。

下载管理按日期、标题、歌手或大小排序，Ctrl+F 搜索已下载歌曲。已知长度显示 180ms 进度过渡，未知长度显示 1.2s 循环进度条。清除已结束任务仅清理显示记录。播放统计支持周榜、总榜和歌曲搜索，筛选后保留原榜名次。运行 `measure.py --client` 时分别设置 `NERI_DOWNLOAD_CAPTURE=1` 或 `NERI_STATS_CAPTURE=1`，可用本地音频、模拟任务与榜单检查页面。

网易云歌手详情显示横幅、头像、曲目与专辑数、简介，支持单曲和专辑分页。歌手页搜索和播放限当前页。专辑详情显示发行日期、简介与曲目，返回时恢复歌手专辑页。本地歌单详情支持 Ctrl+F 筛选，播放和多选仍按原歌单索引处理。`measure.py --client` 设置 `NERI_LOCAL_DETAIL_CAPTURE=1` 检查本地歌单；设置 `NERI_MUSICIAN_CAPTURE=1` 在线检查歌手页，追加 `NERI_ALBUM_CAPTURE=1` 检查专辑跳转和逐层返回。

YouTube Music 歌手和 B 站 UP 主详情支持 Ctrl+F、播放全部、随机播放、返回，以及将已加载曲目按顺序收藏为本地快照。在“我喜欢的音乐 → 收藏歌单”重新打开时，无需重新查询平台歌单；封面和音频仍需联网。关注保存在本机，可从“我喜欢的音乐 → 关注的歌手”回访，不修改平台账号。B 站支持投稿、合集和系列分页、失败重试。YouTube Music 按歌手实际返回的分区展示曲目、专辑、视频、歌单及相关歌手，支持手动加载更多，播放队列只包含当前分区已加载的曲目。

`measure.py --client` 设置 `NERI_CREATOR_CAPTURE=1` 检查 YouTube Music 公开歌手搜索、分区切换与本地关注；分别追加 `NERI_SECTION_CAPTURE=1` 截取专辑分区、`NERI_CREATOR_MORE=1` 检查歌曲扩展与去重、`NERI_SAVED_CAPTURE=1` 检查快照序列化、返回与重开。单独设置 `NERI_UP_CAPTURE=1` 用模拟数据检查 B 站投稿、合集和系列切换及第二页失败重试。

Linux 使用 MPRIS 和 StatusNotifierItem。托盘中键切换播放，滚轮调节音量。Wayland 启动时查询已有的系统授权。GNOME 要求应用 ID 对应可识别的 `io.neriplayer.Native.desktop`，测试脚本临时提供隐藏条目。在设置 → 快捷键中点击「请求系统授权」，全局键盘绑定以桌面门户确认为准。全局鼠标键在 Linux 不生效。

快捷键表包含 17 个动作。点击键位后按下组合键、中键或侧键，Esc 取消，Backspace/Delete 清空。重复键位在同一列内转移；逐项重置恢复该行两列。`client.json` 的 `bindings.local` 和 `bindings.global` 仅保存覆盖项。默认 Ctrl+Shift+P 播放/暂停，Ctrl+Shift+方向键切歌或调音量，左右键快退/快进 5 秒，Shift+左右键跳转 30 秒。`NERI_KEYS_CAPTURE=1` 配合 `measure.py --client` 测试 Wayland 键位录制、冲突转移、触发和独立配置落盘。

- `src/amll.rs`：按 AMLL 的行定位、弹簧、延迟和逐字时间计算每帧参数。启动时用 MiSans Bold 生成清晰及三档高斯模糊的字形图集。
- `src/hyper.rs`、`src/hyper.wgsl`：在 GPUI 渲染器中绘制背景和歌词，按像素插值模糊与亮度。背景单独限频，歌词随窗口动画回调更新。
- `src/controls.rs`：绘制封面、标题、按钮和波形。`prepare-fonts.py` 使用项目内字体生成固定标签和图标。
- `src/audio.rs`：本地播放、HTTP(S) 直链分段播放、暂停、异步跳转、结束检测和 PCM 电平采样。`--stream` 通过 `RemoteAudioSource` 与 `PlayerEngine` 播放单条支持 Range 的音频地址，使用容器时长，不解析平台分享页或登录信息。
- `src/local.rs`：在工作线程生成歌词和翻译的纹理，按播放位置维护 16 行循环缓存。平滑时钟按渲染帧推进，并受实际音频进度限制。

## 复测

`build-arm.sh` 针对 Debian 交叉编译环境，使用 Rust 的 `aarch64-unknown-linux-gnu` 目标、ARM64 GCC/G++ 14、目标平台开发库和 Python 的 Pillow、fonttools、brotli、uharfbuzz。首次构建前用 `cargo fetch --locked` 准备依赖。脚本在 `~/neri-gpui-target` 中复制并修改 GPUI 0.3.0 渲染器，独立于播放器构建。更换字体后需要删除该目录内的 `neri-assets/.ready` 以重新生成素材。

```sh
bash build-arm.sh
```

将 `~/neri-gpui-target/aarch64-unknown-linux-gnu/release/neri-gpui-probe` 复制到 ARM64 Wayland 设备的测试目录，命名为 `probe`，在该目录运行：

```sh
./probe --reference  # 输出 gpui-reference.png 并退出
./probe --play /path/to/first.flac /path/to/second.flac
# 音频从本地读取；用已匹配的网易云曲目 ID 通过 LyricsManager 获取歌词。
./probe --netease-lyrics "$SONG_ID" /path/to/song.flac
./probe --stream "$AUDIO_URL"
# 本机临时 HTTP 服务，仅监听回环地址；播放后跳到 120 秒并检查分段请求。
ffmpeg -f lavfi -i anoisesrc=amplitude=0.003:duration=180:sample_rate=48000 -ac 2 -c:a pcm_s16le signal.wav
python3 measure.py --stream
# 两段短测试音频：下一首、上一首、自然续播，输出 gpui-queue.png
./probe --check A.flac B.flac
# 两个 15 秒以上的测试文件，标题分别为 Morning 和 Sunset；测试配置保存在临时目录
python3 measure.py --media  # Linux MPRIS：播放、暂停、跳转、切歌、音量、退出
python3 measure.py --client  # 另需 signal.wav，含离线 1 秒听歌记录与过期请求测试
python3 measure.py   # 同目录需有 measure.py
# 生成低电平粉红噪声，验证播放、暂停、恢复、跳转、非零电平及全特效性能
ffmpeg -nostdin -f lavfi -i anoisesrc=color=pink:amplitude=0.04:duration=32:sample_rate=48000 -ac 2 -c:a flac noise.flac
python3 measure.py noise.flac
```

依次测试静态背景、动态背景、静态背景加歌词模糊、动态背景加歌词模糊。每组 16 秒，前 4 秒预热，所有组均有逐字和滚动动画。`hz` 为 GPUI 渲染回调频率，`p95` 和 `max` 为回调间隔（毫秒），`slow` 为超过 25 ms 的间隔占比。CPU 以单核为 100%，PSS 来自进程的 `smaps_rollup`。这些数据不代表显示器实际呈现的帧数或完整播放器的资源开销。
设置 → 首页与内容 → 国际化模式：默认关闭。开启后可调整「今日精选、继续收听、为你推荐、我的音乐」的顺序，国内首页的大栏目顺序单独保留。「猜你喜欢」「每日发现」仅在 YouTube Music 返回相应内容时出现。信息流沿用服务端顺序，歌曲、歌单、专辑和歌手可分别隐藏。底部可加载更多或重试。

MateBook `measure.py --client`：`NERI_INTL_CAPTURE=1` 使用模拟数据和 Wayland 鼠标验证专辑隐藏与配置保存；叠加 `NERI_SETTINGS_CAPTURE=1` 截取设置页，或叠加 `NERI_HOME_ONLINE=1 NERI_INTL_MORE=1` 验证在线首页及下一页。
