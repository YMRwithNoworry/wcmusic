# WCMusic 宣传片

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
