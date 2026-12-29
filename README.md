# WCMusic

WCMusic 是面向 Windows 与 Android 的音乐播放器。Windows 桌面端使用 Rust + Ely GPUI Components 原生客户端，Android 使用 Flutter；Rust 核心负责曲库数据、歌单解析和洛雪自定义音源的 QuickJS 初始化校验。

## 网络曲库与沉浸播放

Windows 在侧栏打开「网络曲库」，Android 在「曲库」点云朵按钮。添加挂载时填写名称、服务器地址、用户名、密码和根目录。使用 OpenList 或 AList 时选择对应模式，应用会在服务器地址后补上 `/dav`。建议使用 HTTPS 和只读账户，HTTP 无法保护传输中的登录信息。编辑挂载时请重新填写密码。

- 先测试连接，再保存。浏览目录可直接播放，选择「扫描入库」会递归索引当前目录。再次扫描只更新发生变化的文件。取消扫描保留上次索引。
- 服务器须支持 WebDAV Basic 认证或匿名读取。支持 Range 的服务器可分段传输，其他服务器顺序读取。移除挂载只清理本地数据，不修改服务器文件。
- 「在线补全歌曲信息」默认关闭。开启后，缺少元数据的歌曲会用歌手和歌名查询网易云，播放始终使用挂载文件。
- 在「设置 → 播放」可调整流体背景、动画速度、画质和歌词动效。可选省电或静态背景。点歌词可跳转，手动滚动后会恢复跟随。

## Windows 桌面客户端

Windows 桌面端是原生 Rust + Ely GPUI Components 应用，直接复用 `native/wcmusic_core`，不依赖 Tauri 或 Web 前端工具链。开发构建需要 Rust 1.100.1 或更新版本、Visual Studio 2022 C++ 桌面开发组件和 Windows SDK。

```text
nu build_desktop.nu
```

产物位于 `desktop/src-tauri/target/release/wcmusic-desktop.exe`。桌面程序的发布版本由 `desktop/src-tauri/build.rs` 从根目录 `pubspec.yaml` 读取；发布工作流先递增该版本再构建。Windows 发布同时提供 `wcmusic-windows-x64-setup.exe` 安装包和 `wcmusic-windows-x64-portable.zip` 便携包。安装包会创建开始菜单入口并支持卸载，便携包包含可执行文件、图标和说明文件。

## 桌面歌词

桌面歌词由 Windows Ely GPUI Components 原生客户端绘制，歌词解析与排版计算位于 `desktop/src-tauri/src/lyrics.rs`，窗口保持置顶、无边框和透明，并按 LX Music 的交互实现：

- 无边框透明窗口只画歌词：当前行居中放大，已播放部分逐字填充高亮色，上一行与下一行以更小字号淡出，靠近窗口边缘继续减弱
- 文字描边保证在浅色壁纸上同样清晰，可选上下滚动、缩放或直接切换三种歌词动画
- 默认锁定：锁定时整扇窗口对鼠标穿透，点击会落到下层应用；解锁后可拖动窗口、滚动滚轮调字号，并显示工具条（字号、面板、单行、翻译、卡拉OK、锁定、关闭）
- 解锁状态下右键打开设置面板：对齐、动画、单行、翻译、卡拉OK、描边、描边颜色、背景、置顶、暂停隐藏、歌词偏移、重置位置
- 设置面板与主界面“设置 → 桌面歌词”共用同一份样式，任何一处修改都会立刻同步并写入 `settings.json`
- 托盘菜单新增“桌面歌词”子菜单：开关歌词、锁定解锁、增减字号、窗口回到默认位置

## 当前能力

- 响应式桌面三栏布局与 Android 底部导航
- 本地音频托管导入、持久化曲库、播放、暂停、进度跳转、音量控制与队列
- 顺序播放、列表循环、随机循环、单曲循环四种播放方式，点击图标即可切换
- 播放音质可选标准 128k、高品 320k 与无损 flac，整曲解析时按所选音质请求
- 空间音效：播放栏的「空间音效」按钮开关一套双耳空间化处理——分频拓宽立体声（低频不动、高频拉宽）、对侧耳串扰（头部遮蔽，把声像推出颅腔）、左右交替到达的早期反射（方位感）与约 2 秒衰减的房间混响（距离感）；播放中平滑切换、不重启歌曲，开关状态保存在本机；默认关闭，关闭时是逐样本的精确旁路
- 在线整曲可下载到本地，桌面端自选保存位置，Android 保存到下载目录
- 获取歌曲（解析整曲地址与下载音频）时，列表行、播放栏与侧栏状态行都会显示「获取中」
- 酷我、酷狗、QQ、网易云四个独立搜索渠道，搜索结果通过洛雪音源解析整曲
- 选定音源后，按搜索时选择的音乐平台调用该音源解析，平台不匹配时明确提示
- 可在音源页指定已加载音源用于整曲解析，也可恢复自动选择全部音源
- 随机最近新曲，以及热门歌单的本地收藏与应用内播放
- 「此刻」里直接浏览酷我、酷狗、QQ 与网易云的热门歌单，可收藏、可点开查看曲目并直接播放（收藏写入 `settings.json`）
- 在线请求在代理不可用时自动回退直连，媒体播放失败后直连重试
- Windows 系统托盘、关闭后后台播放，以及右键托盘显式退出
- Windows 桌面歌词与 Android 可拖动悬浮窗歌词，随播放进度逐行同步
- 桌面歌词模仿 LX Music：透明置顶歌词窗口、上下句淡出、逐字填充的卡拉OK高亮、文字描边与切换动画
- 桌面歌词可锁定鼠标穿透，解锁后显示工具条与设置面板，滚轮直接调字号，支持单行模式、翻译、对齐、颜色、描边、背景与歌词偏移
- 逐行翻译：网易云、QQ 音乐自带翻译时直接使用；酷我、酷狗等不提供翻译的平台会自动调用在线翻译（微软 → 谷歌 → MyMemory）补全，中文歌词与空行自动跳过
- 设置页按 LX Music 分成左侧分类与右侧面板：歌词字体从已安装字体列表中挑选（每行用自身字体预览），歌词颜色用取色器选择（SV 色板 + 色相条 + 透明度条 + rgba/hex 输入与重置），改动实时同步到桌面歌词并写盘
- 侧边栏品牌位、窗口与任务栏使用同一份应用图标
- 软件内问题反馈表单，与发布页一致通过邮件送达开发者
- M3U/M3U8 和常见洛雪备份结构导入
- 洛雪自定义源脚本导入、QuickJS `inited` 协议校验、持久化与删除
- 内置六个音源，支持在「设置 → 播放」中切换「歌曲换源」，原平台无法播放时自动查找其他平台的同名歌曲
- 深浅主题、有机封面、共享元素转场与 reduced-motion 设置入口
- 歌曲封面只在播放栏与歌曲详情页出现：列表不再渲染封面，也只在真正开始播放时下载一份（歌单封面不受影响）
- Windows 桌面客户端直接链接共享 Rust 核心；Android arm64 Rust `.so` 供 Flutter 音源运行时使用

音源脚本是第三方代码。WCMusic 的 Rust 运行时限制为 32 MB 内存，并提供 `globalThis.lx` 宿主接口；脚本初始化与整曲解析阶段的宿主请求由内置网络客户端转发，单次请求 15 秒超时。无法通过 QuickJS 完整执行的脚本仍会导入并补齐平台能力，播放解析失败时会明确回退。当前版本不会自动下载或更新脚本。导入结果保存在系统应用数据目录的 `sources.json` 中。

## 工具链

- Flutter 3.44.8 / Dart 3.12.2（Android）
- Rust 1.100.1（Windows Ely GPUI 桌面端）
- GraalVM JDK 25（本地默认 Java 工具链）
- OpenJDK 21（Android 打包的 `JdkImageTransform`）
- Android SDK 36、Build Tools 36、NDK 28.2
- Windows Visual Studio 2022 Desktop development with C++、Windows SDK、CMake

```nu
$env.FLUTTER_STORAGE_BASE_URL = "https://storage.flutter-io.cn"
$env.PUB_HOSTED_URL = "https://pub.flutter-io.cn"
$env.JAVA_HOME = "D:/MC/jdk/graalvm-25.2.4+7.1"
$env.ANDROID_HOME = "D:/tools/android-sdk"

flutter analyze
flutter test
cargo test --manifest-path native/wcmusic_core/Cargo.toml
nu build_desktop.nu

# Android arm64 首次构建需安装 cargo-ndk 与 Rust target。
cargo install cargo-ndk --locked
rustup target add aarch64-linux-android

# GraalVM 的 java.base 依赖 JVMCI，无法链接 Android 的合成 JDK 镜像；
# Android 打包阶段需要切换到标准 OpenJDK 21。
$env.JAVA_HOME = "D:/MC/jdk/jdk-21.0.2"
flutter build apk --release --target-platform android-arm64
```

Windows 桌面端本地构建可执行文件为 `desktop/src-tauri/target/release/wcmusic-desktop.exe`，使用 `nu build_desktop.nu` 构建。GitHub Actions 会用 Inno Setup 生成安装包，并同时生成包含多个文件的便携 ZIP。脚本默认使用 Rust 1.100.1，可通过 `WCMUSIC_CARGO_TOOLCHAIN` 覆盖；构建版本由 `build.rs` 从根目录 `pubspec.yaml` 读取。

自动发布由 [Release 工作流](.github/workflows/release.yml) 完成：普通分支推送 → 递增 `pubspec.yaml` 版本并锁定源码提交 → Windows 原生 GPUI / Android Flutter 构建 → GitHub Release → 同步官网版本、下载链接与日志 → 部署 https://wcmusic.pages.dev/。机器人写回的提交带 `[skip ci]`，避免重复构建。发布任务要求 Windows 和 Android 均构建成功；任一失败都不会发布，也不会回退到旧 APK。

仓库 Settings → Secrets and variables → Actions 需要以下配置：

| 类型 | 名称 | 内容 |
| --- | --- | --- |
| Secret | `CLOUDFLARE_API_TOKEN` | 限定目标账号、具备 `Account / Cloudflare Pages / Edit` 权限的 API Token |
| Secret | `ANDROID_RELEASE_KEYSTORE_BASE64` | 固定的 Android 发布密钥库 `release.p12` 的 Base64 内容，别名为 `wcmusic` |
| Secret | `ANDROID_RELEASE_PASSWORD` | PKCS12 密钥库与私钥共用的密码 |
| Variable | `CLOUDFLARE_ACCOUNT_ID` | Cloudflare 账号 ID |
| Variable | `CLOUDFLARE_PAGES_PROJECT` | `wcmusic` |

GitHub 发布使用内置 `GITHUB_TOKEN`，无需另配 GitHub Token。手动运行工作流可选择 `patch`、`minor`、`major` 或 `none`；`none` 用于重新发布当前版本。部署失败后可在 Actions 里选择“Re-run failed jobs”，无需重新构建应用。

Android 正式版从 v1.2.218 开始使用固定证书。请加密备份用户主目录下的 `.android/wcmusic-release/`，其中包含 `release.p12` 和 `password`。本地正式构建使用这两个文件，换机器时应恢复原文件。CI 在签名后校验证书 SHA-256，校验失败会中止发布。开发调试可用 `flutter run`。

## 目录

```text
lib/data/       平台服务与 Repository 实现
lib/domain/     领域模型和 Repository 接口
lib/ui/         主题、ViewModel、功能页面和组件
desktop/src-tauri/ 原生 Ely GPUI Windows 客户端
native/         Rust 曲库、SQLite、歌单和音源运行时
```
