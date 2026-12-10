// Files a view can be saved as: the elevation window as a GeoTIFF the command line
// reads, and a zip to hold it with its scene. No page, no visible text.

/**
 * An uncompressed float32 GeoTIFF of a window: `cols` x `rows` elevations, row 0 north,
 * square cells of `cell` metres, `east`/`north` the centre of cell (0, 0), in the
 * projected CRS `epsg`.
 */
export function geotiff({ elevations, cols, rows, cell, east, north, epsg }) {
  const rowsPerStrip = 16;
  const strips = Math.ceil(rows / rowsPerStrip);
  const tags = 14;
  const ifd = 8;
  let at = ifd + 2 + tags * 12 + 4;
  const place = (bytes) => { const o = at; at += bytes; return o; };
  const offsetsAt = place(strips * 4);
  const countsAt = place(strips * 4);
  const scaleAt = place(24);
  const tieAt = place(48);
  const keysAt = place(16 * 2);
  const dataAt = place(cols * rows * 4);
  const buf = new ArrayBuffer(at);
  const v = new DataView(buf);
  v.setUint16(0, 0x4949, true); // "II": little-endian
  v.setUint16(2, 42, true);
  v.setUint32(4, ifd, true);
  v.setUint16(ifd, tags, true);
  let e = ifd + 2;
  const tag = (id, type, count, value) => {
    v.setUint16(e, id, true);
    v.setUint16(e + 2, type, true);
    v.setUint32(e + 4, count, true);
    if (type === 3 && count === 1) v.setUint16(e + 8, value, true);
    else v.setUint32(e + 8, value, true);
    e += 12;
  };
  const [SHORT, LONG, DOUBLE] = [3, 4, 12];
  tag(256, LONG, 1, cols); // ImageWidth
  tag(257, LONG, 1, rows); // ImageLength
  tag(258, SHORT, 1, 32); // BitsPerSample
  tag(259, SHORT, 1, 1); // Compression: none
  tag(262, SHORT, 1, 1); // Photometric: black is zero
  tag(273, LONG, strips, strips === 1 ? dataAt : offsetsAt); // StripOffsets
  tag(277, SHORT, 1, 1); // SamplesPerPixel
  tag(278, LONG, 1, rowsPerStrip); // RowsPerStrip
  tag(279, LONG, strips, strips === 1 ? cols * rows * 4 : countsAt); // StripByteCounts
  tag(284, SHORT, 1, 1); // PlanarConfiguration
  tag(339, SHORT, 1, 3); // SampleFormat: IEEE float
  tag(33550, DOUBLE, 3, scaleAt); // ModelPixelScale
  tag(33922, DOUBLE, 6, tieAt); // ModelTiepoint
  tag(34735, SHORT, 16, keysAt); // GeoKeyDirectory
  v.setUint32(e, 0, true); // no next directory
  for (let s = 0; s < strips; s++) {
    const r0 = s * rowsPerStrip;
    v.setUint32(offsetsAt + s * 4, dataAt + r0 * cols * 4, true);
    v.setUint32(countsAt + s * 4, (Math.min(rows, r0 + rowsPerStrip) - r0) * cols * 4, true);
  }
  [cell, cell, 0].forEach((x, i) => v.setFloat64(scaleAt + i * 8, x, true));
  // Raster (0, 0), the north-west corner of the north-west cell, is here on the ground.
  [0, 0, 0, east - cell / 2, north + cell / 2, 0].forEach((x, i) => v.setFloat64(tieAt + i * 8, x, true));
  // Projected CRS, pixels are areas, the CRS by its EPSG code.
  [1, 1, 0, 3, 1024, 0, 1, 1, 1025, 0, 1, 1, 3072, 0, 1, epsg].forEach((x, i) => v.setUint16(keysAt + i * 2, x, true));
  const little = new Uint8Array(new Uint16Array([1]).buffer)[0] === 1;
  if (little) new Uint8Array(buf, dataAt).set(new Uint8Array(elevations.buffer, elevations.byteOffset, cols * rows * 4));
  else elevations.forEach((z, i) => v.setFloat32(dataAt + i * 4, z, true));
  return new Uint8Array(buf);
}

let crcTable = null;
function crc32(bytes) {
  crcTable ??= Uint32Array.from({ length: 256 }, (_, n) => {
    for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
    return n >>> 0;
  });
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) c = crcTable[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

/** A zip of `files` ([{ name, data: Uint8Array | string }]), stored without compression. */
export function zip(files, when = new Date()) {
  const enc = new TextEncoder();
  const time = (when.getHours() << 11) | (when.getMinutes() << 5) | (when.getSeconds() >> 1);
  const date = ((when.getFullYear() - 1980) << 9) | ((when.getMonth() + 1) << 5) | when.getDate();
  const parts = [];
  const central = [];
  let offset = 0;
  for (const f of files) {
    const name = enc.encode(f.name);
    const data = typeof f.data === "string" ? enc.encode(f.data) : f.data;
    const crc = crc32(data);
    const head = (sig, extra) => {
      const h = new DataView(new ArrayBuffer(extra ? 46 : 30));
      let p = 0;
      const u16 = (x) => { h.setUint16(p, x, true); p += 2; };
      const u32 = (x) => { h.setUint32(p, x, true); p += 4; };
      u32(sig);
      if (extra) u16(20); // version made by
      u16(20); u16(0x0800); u16(0); u16(time); u16(date); // needs 2.0, UTF-8 names, stored
      u32(crc); u32(data.length); u32(data.length); u16(name.length); u16(0);
      if (extra) { u16(0); u16(0); u16(0); u32(0); u32(offset); }
      return new Uint8Array(h.buffer);
    };
    parts.push(head(0x04034b50, false), name, data);
    central.push(head(0x02014b50, true), name);
    offset += 30 + name.length + data.length;
  }
  const size = central.reduce((n, c) => n + c.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, files.length, true);
  end.setUint16(10, files.length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  return new Blob([...parts, ...central, new Uint8Array(end.buffer)], { type: "application/zip" });
}
