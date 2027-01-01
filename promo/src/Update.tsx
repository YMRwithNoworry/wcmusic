import {
  AbsoluteFill,
  Easing,
  Img,
  Interactive,
  Sequence,
  Track,
  interpolate,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { Audio } from "@remotion/media";
import type { CSSProperties, ReactNode } from "react";

const navy = "#10182b",
  cream = "#fff6df",
  sun = "#ff9872",
  sea = "#7fe4d7",
  muted = "#adbcd4";
const file = (s: string) => staticFile("update/" + s);
const cover = file("tide.jpg");
const clamp = { extrapolateLeft: "clamp", extrapolateRight: "clamp" } as const;
const ease = { ...clamp, easing: Easing.bezier(0.19, 0.78, 0.21, 1) };
const useClock = () => useCurrentFrame() / useVideoConfig().fps;
const enter = (t: number, start = 0, len = 0.7) =>
  interpolate(t, [start, start + len], [0, 1], ease);
const box = (
  left: number,
  top: number,
  width: number,
  height?: number,
): CSSProperties => ({ position: "absolute", left, top, width, height });
const mono: CSSProperties = {
  fontFamily: "Consolas,monospace",
  letterSpacing: 2,
};
const flex: CSSProperties = { display: "flex", alignItems: "center" };
const between: CSSProperties = { ...flex, justifyContent: "space-between" };
const regular: CSSProperties = { fontFamily: "MiRegular" };
function Rise({
  children,
  delay = 0,
  style,
}: {
  children: ReactNode;
  delay?: number;
  style?: CSSProperties;
}) {
  const t = useClock(),
    k = enter(t, delay);
  return (
    <div
      style={{ ...style, opacity: k, translate: "0 " + (1 - k) * 64 + "px" }}
    >
      {children}
    </div>
  );
}
function Backdrop({ light = false }: { light?: boolean }) {
  const t = useClock();
  return (
    <AbsoluteFill
      style={{
        backgroundColor: light ? "#f8efdb" : navy,
        backgroundImage: light
          ? `radial-gradient(ellipse at ${81 + 6 * Math.cos(t * 0.6)}% 24%,#ffbd92,transparent 49%),radial-gradient(ellipse at 90% 109%,#82d5d3,transparent 52%)`
          : `radial-gradient(ellipse at ${85 + 10 * Math.sin(t * 0.5)}% 105%,#225569,transparent 58%),radial-gradient(ellipse at 90% ${7 + 14 * Math.cos(t * 0.4)}%,#633f51,transparent 56%)`,
      }}
    />
  );
}
function Wipe() {
  const t = useClock(),
    { durationInFrames, fps } = useVideoConfig();
  const s = durationInFrames / fps - t;
  if (s > 0.32) return null;
  return (
    <AbsoluteFill style={{ overflow: "hidden" }}>
      {[sun, cream, navy].map((color, i) => (
        <AbsoluteFill
          key={color}
          style={{
            background: color,
            translate:
              interpolate(s, [0, 0.32 - i * 0.05], [0, 110], clamp) + "% 0",
            borderRadius: "92px 0 0 92px",
          }}
        />
      ))}
    </AbsoluteFill>
  );
}
function Chapter({
  children,
  n,
  tag,
  version,
  light = false,
}: {
  children: ReactNode;
  n: string;
  tag: string;
  version: string;
  light?: boolean;
}) {
  const t = useClock(),
    { durationInFrames, fps } = useVideoConfig();
  const accent = light ? "#93412e" : sea;
  return (
    <AbsoluteFill style={{ color: light ? navy : cream }}>
      <Backdrop light={light} />
      <div style={{ ...box(108, 74, 1704), ...between, fontSize: 30 }}>
        <div style={{ ...flex, gap: 24 }}>
          <span
            style={{
              fontFamily: "Arial",
              fontWeight: 900,
              fontSize: 38,
              letterSpacing: -1.6,
            }}
          >
            WCMusic
          </span>
          <span
            style={{
              width: 1,
              height: 32,
              background: "currentColor",
              opacity: 0.35,
            }}
          />
          <span style={{ color: accent }}>{tag}</span>
        </div>
        <span style={{ ...mono, fontSize: 26 }}>{version}</span>
      </div>
      {children}
      <div style={{ ...box(108, 962, 1704), ...flex, gap: 30 }}>
        <span style={{ ...mono, fontSize: 26, color: accent }}>{n} / 10</span>
        <div
          style={{
            height: 3,
            background: light ? "#14213d26" : "#ffffff26",
            flex: 1,
          }}
        >
          <div
            style={{
              height: 3,
              width: (Number(n) - 1 + (t * fps) / durationInFrames) * 10 + "%",
              background: accent,
            }}
          />
        </div>
        <span style={{ ...mono, fontSize: 23, letterSpacing: 4 }}>
          UPDATE / 1.2.227
        </span>
      </div>
      <Wipe />
    </AbsoluteFill>
  );
}
function Words({
  a,
  b,
  desc,
  color = sun,
  top = 258,
}: {
  a: string;
  b: string;
  desc: string;
  color?: string;
  top?: number;
}) {
  return (
    <div style={{ ...box(112, top, 940), lineHeight: 1.14 }}>
      <Rise>
        <Interactive.Div
          name="主标题"
          style={{ fontSize: 103, letterSpacing: -4 }}
        >
          {a}
        </Interactive.Div>
      </Rise>
      <Rise delay={0.12}>
        <Interactive.Div
          name="强调句"
          style={{ fontSize: 103, letterSpacing: -4, color }}
        >
          {b}
        </Interactive.Div>
      </Rise>
      <Rise
        delay={0.38}
        style={{
          marginTop: 48,
          ...regular,
          fontSize: 42,
          whiteSpace: "pre-line",
          lineHeight: 1.58,
        }}
      >
        {desc}
      </Rise>
    </div>
  );
}
function Hero({ end = false }: { end?: boolean }) {
  const t = useClock(),
    k = enter(t, 0, 1.1);
  return (
    <AbsoluteFill>
      <Backdrop />
      <div
        style={{
          ...box(1040, 155, 770, 770),
          scale: 0.75 + 0.25 * k,
          rotate: (1 - k) * -25 + "deg",
        }}
      >
        <Img
          src={staticFile("disc.webp")}
          style={{ width: "100%", rotate: t * 32 + "deg" }}
        />
        <Img
          src={cover}
          style={{
            ...box(234, 234, 302, 302),
            borderRadius: "50%",
            rotate: t * 32 + "deg",
          }}
        />
        <div
          style={{
            ...box(366, 366, 38, 38),
            background: navy,
            borderRadius: "50%",
          }}
        />
      </div>
      <Rise
        style={{
          ...box(120, 200, 900),
          ...flex,
          gap: 22,
          ...mono,
          fontSize: 34,
          color: sea,
        }}
      >
        <Img
          src={staticFile("project/app-icon.png")}
          style={{ width: 70, height: 70, borderRadius: 16 }}
        />
        {end ? "WINDOWS   +   ANDROID" : "v1.2.213   →   v1.2.227"}
      </Rise>
      <Rise
        delay={0.12}
        style={{
          ...box(110, 312, 1030),
          fontFamily: "Arial",
          fontWeight: 900,
          fontSize: 194,
          letterSpacing: -12,
        }}
      >
        WCMusic
      </Rise>
      <Rise
        delay={0.29}
        style={{ ...box(116, 554, 1020), fontSize: end ? 78 : 97, color: sun }}
      >
        {end ? "更新到 v1.2.227" : "十四个版本的变化"}
      </Rise>
      <Rise
        delay={0.52}
        style={{ ...box(120, 751, 1000), fontSize: end ? 62 : 42, ...regular }}
      >
        {end ? "wcmusic.pages.dev" : "沉浸播放   /   网络曲库   /   多轨音效"}
      </Rise>
      {end ? (
        <AbsoluteFill
          style={{
            background: navy,
            opacity: interpolate(t, [5.53, 6], [0, 1], clamp),
          }}
        />
      ) : (
        <Wipe />
      )}
    </AbsoluteFill>
  );
}
function Lyrics() {
  const t = useClock();
  const lines = [
    "天色还早",
    "沿着海岸慢慢走",
    "一束光落在浪尖",
    "晚潮轻轻拍着岸",
    "远处的灯亮起来",
    "把夜色交给海风",
    "我们再走一段",
  ];
  const position = [2, 4, 6, 8].reduce((v, a) => v + enter(t, a, 0.86), 1);
  return (
    <AbsoluteFill style={{ overflow: "hidden" }}>
      <AbsoluteFill
        style={{
          background: `radial-gradient(ellipse at ${22 + 17 * Math.sin(t * 0.54)}% 22%,#ac7058,transparent 62%),radial-gradient(ellipse at 84% ${55 + 30 * Math.sin(0.55 * t)}%,#366989,transparent 80%),#151627`,
        }}
      />
      <div
        style={{ ...box(820, 92, 980), ...mono, fontSize: 26, color: cream }}
      >
        01 / 10 · v1.2.221 – 223
      </div>
      <Rise style={{ ...box(126, 98, 595) }}>
        <Img
          src={cover}
          style={{
            width: 559,
            borderRadius: 27,
            boxShadow: "0 38px 95px #190e2e66",
          }}
        />
        <div style={{ fontSize: 47, marginTop: 24 }}>晚潮</div>
        <div style={{ fontSize: 29, ...regular, opacity: 0.76 }}>
          WCMusic / 播放演示
        </div>
      </Rise>
      <div
        style={{
          ...box(811, 142, 1060, 641),
          overflow: "hidden",
          maskImage:
            "linear-gradient(transparent,black 19%,black 81%,transparent)",
        }}
      >
        {lines.map((line, i) => {
          const d = i - position,
            progress = interpolate(
              t,
              [(i - 1) * 2 + 0.16, i * 2 - 0.05],
              [0, 100],
              clamp,
            );
          return (
            <div
              key={line}
              style={{
                ...box(10, 260 + d * 134, 1040),
                fontSize: 78,
                color: "#ffffff70",
                opacity: Math.max(0.22, 1 - Math.abs(d) * 0.39),
                scale: 1 - 0.075 * Math.min(2, Math.abs(d)),
                transformOrigin: "left center",
              }}
            >
              <span style={{ position: "relative" }}>
                {line}
                <span
                  style={{
                    position: "absolute",
                    inset: 0,
                    color: "#fff",
                    opacity: Math.max(0, 1 - Math.abs(d)),
                    clipPath: `inset(0 ${100 - progress}% 0 0)`,
                  }}
                >
                  {line}
                </span>
              </span>
            </div>
          );
        })}
      </div>
      <div
        style={{
          ...box(120, 860, 1680),
          borderTop: "2px solid #ffffff55",
          paddingTop: 29,
          ...between,
        }}
      >
        <span style={{ fontSize: 43 }}>AMLL 风格沉浸播放</span>
        <span style={{ fontSize: 37, ...regular }}>
          {t < 5
            ? "背景跟随封面配色，当前歌词逐字点亮"
            : "点歌词跳到那一句，手动滚动后自动恢复跟随"}
        </span>
      </div>
      <Wipe />
    </AbsoluteFill>
  );
}
function Settings() {
  const t = useClock(),
    idx = t < 2 ? 0 : t < 4 ? 1 : t < 6 ? 2 : 3;
  return (
    <Chapter
      n="02"
      tag="播放偏好   /   Windows + Android"
      version="v1.2.216  ·  221 – 223"
    >
      <Words
        a="歌词跟得上"
        b="动效由你调"
        desc={
          "手机歌词按实际行高滚动。\n桌面逐字高亮更平滑，\n音量条加长，桌面歌词按钮回归。"
        }
        top={223}
      />
      <Rise
        delay={0.15}
        style={{
          ...box(1010, 181, 770, 701),
          borderRadius: 38,
          overflow: "hidden",
          background: "#172337",
        }}
      >
        <div
          style={{
            ...box(0, 0, 770, 336),
            background: `radial-gradient(ellipse at ${idx === 3 ? 50 : 40 + 30 * Math.sin(t)}% 104%,#ee966d,transparent 64%),linear-gradient(130deg,#31437d,#277d83)`,
            display: "grid",
            placeItems: "center",
            fontSize: 52,
          }}
        >
          晚潮轻轻拍着岸
        </div>
        <div style={{ ...box(48, 385, 674), fontSize: 35 }}>流体动画质量</div>
        <div style={{ ...box(48, 468, 674), ...between }}>
          {["自动", "高", "省电", "静态"].map((v, i) => (
            <div
              key={v}
              style={{
                background: idx === i ? sea : "#ffffff12",
                color: idx === i ? navy : cream,
                width: 154,
                padding: "17px 0",
                borderRadius: 14,
                fontSize: 34,
                textAlign: "center",
              }}
            >
              {v}
            </div>
          ))}
        </div>
        <div
          style={{ ...box(48, 598, 674), ...between, fontSize: 31, ...regular }}
        >
          动画速度{" "}
          <span style={{ color: sea }}>
            {idx === 3 ? "静态" : idx === 1 ? "1.5 ×" : "1.0 ×"}
          </span>
        </div>
      </Rise>
    </Chapter>
  );
}
function Library() {
  const t = useClock();
  return (
    <Chapter
      n="03"
      tag="网络曲库   /   Windows + Android"
      version="v1.2.221"
      light
    >
      <Words
        a="把网盘接进"
        b="你的曲库"
        color="#a33f28"
        desc={
          "电脑打开侧栏「网络曲库」，\n手机点曲库里的云朵。\n填好地址和账号，测试后保存。"
        }
      />
      <Rise
        style={{
          ...box(1040, 216, 710, 625),
          padding: 55,
          background: cream,
          borderRadius: 34,
          boxShadow: "0 24px 64px #582d2524",
        }}
      >
        <div style={{ fontSize: 51 }}>添加挂载</div>
        <div style={{ ...regular, fontSize: 33, marginTop: 37 }}>
          WebDAV / OpenList / AList
        </div>
        {["https://cloud.example/dav", "音乐目录　 /Music"].map((v, i) => (
          <div
            key={v}
            style={{
              ...mono,
              fontSize: 33,
              borderBottom: "2px solid #26395044",
              padding: "34px 0",
              whiteSpace: "nowrap",
              overflow: "hidden",
              width: enter(t, 1 + i * 1.45, 1.5) * 100 + "%",
            }}
          >
            {v}
          </div>
        ))}
        <div
          style={{
            marginTop: 53,
            background: t >= 5 ? navy : "#a33f28",
            color: cream,
            textAlign: "center",
            fontSize: 35,
            padding: 23,
            borderRadius: 50,
          }}
        >
          {t < 4
            ? "测试连接"
            : t < 5
              ? "连接中…"
              : t < 6.4
                ? "连接成功，保存"
                : "✓　已挂载"}
        </div>
      </Rise>
    </Chapter>
  );
}
function Scan() {
  const t = useClock(),
    p = interpolate(t, [0.7, 4.6], [0, 1], clamp);
  return (
    <Chapter n="04" tag="网络曲库   /   扫描入库" version="v1.2.221">
      <Rise style={{ ...box(110, 207, 800, 647) }}>
        {["晚潮", "纸上的海", "沿岸公路", "蓝色时刻"].map((v, i) => (
          <div
            key={v}
            style={{
              ...between,
              padding: "20px 0",
              borderBottom: "1px solid #ffffff33",
              opacity: p * 4 >= i ? 0.99 : 0.34,
            }}
          >
            <div style={{ ...flex, gap: 27 }}>
              <Img
                src={cover}
                style={{
                  width: 112,
                  borderRadius: 13,
                  filter: `hue-rotate(${i * 63}deg)`,
                }}
              />
              <span style={{ fontSize: 43 }}>{v}</span>
            </div>
            <span style={{ fontSize: 30, color: sea, ...mono }}>
              {p * 4 >= i + 1 ? "已入库" : "FLAC"}
            </span>
          </div>
        ))}
        <div
          style={{
            marginTop: 29,
            width: p * 100 + "%",
            height: 8,
            background: sea,
          }}
        />
      </Rise>
      <div style={{ position: "absolute", left: 905 }}>
        <Words
          a="点开就能听"
          b="也能批量入库"
          desc={
            "扫描会包含子目录，\n再扫时只更新有变化的文件。\n移除挂载，网盘原件仍保留。"
          }
          color={sea}
        />
      </div>
    </Chapter>
  );
}
function Fallback() {
  const t = useClock();
  return (
    <Chapter
      n="05"
      tag="歌曲换源   /   Windows + Android"
      version="v1.2.219 – 220"
      light
    >
      <Words
        a="原平台太慢？"
        b="试试自动换源"
        color="#a33f28"
        desc={
          "双端更新了六个内置音源。\n在「设置 → 播放」打开歌曲换源，\n电脑还能并行匹配备用平台。"
        }
      />
      <Rise
        style={{
          ...box(1070, 235, 680, 620),
          background: navy,
          borderRadius: 42,
          padding: 51,
          color: cream,
        }}
      >
        <div style={{ ...flex, gap: 28, fontSize: 46 }}>
          <Img src={cover} style={{ width: 128, borderRadius: 20 }} />
          晚潮
        </div>
        {["原平台", "备用平台 A", "备用平台 B"].map((name, i) => (
          <div
            key={name}
            style={{
              ...between,
              marginTop: 40,
              fontSize: 35,
              opacity: i === 0 ? 1 : enter(t, 1.5 + i * 0.22),
              color: i === 1 && t > 4 ? sea : cream,
            }}
          >
            {name}
            <span style={{ ...regular, fontSize: 31 }}>
              {i === 0
                ? t < 2
                  ? "连接中…"
                  : "响应较慢"
                : t < 4
                  ? "查找同名歌曲…"
                  : i === 1
                    ? "匹配成功"
                    : "已停止查找"}
            </span>
          </div>
        ))}
        <div style={{ ...flex, marginTop: 51, gap: 6, height: 68 }}>
          {Array.from({ length: 58 }, (_, i) => (
            <div
              key={i}
              style={{
                width: 4,
                borderRadius: 6,
                background: sea,
                height:
                  6 +
                  enter(t, 4) *
                    56 *
                    Math.abs(
                      Math.cos(i * 3.7 + t * 3) * Math.sin(i * 0.27 + t * 2),
                    ),
              }}
            />
          ))}
        </div>
      </Rise>
    </Chapter>
  );
}
function Mixer() {
  const t = useClock();
  const i = Math.min(3, Math.floor(t / 2));
  return (
    <Chapter
      n="06"
      tag="多轨音效   /   Windows + Android"
      version="v1.2.224 – 225"
    >
      <Words
        a="听清人声"
        b="也能突出鼓点"
        desc={
          "人声、鼓组、贝斯、其他伴奏，\n每一路都能调音量和左右位置，\n还可以静音或单独听。"
        }
        top={195}
      />
      <Rise
        delay={0.6}
        style={{
          ...box(112, 765, 940),
          fontSize: 31,
          ...regular,
          color: muted,
        }}
      >
        声部由播放器实时估算，可能会有串音。
      </Rise>
      <Rise
        style={{
          ...box(1100, 150, 517, 775),
          overflow: "hidden",
          borderRadius: 26,
        }}
      >
        <Img
          src={file("mix.png")}
          style={{ ...box(-24, -36, 565), width: 565 }}
        />
        <div
          style={{
            ...box(14, 267 + 106 * (i - 1 + enter(t, 2 * i, 0.42)), 491, 101),
            border: "3px solid " + sea,
            borderRadius: 13,
            opacity: enter(t, 0.6) * (1 - enter(t, 7.9)),
          }}
        />
      </Rise>
    </Chapter>
  );
}
function Effects() {
  const t = useClock();
  return (
    <Chapter n="07" tag="歌曲详情   /   Windows" version="v1.2.227" light>
      <Words
        a="留在播放页"
        b="边听边调"
        color="#a33f28"
        desc={
          "点音量条右侧的调音按钮，\n调整空间音效强度，或切换多轨预设。\n拖动就能试听，关闭面板自动保存。"
        }
        top={233}
      />
      <Rise style={{ ...box(991, 292, 826, 490) }}>
        <Img
          src={file("controls.png")}
          style={{
            width: 826,
            borderRadius: 38,
            boxShadow: "0 28px 48px #2a173937",
          }}
        />
        <div
          style={{
            ...box(624, 209, 98, 98),
            border: "5px solid " + sun,
            borderRadius: 27,
            scale: 1 + 0.08 * Math.sin(t * 5),
            opacity: enter(t, 0.6),
          }}
        />
        <div
          style={{
            ...box(0, 411, 825),
            ...between,
            fontSize: 36,
            opacity: enter(t, 2),
          }}
        >
          {["人声突出", "节奏增强", "舞台感"].map((v, i) => (
            <div
              key={v}
              style={{
                width: 253,
                textAlign: "center",
                borderRadius: 44,
                padding: "16px 0",
                background:
                  t >= 2 + i * 1.6 && t < 3.6 + i * 1.6 ? navy : cream,
                color: t >= 2 + i * 1.6 && t < 3.6 + i * 1.6 ? cream : navy,
              }}
            >
              {v}
            </div>
          ))}
        </div>
      </Rise>
    </Chapter>
  );
}
function Fonts() {
  const t = useClock();
  return (
    <Chapter n="08" tag="字体管理   /   Android" version="v1.2.226">
      <Words
        a="界面用黑体"
        b="歌词用宋体"
        color={sea}
        desc={
          "软件和歌词字体可以分开选。\n用设备字体，导入 TTF、OTF、TTC，\n或在线下载思源黑体、思源宋体。"
        }
        top={194}
      />
      <Rise
        delay={0.65}
        style={{ ...box(117, 756, 950), fontSize: 36, color: sun }}
      >
        悬浮歌词也会用上你选的歌词字体。
      </Rise>
      <Rise
        style={{
          ...box(1174, 145, 392, 798),
          border: "7px solid #080a13",
          borderRadius: 40,
          overflow: "hidden",
          background: "#f2efe7",
          rotate: 2 - 2 * enter(t, 0, 1.3) + "deg",
        }}
      >
        <Img src={file("fonts.png")} style={{ width: "100%" }} />
        <div
          style={{
            ...box(7, t < 5 ? 285 : 709, 364, t < 5 ? 65 : 53),
            borderRadius: 22,
            border: "4px solid #e37947",
            opacity: enter(t, 1),
          }}
        />
      </Rise>
    </Chapter>
  );
}
function Mobile() {
  const t = useClock();
  return (
    <Chapter
      n="09"
      tag="系统播放控制   /   Android"
      version="v1.2.214  ·  216 – 217"
      light
    >
      <Words
        a="切到别的应用"
        b="照样能切歌"
        color="#a33f28"
        desc={
          "接入系统媒体会话后，\n在通知栏就能暂停、继续和切歌，\n也支持一加流体云识别播放状态。"
        }
        top={188}
      />
      <Rise delay={0.7} style={{ ...box(116, 753, 930), fontSize: 34 }}>
        启动时在后台校验音源，减少触控卡顿。
      </Rise>
      <Rise
        style={{
          ...box(1010, 312, 770, 450),
          background: navy,
          color: cream,
          padding: 53,
          borderRadius: 54,
        }}
      >
        <div style={{ ...flex, gap: 34 }}>
          <Img
            src={cover}
            style={{
              width: 161,
              borderRadius: 22,
              filter: t > 4 ? "hue-rotate(96deg)" : "none",
            }}
          />
          <div>
            <div style={{ fontSize: 50 }}>{t > 4 ? "沿岸公路" : "晚潮"}</div>
            <div style={{ fontSize: 30, color: sea, marginTop: 14 }}>
              WCMusic
            </div>
          </div>
        </div>
        <div style={{ marginTop: 45, background: "#ffffff44", height: 7 }}>
          <div
            style={{
              height: 7,
              background: sun,
              width: (t > 4 ? (t - 4) * 2 : 38 + t * 2) + "%",
            }}
          />
        </div>
        <svg viewBox="0 0 660 120" style={{ marginTop: 18 }} fill={cream}>
          <path d="M152 40h7v40h-7z M191 40L159 60L191 80Z" />
          <circle cx="330" cy="60" r="48" fill={sea} />
          <path fill={navy} d="M314 40h11v40h-11z M335 40h11v40h-11z" />
          <circle
            cx="490"
            cy="60"
            r={44 * enter(t, 3.6)}
            opacity={0.4 * (1 - enter(t, 4.1))}
          />
          <path d="M502 40h7v40h-7z M470 40L502 60L470 80Z" />
        </svg>
      </Rise>
    </Chapter>
  );
}
function Support() {
  return (
    <Chapter
      n="10"
      tag="日志与升级   /   Windows + Android"
      version="v1.2.215  ·  218"
    >
      <Words
        a="遇到问题"
        b="更快找到日志"
        desc={
          "电脑端能直接定位运行日志。\n手机端可以分享日志，\n也能从桌面快捷方式导出。"
        }
      />
      <Rise
        style={{
          ...box(1040, 232, 718, 600),
          background: "#10182bc9",
          padding: 54,
          borderRadius: 44,
        }}
      >
        <div style={{ ...mono, fontSize: 29, color: sea }}>ANDROID</div>
        <div style={{ fontSize: 54, marginTop: 13 }}>安装包升级</div>
        {["固定发布证书", "发布前校验签名", "构建号逐版递增"].map((v, i) => (
          <Rise
            key={v}
            delay={0.85 + i * 1.4}
            style={{ ...flex, gap: 34, fontSize: 39, marginTop: 48 }}
          >
            <span style={{ color: sea, fontFamily: "Arial" }}>✓</span>
            {v}
          </Rise>
        ))}
      </Rise>
    </Chapter>
  );
}
export function UpdateFilm() {
  const { fps } = useVideoConfig();
  return (
    <AbsoluteFill
      style={{
        background: navy,
        color: cream,
        fontFamily: "MiBold",
        overflow: "hidden",
      }}
    >
      <Track name="更新介绍">
        <Sequence name="开场" from={0 * fps} durationInFrames={6 * fps}>
          <Hero />
        </Sequence>
        <Sequence name="沉浸播放" from={6 * fps} durationInFrames={10 * fps}>
          <Lyrics />
        </Sequence>
        <Sequence name="歌词偏好" from={16 * fps} durationInFrames={8 * fps}>
          <Settings />
        </Sequence>
        <Sequence name="挂载曲库" from={24 * fps} durationInFrames={8 * fps}>
          <Library />
        </Sequence>
        <Sequence name="扫描入库" from={32 * fps} durationInFrames={8 * fps}>
          <Scan />
        </Sequence>
        <Sequence name="歌曲换源" from={40 * fps} durationInFrames={8 * fps}>
          <Fallback />
        </Sequence>
        <Sequence name="多轨音效" from={48 * fps} durationInFrames={10 * fps}>
          <Mixer />
        </Sequence>
        <Sequence name="详情调音" from={58 * fps} durationInFrames={8 * fps}>
          <Effects />
        </Sequence>
        <Sequence name="字体管理" from={66 * fps} durationInFrames={8 * fps}>
          <Fonts />
        </Sequence>
        <Sequence name="通知栏" from={74 * fps} durationInFrames={8 * fps}>
          <Mobile />
        </Sequence>
        <Sequence name="日志与升级" from={82 * fps} durationInFrames={8 * fps}>
          <Support />
        </Sequence>
        <Sequence name="片尾" from={90 * fps} durationInFrames={6 * fps}>
          <Hero end />
        </Sequence>
      </Track>
      <Track name="原创配乐">
        <Audio src={staticFile("pulse.wav")} loop />
      </Track>
    </AbsoluteFill>
  );
}
