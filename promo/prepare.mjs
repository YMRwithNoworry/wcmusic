import { copyFileSync, mkdirSync } from "node:fs";
import { basename } from "node:path";

mkdirSync("public/project", { recursive: true });
for (const asset of [
  "assets/fonts/MiSans-Bold.ttf",
  "assets/fonts/MiSans-Regular.ttf",
  "site/assets/wcmusic-desktop-v1.2.46.png",
  "site/assets/wcmusic-mobile.png",
  "site/assets/app-icon.png",
]) {
  copyFileSync("../" + asset, "public/project/" + basename(asset));
}
