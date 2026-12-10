// The playground page: controls in, picture out. The words it shows are in index.html,
// scenes.js and the `SAY` table below.

import init, { Source } from "../pkg/terrain2image.js";
import { createPool } from "./pool.js";
import { loadMask, loadWindow } from "./source.js";
import { stillCovers, windowFor } from "./view.js";
import { ELEVATION_NOTICE, LOOKS, PLACES, STAGES, sceneFor, solarZone, stretchRamp } from "./scenes.js";
import { geotiff, zip } from "./export.js";

const SAY = {
  starting: "Starting the renderer",
  fetching: (done, total) => `Fetching elevation: ${done} of ${total} pieces`,
  building: "Building the terrain",
  preview: "Drawing a preview",
  drawing: (w, h, spp) => `Drawing ${w} × ${h} at ${spp} ${spp === 1 ? "sample" : "samples"} a pixel`,
  drawn: (w, h, spp, s) => `${w} × ${h} at ${spp} ${spp === 1 ? "sample" : "samples"} a pixel, drawn in ${s} s`,
  tooWide: "This view is wider than the elevation that can be loaded, so its edges are cut off.",
  noData: "Couldn't fetch the elevation data. Check the connection and try again.",
  failed: (why) => `Couldn't draw this view: ${why}`,
  noWasm: "This browser can't run the renderer, so the picture above is one made earlier.",
  copied: "Link copied",
  notCopied: "Couldn't copy the link; it is in the address bar.",
  packing: "Packing the scene and elevation",
  compass: ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"],
};

const $ = (id) => document.getElementById(id);
const cores = navigator.hardwareConcurrency || 4;
// Phones and small tablets: less memory, so smaller windows and fewer workers.
const small = (navigator.deviceMemory ?? 8) <= 4 || matchMedia("(max-width: 760px)").matches;
const MAX_CELLS = small ? 1024 : 2048;
const WORKERS = Math.min(small ? 4 : 8, cores);
const SEA = -500;
const SIZES = { preview: [640, 360, 1], refine: [1280, 720, 4], full: [1600, 900, 16] };

// ---- the view: everything the picture depends on, and what the link carries ----

const defaultLook = matchMedia("(prefers-color-scheme: light)").matches ? "paper" : "night";
const view = { look: defaultLook, stage: "haze" };

function usePlace(p) {
  Object.assign(view, {
    place: p.id, name: p.name, lon: p.lon, lat: p.lat, zone: p.zone,
    heading: p.heading, pitch: p.pitch, distance: p.distance, date: p.date, time: p.time,
  });
}

const clamp = (x, lo, hi, or) => (Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : or);

function readLink() {
  const q = new URLSearchParams(location.hash.slice(1));
  const at = (q.get("at") ?? "").split(",").map(Number);
  const preset = PLACES.find((p) => p.id === q.get("place"));
  if (preset || view.place === undefined) usePlace(preset ?? PLACES[0]);
  if (!preset && at.length === 2 && Math.abs(at[0]) <= 180 && at[1] >= -80 && at[1] <= 84) {
    const [lon, lat] = at;
    const deg = (v, pos, neg) => `${Math.abs(v).toFixed(2)}° ${v < 0 ? neg : pos}`;
    Object.assign(view, {
      place: null, lon, lat, zone: solarZone(lon),
      name: `${deg(lat, "N", "S")}, ${deg(lon, "E", "W")}`,
    });
  }
  view.heading = clamp(parseFloat(q.get("heading")), 0, 359, view.heading);
  view.pitch = clamp(parseFloat(q.get("pitch")), 10, 80, view.pitch);
  view.distance = clamp(parseFloat(q.get("distance")), 8000, 500000, view.distance);
  if (/^\d{4}-\d\d-\d\d$/.test(q.get("date") ?? "")) view.date = q.get("date");
  if (/^([01]\d|2[0-3]):[0-5]\d$/.test(q.get("time") ?? "")) view.time = q.get("time");
  if (q.get("look") in LOOKS) view.look = q.get("look");
  if (STAGES.some(([s]) => s === q.get("stage"))) view.stage = q.get("stage");
}

function writeLink() {
  const q = new URLSearchParams();
  if (view.place) q.set("place", view.place);
  else q.set("at", `${view.lon},${view.lat}`);
  for (const k of ["heading", "pitch", "distance", "date", "time", "look", "stage"]) q.set(k, view[k]);
  history.replaceState(null, "", `#${q.toString().replaceAll("%3A", ":").replaceAll("%2C", ",")}`);
}

// ---- controls ----

const minutes = (hhmm) => +hhmm.slice(0, 2) * 60 + +hhmm.slice(3);
const hhmm = (m) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
// The distance slider is even steps of a ratio, 8 km to 500 km, rounded to two figures.
const [NEAR, FAR] = [8000, 500000];
const toDistance = (v) => {
  const d = NEAR * (FAR / NEAR) ** (v / 100);
  const unit = 10 ** (Math.floor(Math.log10(d)) - 1);
  return Math.round(d / unit) * unit;
};
const fromDistance = (d) => Math.round((100 * Math.log(d / NEAR)) / Math.log(FAR / NEAR));

function showControls() {
  const place = $("place");
  place.replaceChildren(...PLACES.map((p) => new Option(p.name, p.id)));
  if (!view.place) place.add(new Option(view.name, ""), 0);
  place.value = view.place ?? "";
  $("date").value = view.date;
  $("time").value = minutes(view.time);
  $("heading").value = view.heading;
  $("pitch").value = view.pitch;
  $("distance").value = fromDistance(view.distance);
  $("look").value = view.look;
  $("stage").value = view.stage;
  showOutputs();
}

function showOutputs() {
  $("time-out").textContent = hhmm(+$("time").value);
  const h = +$("heading").value;
  $("heading-out").textContent = `${h}° (${SAY.compass[Math.round(h / 45) % 8]})`;
  $("pitch-out").textContent = `${$("pitch").value}°`;
  $("distance-out").textContent = `${Math.round(toDistance(+$("distance").value) / 1000)} km`;
  $("where").textContent = view.name;
}

function wireControls() {
  $("look").replaceChildren(...Object.entries(LOOKS).map(([k, l]) => new Option(l.name, k)));
  $("stage").replaceChildren(...STAGES.map(([k, name]) => new Option(name, k)));
  $("controls").addEventListener("submit", (e) => e.preventDefault());
  $("controls").addEventListener("input", showOutputs);
  $("controls").addEventListener("change", (e) => {
    if (e.target.id === "place") {
      const p = PLACES.find((p) => p.id === e.target.value);
      if (!p) return;
      usePlace(p);
      showControls();
    } else {
      if ($("date").value) view.date = $("date").value;
      view.time = hhmm(+$("time").value);
      view.heading = +$("heading").value;
      view.pitch = +$("pitch").value;
      // Keep a distance that came from a link unless the slider really moved.
      if (fromDistance(view.distance) !== +$("distance").value) view.distance = toDistance(+$("distance").value);
      view.look = $("look").value;
      view.stage = $("stage").value;
    }
    writeLink();
    draw();
  });
  $("full").addEventListener("click", () => draw("full"));
  $("save-png").addEventListener("click", savePicture);
  $("save-scene").addEventListener("click", saveScene);
  $("copy-link").addEventListener("click", async () => {
    writeLink();
    try {
      await navigator.clipboard.writeText(location.href);
      say(SAY.copied);
    } catch {
      say(SAY.notCopied);
    }
  });
  addEventListener("hashchange", () => {
    readLink();
    showControls();
    draw();
  });
}

// ---- status ----

let busyCount = 0;
function busy(on) {
  busyCount += on ? 1 : -1;
  $("status-wrap").classList.toggle("busy", busyCount > 0);
  document.documentElement.dataset.state = busyCount > 0 ? "busy" : "idle";
}
const say = (text) => ($("status").textContent = text);

// ---- elevation ----

let pool = null;
const masks = {};
const ramps = new Map();
/** The window in the pool: where it is, its grid and elevations, and its highest ground. */
let loaded = null;
let fetching = null;

async function text(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return r.text();
}

async function ensureWindow() {
  const key = `${view.lon},${view.lat}`;
  if (loaded?.key === key && stillCovers(loaded, view, MAX_CELLS)) return;
  fetching?.abort();
  const abort = (fetching = new AbortController());
  const w = windowFor(view, MAX_CELLS);
  const n = w.product === "glo30" ? "30" : "90";
  masks[n] ??= loadMask(`data/cop${n}-tiles.bin`);
  say(SAY.fetching(0, "…"));
  const win = await loadWindow(Source, {
    product: w.product, lon: view.lon, lat: view.lat, heading: w.bearing, ahead: w.ahead,
    cells: w.cells, cell: w.cell, sea: SEA, mask: await masks[n], signal: abort.signal,
    onProgress: ({ done, total }) => say(SAY.fetching(done, total)),
  });
  abort.signal.throwIfAborted();
  let top = 0;
  for (const z of win.elevations) if (z > top) top = z;
  say(SAY.building);
  pool.setDem({ ...win, nodata: null });
  loaded = { ...win, key, box: w.box, product: w.product, top, covers: w.covers };
}

/** The look's ramps as text; the land ramp spread out when the ground is higher than it goes. */
async function rampsFor(look) {
  const get = (file) => {
    if (!ramps.has(file)) ramps.set(file, text(`ramps/${file}`));
    return ramps.get(file);
  };
  const [land, sea] = await Promise.all([get(LOOKS[look].land), get(LOOKS[look].sea)]);
  return { land: stretchRamp(land, Math.ceil(loaded.top / 100) * 100), sea };
}

// ---- drawing ----

const canvas = $("plate");
const ctx = canvas.getContext("2d");
let run = 0;
/** What the canvas holds once a pass has finished: enough to save the same picture's scene. */
let shown = null;
let previous = null;

async function pass(scene, colours, [width, height, spp]) {
  const r = await pool.render({
    scene, ...colours, width, height, spp, stage: view.stage,
    onBand: (b) => {
      if (canvas.width !== width || canvas.height !== height) {
        [canvas.width, canvas.height] = [width, height];
        // Start a finer pass from the last picture scaled up, so it never goes blank.
        if (previous) ctx.drawImage(previous, 0, 0, width, height);
      }
      ctx.putImageData(new ImageData(b.rgba, b.width), 0, b.y0);
      if (canvas.hidden) {
        canvas.hidden = false;
        $("still").closest("picture").hidden = true;
      }
    },
  });
  if (!r.cancelled) {
    previous = await createImageBitmap(canvas);
    shown = { width, height, spp, scene: { ...view }, colours, ms: r.ms };
  }
  return r;
}

async function draw(quality = "refine") {
  const mine = ++run;
  busy(true);
  try {
    await ensureWindow();
    if (mine !== run) return;
    const scene = sceneFor(view);
    const colours = await rampsFor(view.look);
    if (quality === "refine") {
      say(SAY.preview);
      if ((await pass(scene, colours, SIZES.preview)).cancelled || mine !== run) return;
    }
    const size = SIZES[quality];
    say(SAY.drawing(...size));
    const r = await pass(scene, colours, size);
    if (r.cancelled || mine !== run) return;
    const done = SAY.drawn(...size, (r.ms / 1000).toFixed(1));
    say(loaded.covers ? done : `${done}. ${SAY.tooWide}`);
    document.documentElement.dataset.drawn = `${mine}`;
  } catch (e) {
    if (e.name === "AbortError" || mine !== run) return;
    console.error(e);
    say(e instanceof TypeError || /HTTP \d+/.test(e.message) ? SAY.noData : SAY.failed(e.message));
    document.documentElement.dataset.drawn = "error";
  } finally {
    busy(false);
  }
}

// ---- saving ----

function download(blob, name) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60000);
}
const fileStem = () => `terrain2image-${shown.scene.place ?? "view"}`;

function savePicture() {
  if (shown) canvas.toBlob((b) => download(b, `${fileStem()}.png`), "image/png");
}

/** The picture on the page as files the command line turns back into the same picture. */
function sceneArchive() {
  const scene = sceneFor(shown.scene, {
    dem: "elevation.tif", picture: "picture.png", land: "land.txt", sea: "sea.txt",
    width: shown.width, height: shown.height, spp: shown.spp,
  });
  const stage = shown.scene.stage === "haze" ? "" : ` --stage ${shown.scene.stage}`;
  return zip([
    { name: "scene.toml", data: `# ${shown.scene.name}, from the terrain2image playground.\n# Draw it again with: terrain2image scene.toml${stage}\n${scene}` },
    { name: "land.txt", data: shown.colours.land },
    { name: "sea.txt", data: shown.colours.sea },
    { name: "elevation.tif", data: geotiff(loaded) },
    { name: "NOTICE.txt", data: ELEVATION_NOTICE },
  ]);
}

async function saveScene() {
  if (!shown) return;
  busy(true);
  say(SAY.packing);
  await new Promise((r) => setTimeout(r, 30)); // let the status show before the work
  try {
    download(sceneArchive(), `${fileStem()}.zip`);
    say("");
  } finally {
    busy(false);
  }
}

// ---- start ----

async function start() {
  wireControls();
  readLink();
  showControls();
  busy(true);
  say(SAY.starting);
  try {
    if (typeof WebAssembly !== "object" || typeof Worker !== "function") throw new Error("no WebAssembly");
    await init();
    pool = await createPool({ bindings: "pkg/terrain2image.js", workers: WORKERS });
  } catch (e) {
    console.error(e);
    say(SAY.noWasm);
    busy(false);
    return;
  }
  $("controls").hidden = false;
  $("actions").hidden = false;
  writeLink();
  busy(false);
  draw();
}

// For checks driven from outside the page (dev/page/).
globalThis.terrain2image = { view, sceneArchive, shown: () => shown, loaded: () => loaded };

start();
