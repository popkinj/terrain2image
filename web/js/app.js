// The playground page: controls in, picture out. The words it shows are in index.html,
// scenes.js and the `SAY` table below.

import init, { Source } from "../pkg/terrain2image.js";
import { createPool } from "./pool.js";
import { loadMask, loadWindow } from "./source.js";
import { stillCovers, windowFor } from "./view.js";
import { LOOK, PLACES, STAGES, START, sceneFor, stretchRamp } from "./scenes.js";

const SAY = {
  starting: "Starting the renderer",
  fetching: (done, total) => `Fetching elevation: ${done} of ${total} pieces`,
  building: "Building the terrain",
  drawing: (w, h, spp) => `Drawing ${w} × ${h} at ${spp} ${spp === 1 ? "sample" : "samples"} a pixel`,
  drawn: (w, h, spp, s) => `${w} × ${h} at ${spp} ${spp === 1 ? "sample" : "samples"} a pixel, drawn in ${s} s`,
  tooWide: "This view is wider than the elevation that can be loaded, so its edges are cut off.",
  noData: "Couldn't fetch the elevation data. Check the connection and try again.",
  failed: (why) => `Couldn't draw this view: ${why}`,
  noWasm: "This browser can't run the renderer, so the picture above is one made earlier.",
  copied: "Link copied",
  notCopied: "Couldn't copy the link; it is in the address bar.",
  compass: ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"],
};

const $ = (id) => document.getElementById(id);
const cores = navigator.hardwareConcurrency || 4;
// Phones and small tablets: less memory, so smaller windows and fewer workers.
const small = (navigator.deviceMemory ?? 8) <= 4 || matchMedia("(max-width: 760px)").matches;
const MAX_CELLS = small ? 1024 : 2048;
const WORKERS = Math.min(small ? 4 : 8, cores);
const SEA = -500;
const SIZE = [1280, 720, 4]; // width, height, samples a pixel

// ---- the view: everything the picture depends on, and what the link carries ----

const view = { stage: "haze" };
const startPlace = PLACES.find((p) => p.id === START);

/** Whether `v` is the view the still in index.html shows, so it needs no drawing. */
function isStill(v) {
  return v.place === START && v.stage === "haze" &&
    ["heading", "pitch", "distance", "date", "time"].every((k) => v[k] === startPlace[k]);
}

function usePlace(p) {
  Object.assign(view, {
    place: p.id, name: p.name, lon: p.lon, lat: p.lat, tz: p.tz,
    heading: p.heading, pitch: p.pitch, distance: p.distance, date: p.date, time: p.time,
  });
}

const clamp = (x, lo, hi, or) => (Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : or);

function readLink() {
  const q = new URLSearchParams(location.hash.slice(1));
  const at = (q.get("at") ?? "").split(",").map(Number);
  const preset = PLACES.find((p) => p.id === q.get("place"));
  if (preset || view.place === undefined) usePlace(preset ?? startPlace);
  if (!preset && at.length === 2 && Math.abs(at[0]) <= 180 && at[1] >= -80 && at[1] <= 84) {
    const [lon, lat] = at;
    const deg = (v, pos, neg) => `${Math.abs(v).toFixed(2)}° ${v < 0 ? neg : pos}`;
    Object.assign(view, {
      place: null, lon, lat, tz: null,
      name: `${deg(lat, "N", "S")}, ${deg(lon, "E", "W")}`,
    });
  }
  view.heading = clamp(parseFloat(q.get("heading")), 0, 359, view.heading);
  view.pitch = clamp(parseFloat(q.get("pitch")), 10, 80, view.pitch);
  view.distance = clamp(parseFloat(q.get("distance")), 8000, 500000, view.distance);
  if (/^\d{4}-\d\d-\d\d$/.test(q.get("date") ?? "")) view.date = q.get("date");
  if (/^([01]\d|2[0-3]):[0-5]\d$/.test(q.get("time") ?? "")) view.time = q.get("time");
  if (STAGES.some(([s]) => s === q.get("stage"))) view.stage = q.get("stage");
}

function writeLink() {
  const q = new URLSearchParams();
  if (view.place) q.set("place", view.place);
  else q.set("at", `${view.lon},${view.lat}`);
  for (const k of ["heading", "pitch", "distance", "date", "time", "stage"]) q.set(k, view[k]);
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
      view.stage = $("stage").value;
    }
    writeLink();
    // Nothing is drawn until asked for, so several things can be changed first.
    setState("stale");
  });
  $("controls").addEventListener("submit", () => state === "stale" && draw());
  $("redraw").addEventListener("click", () => draw());
  $("save-png").addEventListener("click", savePicture);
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
    // A link typed in while the renderer starts, or while it works, is not taken up.
    if (state === "busy" || !pool) return;
    readLink();
    showControls();
    draw();
  });
}

// ---- status ----

/**
 * "ready": the picture is the view the controls show. "stale": a control has changed,
 * the picture is blurred and is one big button that draws. "busy": working, the picture
 * blurred under the spinner and its progress line, and the controls switched off.
 */
let state = "busy";
function setState(to) {
  state = to;
  $("plate-wrap").dataset.state = to;
  $("redraw").hidden = to !== "stale";
  $("working").hidden = to !== "busy";
  if (to !== "busy") progress("");
  for (const f of $("controls").querySelectorAll("fieldset")) f.disabled = to === "busy";
  $("save-png").disabled = to !== "ready";
  $("copy-link").disabled = to === "busy";
  document.documentElement.dataset.state = to === "busy" ? "busy" : "idle";
}
/** The line under the picture: what was drawn, or what went wrong. */
const say = (text) => ($("status").textContent = text);
/** The line under the spinner. */
const progress = (text) => ($("progress").textContent = text);

// ---- elevation ----

let pool = null;
const masks = new Map();
const ramps = new Map();
/** The window in the pool: where it is, its grid and elevations, and its highest ground. */
let loaded = null;
let fetching = null;

async function text(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return r.text();
}

/** A promise kept under `key` in `cache`, but not if it fails, so the next try asks again. */
function keep(cache, key, make) {
  if (!cache.has(key)) {
    const p = make();
    cache.set(key, p);
    p.catch(() => cache.delete(key));
  }
  return cache.get(key);
}
const mask = (n) => keep(masks, n, () => loadMask(`data/cop${n}-tiles.bin`));

/**
 * Whether the finer dataset has every tile of this window that the coarser one has. It
 * lacks a few tiles of land (around Armenia and Azerbaijan), which would draw as sea.
 */
async function fineIsWhole(v, w) {
  const [m30, m90] = await Promise.all([mask("30"), mask("90")]);
  const has = (m, bit) => (m[bit >> 3] >> (bit & 7)) & 1;
  const s = new Source("glo30", v.lon, v.lat, w.bearing, w.ahead, w.cells, w.cell);
  try {
    for (let i = 0; i < s.tileCount; i++) {
      const [, ns, lat, ew, lon] = s.tileKey(i).match(/_([NS])(\d+)_00_([EW])(\d+)_00_DEM/);
      const bit = ((ns === "S" ? -lat : +lat) + 90) * 360 + (ew === "W" ? -lon : +lon) + 180;
      if (has(m90, bit) && !has(m30, bit)) return false;
    }
    return true;
  } finally {
    s.free();
  }
}

/** Make the pool's window the one view `v` needs. False if another draw took over meanwhile. */
async function ensureWindow(v, mine) {
  const key = `${v.lon},${v.lat}`;
  // Whatever an earlier draw was fetching is no longer wanted.
  fetching?.abort();
  fetching = null;
  if (loaded?.key === key && stillCovers(loaded, v, MAX_CELLS, loaded.products)) return true;
  const abort = (fetching = new AbortController());
  progress(SAY.fetching(0, "…"));
  let products = ["glo30", "glo90"];
  let w = windowFor(v, MAX_CELLS, products);
  if (w.product === "glo30" && !(await fineIsWhole(v, w))) {
    products = ["glo90"];
    w = windowFor(v, MAX_CELLS, products);
  }
  if (mine !== run) return false;
  const win = await loadWindow(Source, {
    product: w.product, lon: v.lon, lat: v.lat, heading: w.bearing, ahead: w.ahead,
    cells: w.cells, cell: w.cell, sea: SEA, mask: await mask(w.product === "glo30" ? "30" : "90"),
    signal: abort.signal,
    onProgress: ({ done, total }) => mine === run && progress(SAY.fetching(done, total)),
  });
  if (mine !== run || abort.signal.aborted) return false;
  let top = 0;
  for (const z of win.elevations) if (z > top) top = z;
  progress(SAY.building);
  pool.setDem({ ...win, nodata: null });
  loaded = { ...win, key, box: w.box, product: w.product, products, top, covers: w.covers };
  return true;
}

/** The look's ramps as text; the land ramp spread out when the ground is higher than it goes. */
async function rampsFor(top) {
  const get = (file) => keep(ramps, file, () => text(`ramps/${file}`));
  const [land, sea] = await Promise.all([get(LOOK.land), get(LOOK.sea)]);
  return { land: stretchRamp(land, Math.ceil(top / 100) * 100), sea };
}

// ---- drawing ----

const canvas = $("plate");
const ctx = canvas.getContext("2d");
let run = 0;
/** What the canvas holds once a pass has finished: the view, colours and window it was drawn
 * from (dev/page/archive.js turns these into files for the command line). */
let shown = null;
let previous = null;

async function pass(v, win, scene, colours, [width, height, spp]) {
  const r = await pool.render({
    scene, ...colours, width, height, spp, stage: v.stage,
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
    shown = { width, height, spp, scene: v, window: win, colours, ms: r.ms };
  }
  return r;
}

async function draw() {
  if (!pool) return;
  const mine = ++run;
  // This draw's own copy of the view: the controls may move on while it works.
  const v = { ...view };
  let ok = false;
  setState("busy");
  say("");
  try {
    if (!(await ensureWindow(v, mine))) return;
    const win = loaded;
    const scene = sceneFor(v);
    const colours = await rampsFor(win.top);
    if (mine !== run) return;
    progress(SAY.drawing(...SIZE));
    const r = await pass(v, win, scene, colours, SIZE);
    if (r.cancelled || mine !== run) return;
    const done = SAY.drawn(...SIZE, (r.ms / 1000).toFixed(1));
    say(win.covers ? done : `${done}. ${SAY.tooWide}`);
    ok = true;
    document.documentElement.dataset.drawn = `${mine}`;
  } catch (e) {
    if (e.name === "AbortError" || mine !== run) return;
    console.error(e);
    say(e instanceof TypeError || /HTTP \d+/.test(e.message) ? SAY.noData : SAY.failed(e.message));
    document.documentElement.dataset.drawn = "error";
  } finally {
    // After a failure the picture stays a button, to try again.
    if (mine === run) setState(ok ? "ready" : "stale");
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
  else {
    // Nothing drawn yet: the picture on show is the still.
    const still = $("still");
    if (!still.naturalWidth) return;
    const c = document.createElement("canvas");
    [c.width, c.height] = [still.naturalWidth, still.naturalHeight];
    c.getContext("2d").drawImage(still, 0, 0);
    c.toBlob((b) => download(b, `terrain2image-${START}.png`), "image/png");
  }
}

// ---- start ----

async function start() {
  wireControls();
  readLink();
  showControls();
  // The still is the starting view, so opening the page with no link, or a link to that
  // view, draws nothing. A link to any other view is drawn as soon as the renderer starts:
  // whoever shared it meant it to be seen.
  const still = isStill(view);
  setState(still ? "ready" : "busy");
  if (!still) progress(SAY.starting);
  try {
    if (typeof WebAssembly !== "object" || typeof Worker !== "function") throw new Error("no WebAssembly");
    await init();
    pool = await createPool({ bindings: "pkg/terrain2image.js", workers: WORKERS });
  } catch (e) {
    console.error(e);
    setState("ready");
    say(SAY.noWasm);
    $("where").textContent = startPlace.name;
    return;
  }
  $("controls").hidden = false;
  $("actions").hidden = false;
  writeLink();
  if (!still) draw();
}

// For checks driven from outside the page (dev/page/).
globalThis.terrain2image = { shown: () => shown, loaded: () => loaded, draw: () => draw() };

start();
