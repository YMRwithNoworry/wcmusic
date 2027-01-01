# WCMusic 视频工程

## [v1.2.214 至 v1.2.227 更新介绍](./WCMusic-Update-1.2.227.mp4)

上支宣传片制作时的版本为 v1.2.213。本片介绍此后 14 个版本的更新，时长 96 秒，1920 × 1080，60 fps。支持 MP4 章节的播放器可以按下表跳转。

| 起点 | 内容 | 相关版本 |
| --- | --- | --- |
| 00:00 | 开场 | v1.2.213 → v1.2.227 |
| 00:06 | 沉浸播放、逐字高亮与歌词跳转 | 221–223 |
| 00:16 | 歌词跟随、桌面歌词按钮与流体背景 | 216、221–223 |
| 00:24 | 挂载 WebDAV、OpenList、AList | 221 |
| 00:32 | 网络曲库扫描与增量更新 | 221 |
| 00:40 | 内置音源与备用平台匹配 | 219–220 |
| 00:48 | Windows 和 Android 四路混音 | 224–225 |
| 00:58 | Windows 歌曲详情页调音 | 227 |
| 01:06 | Android 界面和歌词字体 | 226 |
| 01:14 | Android 后台校验与媒体控制 | 214、216–217 |
| 01:22 | 运行日志、签名与构建号 | 215、218 |
| 01:30 | 官网与版本号 | 227 |

[Update.tsx](./src/Update.tsx) 包含镜头、文案和动画。[素材目录](./public/update/) 包含《晚潮》原创封面、Windows 调音面板和播放控件截图、Android 字体页截图。示例歌词为原创，播放、挂载、换源与通知等操作用动画示意。配乐沿用项目原创的 `public/pulse.wav`，循环三次，无旁白。

在仓库的 `promo` 目录安装并启动 Studio，选择 `WCMusic-Update-227` 合成。

```sh
npm ci
npm run dev
```

导出时先渲染，再用支持 ffmetadata 的完整 FFmpeg 写入[章节](./update.ffmeta)。修改镜头时长时，同步调整章节时间。最后一条命令会在当前目录生成带章节的文件。

```sh
npm run lint
npx remotion render WCMusic-Update-227 out/WCMusic-Update-1.2.227.mp4 --codec=h264 --crf=18 --concurrency=5
ffmpeg -i out/WCMusic-Update-1.2.227.mp4 -i update.ffmeta -map 0:v:0 -map 0:a:0 -map_metadata 1 -map_chapters 1 -c copy -movflags +faststart WCMusic-Update-1.2.227.mp4
```

## 上支宣传片

32 秒，1920 × 1080，30 fps。打开 [WCMusic.mp4](./WCMusic.mp4) 即可播放。

在仓库的 `promo` 目录运行以下命令。安装时 `prepare.mjs` 会从上级项目复制 MiSans、应用图标和官网截图。

```sh
npm ci
npm run dev
```

在 Studio 打开 WCMusic 合成。每 4 秒一个镜头，时间线可调整场景和文案。唱片旋转、声场线条、示意波形和歌单卡片由 [Composition.tsx](./src/Composition.tsx) 逐帧生成。原创配乐为 `public/pulse.wav`，速度 120 BPM。

桌面画面采用官网 v1.2.46 截图，手机画面采用官网示意图。音质、声场、逐字歌词和导入过程用动画展示。示例歌词为宣传片原创。

```sh
npm run lint
npm run render
```

渲染结果写入 `out/WCMusic.mp4`。确认后可用该文件更新本目录中的成片。
