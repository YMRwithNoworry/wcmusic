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
import { loadFont } from "@remotion/fonts";
import type { CSSProperties, ReactNode } from "react";

const asset = (file: string) => staticFile("project/" + file);
await Promise.all(
  ["Regular", "Bold"].map((weight) =>
    loadFont({
      family: "Mi" + weight,
      url: asset("MiSans-" + weight + ".ttf"),
    }),
  ),
);

const ink = "#090b17",
  acid = "#dbff54",
  lilac = "#b2afff";
const clamp = { extrapolateLeft: "clamp", extrapolateRight: "clamp" } as const;
const ease = { ...clamp, easing: Easing.bezier(0.18, 0.85, 0.2, 1) };
const center: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
};
const big: CSSProperties = {
  fontFamily: "Arial",
  fontWeight: 900,
  letterSpacing: "-.067em",
};
const desktop = asset("wcmusic-desktop-v1.2.46.png");

function CopyInner({
  children,
  style,
  delay = 0,
}: {
  children: ReactNode;
  style: CSSProperties;
  delay?: number;
}) {
  const f = useCurrentFrame();
  return (
    <div
      style={{
        position: "absolute",
        whiteSpace: "pre",
        lineHeight: 1.17,
        ...style,
        opacity: interpolate(f, [delay, delay + 9], [0, 1], clamp),
        translate: interpolate(
          f,
          [delay, delay + 20],
          ["0px 75px", "0px 0px"],
          ease,
        ),
      }}
    >
      {children}
    </div>
  );
}
const Copy = Interactive.create({
  Component: CopyInner,
  layout: "none",
  schema: {
    ...Interactive.textSchema,
    ...Interactive.childrenSchema,
    delay: {
      type: "number",
      default: 0,
      description: "入场延迟（帧）",
      hiddenFromList: false,
    },
  },
});

function Disc({
  size,
  x,
  y,
  speed = 1,
}: {
  size: number;
  x: number;
  y: number;
  speed?: number;
}) {
  const f = useCurrentFrame();
  return (
    <div
      style={{
        position: "absolute",
        left: x - size / 2,
        top: y - size / 2,
        width: size,
        height: size,
        scale: 1 + 0.016 * Math.exp(-(f % 15) / 4),
        rotate: f * speed + "deg",
      }}
    >
      <Img src={staticFile("disc.webp")} style={{ width: "100%" }} />
      <div
        style={{
          position: "absolute",
          inset: "35%",
          borderRadius: "50%",
          background: acid,
          ...center,
        }}
      >
        <div
          style={{
            width: "42%",
            height: "42%",
            background: ink,
            borderRadius: "50%",
            border: "4px solid white",
          }}
        />
      </div>
    </div>
  );
}

function Brand() {
  return (
    <div
      style={{
        position: "absolute",
        left: 108,
        top: 76,
        display: "flex",
        alignItems: "center",
        gap: 20,
        ...big,
        fontSize: 47,
      }}
    >
      <Img
        src={asset("app-icon.png")}
        style={{ width: 70, borderRadius: 20 }}
      />
      WCMusic
    </div>
  );
}

function Intro() {
  const f = useCurrentFrame();
  return (
    <AbsoluteFill
      style={{
        background:
          "radial-gradient(circle at 82% 54%,#5252cc,transparent 62%)",
      }}
    >
      <div
        style={{
          translate: interpolate(
            f,
            [0, 30, 118],
            ["-410px 0px", "0px 0px", "-55px 0px"],
            ease,
          ),
          scale: interpolate(f, [0, 32], [2.3, 1], ease),
          transformOrigin: "1500px 540px",
        }}
      >
        <Disc size={1240} x={1760} y={540} speed={1.55} />
      </div>
      <Copy name="片名" style={{ left: 112, top: 258, fontSize: 210, ...big }}>
        WCMusic
      </Copy>
      <Copy
        name="开场"
        delay={13}
        style={{ left: 120, top: 520, fontSize: 109, color: acid }}
      >
        按下播放，
      </Copy>
      <Copy
        name="开场下句"
        delay={27}
        style={{ left: 120, top: 663, fontSize: 109 }}
      >
        让心跳追上鼓点。
      </Copy>
    </AbsoluteFill>
  );
}

function Discover() {
  const f = useCurrentFrame();
  return (
    <AbsoluteFill style={{ background: lilac, color: ink }}>
      <Brand />
      <Copy name="发现" style={{ left: 108, top: 307, fontSize: 113 }}>
        四个平台，{"\n"}随你切换。
      </Copy>
      <Copy
        name="平台"
        delay={10}
        style={{
          left: 114,
          top: 649,
          fontFamily: "MiRegular",
          fontSize: 45,
          lineHeight: 1.6,
        }}
      >
        {"酷我音乐    酷狗音乐\nQQ 音乐    网易云音乐"}
      </Copy>
      <div
        style={{
          position: "absolute",
          top: 134,
          left: 796,
          rotate: "-4deg",
          translate: interpolate(
            f,
            [0, 22, 119],
            ["520px 0px", "0px 0px", "-70px 0px"],
            ease,
          ),
        }}
      >
        <Img
          src={desktop}
          style={{
            width: 1330,
            borderRadius: 28,
            boxShadow: "0 60px 110px #18134b88",
          }}
        />
      </div>
    </AbsoluteFill>
  );
}

function Quality() {
  const f = useCurrentFrame();
  const cursor = interpolate(f, [0, 119], [0, 1920]);
  return (
    <AbsoluteFill>
      <Brand />
      <Copy
        name="音质"
        style={{ top: 223, width: "100%", textAlign: "center", fontSize: 118 }}
      >
        边听，边提升音质。
      </Copy>
      <Copy
        name="音频引擎"
        delay={8}
        style={{
          top: 406,
          width: "100%",
          textAlign: "center",
          fontFamily: "MiRegular",
          fontSize: 47,
          color: lilac,
        }}
      >
        Windows 桌面端 · 后台预读解码 · 更高音质就绪后平滑切换
      </Copy>
      <div style={{ position: "absolute", top: 695 }}>
        {Array.from({ length: 160 }, (_, i) => {
          const height =
            28 +
            Math.abs(
              Math.sin(i * 0.11 + f * 0.024) * Math.cos(i * 0.39) * 205,
            ) +
            60 * Math.sin(i * 8) ** 2;
          return (
            <div
              key={i}
              style={{
                position: "absolute",
                left: i * 12,
                top: -height / 2,
                width: 7,
                height,
                borderRadius: 6,
                background: i * 12 < cursor ? acid : "#585584",
              }}
            />
          );
        })}
        <div
          style={{
            position: "absolute",
            left: cursor,
            width: 4,
            top: -180,
            height: 360,
            background: "white",
            boxShadow: "0 0 20px white",
          }}
        />
      </div>
      <Copy
        name="音质选项"
        delay={14}
        style={{
          top: 911,
          width: "100%",
          fontSize: 44,
          textAlign: "center",
          wordSpacing: 105,
          color: acid,
        }}
      >
        128k 320k FLAC
      </Copy>
    </AbsoluteFill>
  );
}

function Space() {
  const f = useCurrentFrame();
  return (
    <AbsoluteFill
      style={{
        background:
          "radial-gradient(ellipse at center,#5350d4 0%,#211d55 40%,#070817 79%)",
      }}
    >
      {Array.from({ length: 24 }, (_, i) => {
        const a = (i + f / 5) % 24;
        return (
          <div
            key={i}
            style={{
              position: "absolute",
              inset: "22% 19%",
              border: "3px solid " + (i % 4 === 0 ? acid : lilac),
              borderRadius: "50%",
              opacity: Math.sin((Math.PI * a) / 24) * 0.79,
              scale: 0.24 + a * 0.078,
              rotate: a * 6 + f * 0.7 + "deg",
            }}
          />
        );
      })}
      <div
        style={{
          position: "absolute",
          inset: 0,
          background:
            "radial-gradient(ellipse closest-side,#090b17 24%,transparent 86%)",
        }}
      />
      <Copy
        name="空间"
        style={{
          top: 377,
          width: "100%",
          textAlign: "center",
          fontSize: 156,
          color: acid,
        }}
      >
        空间音效
      </Copy>
      <Copy
        name="强度"
        delay={10}
        style={{ top: 602, width: "100%", textAlign: "center", fontSize: 55 }}
      >
        调大空间强度，让声场向两侧展开
      </Copy>
    </AbsoluteFill>
  );
}

function Lyrics() {
  const f = useCurrentFrame();
  return (
    <AbsoluteFill
      style={{ background: "linear-gradient(115deg,#191b38,#090916)" }}
    >
      <div style={{ opacity: 0.48, filter: "blur(10px)" }}>
        <Disc x={1710} y={710} size={1330} />
      </div>
      <Brand />
      <Copy
        name="歌词功能"
        style={{ top: 224, left: 113, fontSize: 54, color: lilac }}
      >
        桌面歌词 / 逐字高亮与逐行翻译
      </Copy>
      <div
        style={{
          position: "absolute",
          top: 361,
          left: 111,
          fontSize: 55,
          color: "#ffffff66",
        }}
      >
        The city fades to blue
      </div>
      <Interactive.Div
        name="原创歌词"
        style={{
          position: "absolute",
          left: 106,
          top: 458,
          fontSize: 121,
          ...big,
          letterSpacing: "-.045em",
          color: "transparent",
          backgroundImage:
            "linear-gradient(90deg," + acid + " 50%, #ffffff80 50%)",
          backgroundSize: "200% 100%",
          backgroundClip: "text",
          backgroundPosition: interpolate(
            f,
            [6, 26, 44, 60, 86, 99],
            ["100% 0%", "84% 0%", "69% 0%", "50% 0%", "22% 0%", "0% 0%"],
            clamp,
          ),
        }}
      >
        We race the morning light
      </Interactive.Div>
      <Copy name="译文" delay={7} style={{ left: 114, top: 629, fontSize: 65 }}>
        我们和晨光赛跑
      </Copy>
      <div
        style={{
          position: "absolute",
          top: 795,
          left: 111,
          fontSize: 55,
          color: "#ffffff66",
        }}
      >
        One more mile with you
      </div>
    </AbsoluteFill>
  );
}

function Library() {
  const f = useCurrentFrame();
  return (
    <AbsoluteFill style={{ background: acid, color: ink }}>
      <Disc x={400} y={590} size={968} speed={-0.65} />
      {["M3U8", "M3U", "洛雪备份"].map((label, i) => (
        <div
          key={label}
          style={{
            position: "absolute",
            left: 260,
            top: 400,
            width: 530,
            height: 310,
            background: [ink, lilac, "#fffdf2"][i],
            color: i === 0 ? "white" : ink,
            rotate: i * 14 - 17 + "deg",
            translate: interpolate(
              f,
              [i * 6, i * 6 + 26, 119],
              [
                "0px 810px",
                "0px " + (240 - i * 191) + "px",
                "0px " + (275 - i * 226) + "px",
              ],
              ease,
            ),
            borderRadius: 28,
            boxShadow: "0 28px 50px #0004",
            padding: 41,
            fontSize: 71,
            display: "flex",
            alignItems: "flex-end",
            justifyContent: "space-between",
          }}
        >
          {label}
          <span>↗</span>
        </div>
      ))}
      <Copy name="歌单" style={{ left: 977, top: 282, fontSize: 119 }}>
        换个播放器，{"\n"}歌单跟着走。
      </Copy>
      <Copy
        name="导入"
        delay={12}
        style={{
          left: 982,
          top: 640,
          fontSize: 49,
          lineHeight: 1.6,
          fontFamily: "MiRegular",
        }}
      >
        导入洛雪备份或本地歌单{"\n"}也能添加洛雪自定义音源
      </Copy>
    </AbsoluteFill>
  );
}

function Devices() {
  const f = useCurrentFrame();
  return (
    <AbsoluteFill
      style={{
        background:
          "radial-gradient(ellipse at 50% 85%,#635dc8,transparent 70%)",
      }}
    >
      <Copy
        name="双端"
        style={{ top: 78, fontSize: 102, width: "100%", textAlign: "center" }}
      >
        Rust + Ely GPUI
      </Copy>
      <Copy
        name="平台技术"
        delay={6}
        style={{
          top: 232,
          fontSize: 43,
          color: acid,
          width: "100%",
          textAlign: "center",
        }}
      >
        Windows 原生桌面端，另有 Flutter 打造的 Android 版
      </Copy>
      <Img
        src={desktop}
        style={{
          position: "absolute",
          width: 1062,
          left: 295,
          top: 339,
          borderRadius: 22,
          boxShadow: "0 32px 92px #0008",
          translate: interpolate(
            f,
            [0, 20, 119],
            ["0px 660px", "0px 0px", "-32px 0px"],
            ease,
          ),
        }}
      />
      <Img
        src={asset("wcmusic-mobile.png")}
        style={{
          position: "absolute",
          width: 314,
          left: 1310,
          top: 356,
          border: "11px solid #10111b",
          borderRadius: 50,
          boxShadow: "0 25px 75px #0008",
          translate: interpolate(
            f,
            [6, 29, 119],
            ["0px 720px", "0px 0px", "32px 0px"],
            ease,
          ),
        }}
      />
    </AbsoluteFill>
  );
}

function Outro() {
  const f = useCurrentFrame();
  return (
    <AbsoluteFill style={{ ...center, flexDirection: "column" }}>
      <div
        style={{
          opacity: 0.66,
          scale: interpolate(f, [0, 33, 119], [0.45, 1, 1.06], ease),
        }}
      >
        <Disc x={0} y={0} size={2350} speed={0.28} />
      </div>
      <div
        style={{
          position: "absolute",
          width: 1450,
          height: 1450,
          borderRadius: "50%",
          background: ink,
          boxShadow: "0 0 110px #000",
        }}
      />
      <Img
        src={asset("app-icon.png")}
        style={{ position: "absolute", top: 211, width: 180, borderRadius: 46 }}
      />
      <Copy
        name="品牌"
        style={{
          top: 416,
          width: "100%",
          textAlign: "center",
          fontSize: 189,
          ...big,
        }}
      >
        WCMusic
      </Copy>
      <Copy
        name="下载"
        delay={10}
        style={{
          top: 686,
          width: "100%",
          textAlign: "center",
          fontSize: 61,
          color: acid,
        }}
      >
        wcmusic.pages.dev
      </Copy>
      <Copy
        name="系统"
        delay={16}
        style={{
          top: 803,
          width: "100%",
          textAlign: "center",
          fontSize: 39,
          fontFamily: "MiRegular",
        }}
      >
        Windows / Android
      </Copy>
    </AbsoluteFill>
  );
}

export function Film() {
  const { fps } = useVideoConfig();
  return (
    <AbsoluteFill
      style={{
        background: ink,
        color: "white",
        fontFamily: "MiBold",
        overflow: "hidden",
      }}
    >
      <Track name="画面">
        <Sequence name="开场" durationInFrames={4 * fps}>
          <Intro />
        </Sequence>
        <Sequence name="发现音乐" from={4 * fps} durationInFrames={4 * fps}>
          <Discover />
        </Sequence>
        <Sequence name="音质切换" from={8 * fps} durationInFrames={4 * fps}>
          <Quality />
        </Sequence>
        <Sequence name="空间音效" from={12 * fps} durationInFrames={4 * fps}>
          <Space />
        </Sequence>
        <Sequence name="桌面歌词" from={16 * fps} durationInFrames={4 * fps}>
          <Lyrics />
        </Sequence>
        <Sequence name="歌单迁移" from={20 * fps} durationInFrames={4 * fps}>
          <Library />
        </Sequence>
        <Sequence name="双端" from={24 * fps} durationInFrames={4 * fps}>
          <Devices />
        </Sequence>
        <Sequence name="片尾" from={28 * fps} durationInFrames={4 * fps}>
          <Outro />
        </Sequence>
      </Track>
      <Track name="原创音乐">
        <Audio src={staticFile("pulse.wav")} />
      </Track>
    </AbsoluteFill>
  );
}
