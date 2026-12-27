import { Composition } from "remotion";
import { Film } from "./Composition";

export const RemotionRoot = () => (
  <Composition
    id="WCMusic"
    component={Film}
    durationInFrames={960}
    fps={30}
    width={1920}
    height={1080}
  />
);
