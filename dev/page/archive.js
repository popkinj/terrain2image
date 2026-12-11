// For the pixel check only (the page itself has no such download): the picture on the
// page as a zip of scene, ramps and elevation that the command line draws again.
// check.mjs imports this into the page from the dev server's /dev/ mount.
import { sceneFor } from "/js/scenes.js";
import { geotiff, zip } from "./export.js";

export function sceneArchive(shown) {
  const scene = sceneFor(shown.scene, {
    dem: "elevation.tif", picture: "picture.png", land: "land.txt", sea: "sea.txt",
    width: shown.width, height: shown.height, spp: shown.spp,
  });
  const stage = shown.scene.stage === "haze" ? "" : ` --stage ${shown.scene.stage}`;
  return zip([
    { name: "scene.toml", data: `# ${shown.scene.name}, from the terrain2image playground.\n# Draw it again with: terrain2image scene.toml${stage}\n${scene}` },
    { name: "land.txt", data: shown.colours.land },
    { name: "sea.txt", data: shown.colours.sea },
    { name: "elevation.tif", data: geotiff(shown.window) },
  ]);
}
