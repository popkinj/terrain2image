//! Cut a UTM window from Copernicus DEM tiles kept in a folder: the native twin of what
//! the browser does with range requests, for checking it against GDAL (dev/cop/).
//!
//!     cargo run --release --example cop_window -- PRODUCT LON LAT HEADING AHEAD CELLS CELL CACHE OUT [SEA] [MASK]
//!
//! PRODUCT is glo90 or glo30. CACHE holds tiles under their own file names. Writes
//! OUT.f32 and OUT.json as tools/make-window.py does. SEA is the elevation given to sea
//! cells ("none" leaves them at 0). Without MASK (a tile mask from
//! tools/make-tile-mask.py), a tile missing from CACHE is an error; with it, a tile the
//! mask doesn't list is sea.
//!
//!     … cop_window -- level PRODUCT FACTOR TILE.tif OUT.f32
//!
//! decodes one whole level of a tile, to compare with gdal_translate.

use anyhow::{Context, Result, bail};
use std::{fs, path::Path, time::Instant};
use terrain2image::{
    cop::{self, Header, Mosaic, Parsed, Product},
    resample::Window,
};

fn header(bytes: &[u8]) -> Result<Header> {
    let prefix = &bytes[..bytes.len().min(cop::HEADER_BYTES)];
    match cop::parse_header(prefix)? {
        Parsed::Header(h) => Ok(h),
        Parsed::Need(n) => match cop::parse_header(&bytes[..bytes.len().min(n)])? {
            Parsed::Header(h) => Ok(h),
            Parsed::Need(n) => bail!("header still needs {n} bytes"),
        },
    }
}

fn floats(path: &str, z: &[f32]) -> Result<()> {
    let bytes: Vec<u8> = z.iter().flat_map(|v| v.to_le_bytes()).collect();
    fs::write(path, bytes).with_context(|| format!("writing {path}"))
}

fn level(a: &[String]) -> Result<()> {
    let [product, factor, tile, out] = a else {
        bail!("usage: level PRODUCT FACTOR TILE.tif OUT.f32");
    };
    let product: Product = product.parse()?;
    let factor: i64 = factor.parse()?;
    let bytes = fs::read(tile).with_context(|| format!("reading {tile}"))?;
    let h = header(&bytes)?;
    let index = product
        .factors()
        .iter()
        .position(|&f| f == factor)
        .context("no such level")?;
    let l = &h.levels[index];
    let mut z = vec![0f32; l.width * l.height];
    for block in 0..l.across() * l.down() {
        let (off, len) = l.range(block);
        let data = l.decode(block, &bytes[off as usize..(off + len) as usize])?;
        let (bw, bh) = l.block_size(block);
        let (x0, y0) = (
            block % l.across() * l.block_w,
            block / l.across() * l.block_h,
        );
        for y in 0..bh {
            z[(y0 + y) * l.width + x0..][..bw].copy_from_slice(&data[y * bw..][..bw]);
        }
    }
    floats(out, &z)?;
    println!("{} x {}", l.width, l.height);
    Ok(())
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) == Some("level") {
        return level(&a[1..]);
    }
    if a.len() < 9 {
        bail!("usage: PRODUCT LON LAT HEADING AHEAD CELLS CELL CACHE OUT [SEA] [MASK]");
    }
    let product: Product = a[0].parse()?;
    let n = |i: usize| a[i].parse::<f64>().with_context(|| format!("{:?}", a[i]));
    let cache = Path::new(&a[7]);
    let sea = match a.get(9).map(String::as_str) {
        None | Some("none") => None,
        Some(s) => Some(s.parse::<f32>()?),
    };
    let mask = a.get(10).map(fs::read).transpose()?;

    let t0 = Instant::now();
    let w = Window::around(n(1)?, n(2)?, n(3)?, n(4)?, n(5)? as usize, n(6)?)?;
    let mut m = Mosaic::new(product, product.factor_for(w.cell), w.bounds())?;
    let (mut fetched, mut tiles, mut absent) = (0u64, 0, 0);
    for (lat, lon) in m.tiles() {
        let key = product.key(lat, lon);
        let file = cache.join(key.rsplit('/').next().unwrap());
        if !file.exists() {
            match &mask {
                Some(mask) if !cop::in_mask(mask, lat, lon) => {
                    m.set_absent(lat, lon)?;
                    absent += 1;
                    continue;
                }
                _ => bail!("{} is not in {}", key, cache.display()),
            }
        }
        let bytes = fs::read(&file)?;
        fetched += cop::HEADER_BYTES as u64;
        for r in m.set_header(lat, lon, &header(&bytes)?)? {
            let (o, l) = (r.offset as usize, r.length as usize);
            m.add_block(lat, lon, r.block, &bytes[o..o + l])?;
            fetched += r.length;
        }
        tiles += 1;
    }
    let t1 = Instant::now();
    let z = w.fill(&m, sea)?;
    let t2 = Instant::now();

    floats(&format!("{}.f32", a[8]), &z)?;
    fs::write(
        format!("{}.json", a[8]),
        format!(
            "{{\n \"cols\": {c},\n \"rows\": {c},\n \"cell\": {:?},\n \"east\": {:?},\n \"north\": {:?},\n \"epsg\": {},\n \"nodata\": null\n}}\n",
            w.cell,
            w.east,
            w.north,
            w.epsg,
            c = w.cells
        ),
    )?;
    println!(
        "level {}, {tiles} tiles ({absent} absent), {:.2} MB to fetch, decode {:.0} ms, resample {:.0} ms",
        m.factor(),
        fetched as f64 / 1e6,
        (t1 - t0).as_secs_f64() * 1e3,
        (t2 - t1).as_secs_f64() * 1e3
    );
    Ok(())
}
