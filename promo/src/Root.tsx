import { UpdateFilm } from "./Update";
import { Composition } from "remotion";
import { Film } from "./Composition";

export const RemotionRoot = () => (
  <>
    <Composition
      id="WCMusic-Update-227"
      component={UpdateFilm}
      durationInFrames={5760}
      fps={60}
      width={1920}
      height={1080}
    />
    <Composition
      id="WCMusic"
      component={Film}
      durationInFrames={960}
      fps={30}
      width={1920}
      height={1080}
    />
  </>
);
