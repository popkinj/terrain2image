// What a camera sees, and the elevation window that covers it. No page, no visible text.

/** Every cell size the two datasets have a level for, finest first, and its dataset. */
export const DETAIL = [
  [30, "glo30"], [60, "glo30"], [90, "glo90"], [120, "glo30"],
  [180, "glo90"], [240, "glo30"], [360, "glo90"],
];

const EARTH_RADIUS = 6371000;

/**
 * The ground a camera sees, as a box in metres east and north of the camera target.
 * Bare ground falling away with the Earth's curve, as the renderer draws it; a picture
 * `aspect` wide for its height; and nothing further than three camera distances from
 * the camera, where haze takes over. `fov` is the horizontal
 * field of view in degrees, as in a scene file.
 */
export function footprint({ heading, pitch, distance, fov = 40, aspect = 16 / 9 }) {
  const [h, p] = [heading, pitch].map((d) => (d * Math.PI) / 180);
  const fwd = [Math.sin(h) * Math.cos(p), Math.cos(h) * Math.cos(p), -Math.sin(p)];
  const eye = fwd.map((f) => -f * distance);
  const right = [Math.cos(h), -Math.sin(h), 0];
  const up = [
    right[1] * fwd[2] - right[2] * fwd[1],
    right[2] * fwd[0] - right[0] * fwd[2],
    right[0] * fwd[1] - right[1] * fwd[0],
  ];
  const t = Math.tan((fov * Math.PI) / 360);
  const far = 3 * distance;
  let [west, east, south, north] = [Infinity, -Infinity, Infinity, -Infinity];
  // The picture's corners and the middles of its top and bottom edges.
  for (const [sx, sy] of [[-t, -t / aspect], [t, -t / aspect], [0, -t / aspect], [-t, t / aspect], [t, t / aspect], [0, t / aspect]]) {
    const d = fwd.map((f, i) => f + right[i] * sx + up[i] * sy);
    const flat = Math.hypot(d[0], d[1]);
    // Where the ray meets the ground, which drops by s * s / 2R at s metres from the
    // camera; or the far limit if it meets it later or never.
    const k = (flat * flat) / EARTH_RADIUS;
    const under = d[2] * d[2] - 2 * k * eye[2];
    const hit = d[2] < 0 && under >= 0 ? (-d[2] - Math.sqrt(under)) / k : Infinity;
    const reach = Math.min(hit, far / flat);
    const [x, y] = [eye[0] + d[0] * reach, eye[1] + d[1] * reach];
    [west, east, south, north] = [Math.min(west, x), Math.max(east, x), Math.min(south, y), Math.max(north, y)];
  }
  return { west, east, south, north };
}

/**
 * The window for a view: the finest cell size whose biggest window (`maxCells` along a
 * side) still covers the footprint with a margin, and where to put it. Returns what
 * web/js/source.js needs: `product`, `cell`, `cells`, and the window's middle as a
 * compass `bearing` and a distance `ahead` from the target; plus `box`, the square it
 * covers in metres east and north of the target, and `covers`, false when even the
 * coarsest cells can't reach. `products` limits the datasets to choose from.
 */
export function windowFor(camera, maxCells = 2048, products = ["glo30", "glo90"], margin = 1.08) {
  const f = footprint(camera);
  const side = Math.max(f.east - f.west, f.north - f.south) * margin;
  const levels = DETAIL.filter(([, p]) => products.includes(p));
  const [cell, product] = levels.find(([c]) => c * maxCells >= side) ?? levels.at(-1);
  const cells = Math.min(maxCells, Math.max(256, Math.ceil(side / cell)));
  const half = (cells * cell) / 2;
  // The camera target must stay well inside the window, even when it can't reach it all.
  const keep = (c) => Math.min(half * 0.9, Math.max(-half * 0.9, c));
  const [cx, cy] = [keep((f.west + f.east) / 2), keep((f.south + f.north) / 2)];
  return {
    product, cell, cells,
    bearing: (Math.atan2(cx, cy) * 180) / Math.PI,
    ahead: Math.hypot(cx, cy),
    box: { west: cx - half, east: cx + half, south: cy - half, north: cy + half },
    covers: cells * cell >= side / margin,
  };
}

/** Whether a window already loaded (its `box` and `cell`) still serves a camera. */
export function stillCovers(loaded, camera, maxCells = 2048, products = undefined) {
  const want = windowFor(camera, maxCells, products);
  if (loaded.cell !== want.cell) return false;
  // One cell of slack: the window is snapped to its grid.
  const s = loaded.cell;
  // A view too wide for any window: the loaded one will do if it is the one to load.
  if (!want.covers) {
    return ["west", "east", "south", "north"].every((e) => Math.abs(loaded.box[e] - want.box[e]) <= s);
  }
  const f = footprint(camera);
  return (
    loaded.box.west - s <= f.west && loaded.box.east + s >= f.east &&
    loaded.box.south - s <= f.south && loaded.box.north + s >= f.north
  );
}
