// The playground's places and looks, and the scene file for a view.
// The names here are shown on the page.

/**
 * Places: the camera target, a starting camera (heading and pitch in degrees, distance
 * in metres), and a date and clock time to start at, with the place's UTC offset then.
 */
export const PLACES = [
  { id: "vancouver-island", name: "Vancouver Island", lon: -125.4, lat: 49.6, heading: 222, pitch: 50, distance: 260000, date: "2026-08-28", time: "10:00", zone: "-07:00" },
  { id: "strathcona", name: "Strathcona, Vancouver Island", lon: -125.6, lat: 49.65, heading: 200, pitch: 30, distance: 60000, date: "2026-07-15", time: "13:00", zone: "-07:00" },
  { id: "rainier", name: "Mount Rainier", lon: -121.76, lat: 46.85, heading: 160, pitch: 28, distance: 45000, date: "2026-07-15", time: "13:00", zone: "-07:00" },
  { id: "grand-canyon", name: "Grand Canyon", lon: -112.1, lat: 36.1, heading: 20, pitch: 32, distance: 50000, date: "2026-10-15", time: "15:30", zone: "-07:00" },
  { id: "valais", name: "Valais Alps", lon: 7.75, lat: 46.0, heading: 180, pitch: 30, distance: 70000, date: "2026-07-15", time: "13:00", zone: "+02:00" },
  { id: "lofoten", name: "Lofoten", lon: 14.2, lat: 68.2, heading: 250, pitch: 30, distance: 90000, date: "2026-07-15", time: "13:00", zone: "+02:00" },
  { id: "fuji", name: "Mount Fuji", lon: 138.73, lat: 35.36, heading: 300, pitch: 25, distance: 50000, date: "2026-11-01", time: "09:00", zone: "+09:00" },
  { id: "aconcagua", name: "Aconcagua", lon: -70.01, lat: -32.65, heading: 250, pitch: 28, distance: 60000, date: "2026-01-15", time: "13:00", zone: "-03:00" },
];

/**
 * Looks: the colour ramps and the light. `land` and `sea` name files under ramps/;
 * `scene` is the rest of the scene file, after the camera and the sun's time.
 */
export const LOOKS = {
  night: {
    name: "Night",
    land: "land-night.txt", sea: "sea-night.txt",
    exposure: 1.2,
    sun: 'color = "#ffe2b8"\nintensity = 2.2\n',
    scene: `
[sky]
zenith = "#2c4a68"
horizon = "#5a7186"
intensity = 0.65
`,
    water: "#163a58",
    haze: 'color = "#22384a"\n',
  },
  paper: {
    name: "Sand paper",
    land: "land-paper.txt", sea: "sea-paper.txt",
    exposure: 1.0, sun: "", scene: "", water: "#1d4a6a", haze: "",
  },
  day: {
    name: "Daylight",
    land: "land.txt", sea: "sea.txt",
    exposure: 1.0, sun: "", scene: "", water: "#0d3557", haze: "",
  },
};

export const STAGES = [
  ["colour", "Elevation colours only"],
  ["sun", "Add sunlight"],
  ["shadows", "Add shadows"],
  ["sky", "Add light from the sky"],
  ["water", "Add water"],
  ["haze", "Add haze: the whole picture"],
];

/** The UTC offset to use for a place with no known one: the nearest whole hour of solar time. */
export function solarZone(lon) {
  const h = Math.round(lon / 15);
  return `${h < 0 ? "-" : "+"}${String(Math.abs(h)).padStart(2, "0")}:00`;
}

/**
 * The scene file for a view: TOML the renderer takes, in the browser and on the command
 * line alike. `files` (for a saved scene) names the DEM, the picture and the ramp files
 * beside it, and fixes the picture's size and samples.
 */
export function sceneFor(view, files) {
  const look = LOOKS[view.look];
  const out = files
    ? `path = "${files.picture}"\nwidth = ${files.width}\nheight = ${files.height}\nspp = ${files.spp}\n`
    : "";
  return `${files ? `dem = "${files.dem}"\n` : ""}exaggeration = 1.5

[camera]
target = { lon = ${view.lon}, lat = ${view.lat} }
heading = ${view.heading}
pitch = ${view.pitch}
distance = ${view.distance}
fov = 40

[output]
${out}exposure = ${look.exposure.toFixed(1)}

[sun]
time = ${view.date}T${view.time}:00${view.zone}
${look.sun}${look.scene}${files ? `\n[ramps]\nland = "${files.land}"\nsea = "${files.sea}"\n` : ""}
[water]
isobaths = 0
color = "${look.water}"
clarity = [1, 2, 3]   # murky: the elevation data has no sea floor, so the sea is one colour

[haze]
distance = ${Math.round(Math.max(100000, view.distance * 1.5))}
${look.haze}`;
}

/**
 * A land ramp for ground higher than the ramp was drawn for. The stops above `from`
 * metres are spread out so the last one sits at `top`; lower ground keeps its colours.
 * Returns the text unchanged when the ground isn't that high.
 */
export function stretchRamp(text, top, from = 650) {
  const stops = text.split("\n").map((l) => l.trim().split(/\s+/)).filter((p) => p.length >= 4 && !isNaN(+p[0]));
  const last = Math.max(...stops.map((p) => +p[0]));
  if (!(top > last) || !(last > from)) return text;
  const k = (top - from) / (last - from);
  return stops
    .map(([z, ...rgb]) => [+z > from ? Math.round(from + (+z - from) * k) : z, ...rgb].join(" "))
    .join("\n") + "\n";
}

/** The notice that goes with elevation saved from the page: the data licence asks for it. */
export const ELEVATION_NOTICE = `elevation.tif was produced using Copernicus WorldDEM-30 or WorldDEM-90
© DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under
COPERNICUS by the European Union and ESA; all rights reserved.

The organisations in charge of the Copernicus programme by law or by delegation do
not incur any liability for any use of the Copernicus WorldDEM-30 or WorldDEM-90.

It is a cut-out of the Copernicus DEM, resampled to a metre grid, with the sea given
an invented depth. Anyone you pass it to is bound by the same notice.
`;
