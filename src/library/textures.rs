//! Material textures for the 3D view: a picture of the material's surface and/or a bump map (a
//! greyscale height map, light = high) that makes it look grained or rough. The files live in
//! `<config>/scriber/textures/`, named after their content (`<sha256>.png|jpg`), so a library refers
//! to them by name, two materials can share one, and a library source or a `.scrlib` carries them
//! along. Decoded pictures are cached.

use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

/// The largest texture file taken (bytes).
pub const MAX_BYTES: u64 = 20 << 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Texture {
    /// The surface picture: a file name in the textures folder (see `add`); none = the colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// A greyscale height map (light = high), for grain or roughness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bump: Option<String>,
    /// The size in mm the pictures cover on the sheet, [width, height]; they repeat beyond it.
    pub size: [f64; 2],
    /// How strong the bump map looks, 0 to 1.
    #[serde(default = "half")]
    pub bump_strength: f64,
    /// How the pictures continue beyond `size`, across and down alike.
    #[serde(default, skip_serializing_if = "Tiling::is_repeat")]
    pub tiling: Tiling,
    /// A picture of a cut edge (the side walls), its height the material's thickness; none = the
    /// walls' own colour (charred on wood).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    /// How long a stretch of edge (mm) the side picture covers; it repeats beyond it.
    #[serde(default = "side_length")]
    pub side_length: f64,
}

fn side_length() -> f64 {
    50.0
}

/// How a texture continues beyond its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tiling {
    /// The same picture again.
    #[default]
    Repeat,
    /// Every other copy mirrored, so neighbouring copies meet without a seam.
    Mirror,
}

impl Tiling {
    fn is_repeat(&self) -> bool {
        *self == Tiling::Repeat
    }
}

fn half() -> f64 {
    0.5
}

/// `<config>/scriber/textures`.
pub fn dir() -> PathBuf {
    super::sources::config_dir().join("textures")
}

/// Whether `name` is a texture file name: a sha256 in hex and a picture extension (so a name from a
/// library file can never point elsewhere).
pub fn valid_name(name: &str) -> bool {
    let Some((hash, ext)) = name.split_once('.') else { return false };
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) && matches!(ext, "png" | "jpg")
}

/// Keep a picture (its bytes) in the textures folder; returns its name. Refuses what is not a PNG
/// or JPEG picture, or larger than `MAX_BYTES`.
pub fn add_bytes(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("a texture may be at most {} MB", MAX_BYTES >> 20));
    }
    let ext = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::Jpeg) => "jpg",
        _ => return Err("a texture must be a PNG or JPEG picture".into()),
    };
    image::load_from_memory(bytes).map_err(|e| format!("cannot read the picture: {e}"))?;
    let hash: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    let name = format!("{hash}.{ext}");
    let path = dir().join(&name);
    if !path.is_file() {
        std::fs::create_dir_all(dir()).and_then(|()| std::fs::write(&path, bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(name)
}

/// Keep the picture file at `path` (see `add_bytes`).
pub fn add(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if meta.len() > MAX_BYTES {
        return Err(format!("a texture may be at most {} MB", MAX_BYTES >> 20));
    }
    add_bytes(&std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?)
}

/// Where the texture file `name` is: the textures folder, else a library source's files.
pub fn find(name: &str) -> Option<PathBuf> {
    if !valid_name(name) {
        return None;
    }
    let own = dir().join(name);
    if own.is_file() {
        return Some(own);
    }
    // <config>/scriber/sources/<source>/<commit>/.scriber/textures/<name>
    let sources = super::sources::config_dir().join("sources");
    std::fs::read_dir(sources).ok()?.flatten().flat_map(|s| std::fs::read_dir(s.path()).into_iter().flatten().flatten()).map(|c| c.path().join(super::sources::FOLDER).join("textures").join(name)).find(|p| p.is_file())
}

/// The texture files a material uses.
pub fn names(t: &Texture) -> impl Iterator<Item = &String> {
    t.image.iter().chain(t.bump.iter()).chain(t.side.iter())
}

/// A texture ready to draw with.
pub struct Loaded {
    pub image: Option<image::RgbImage>,
    pub bump: Option<image::GrayImage>,
    pub size: [f64; 2],
    pub strength: f64,
    pub tiling: Tiling,
    pub side: Option<image::RgbImage>,
    pub side_length: f64,
}

impl Loaded {
    /// The picture's colour at sheet point (x, y) mm (repeating), bilinear.
    pub fn colour(&self, x: f64, y: f64) -> Option<[f32; 3]> {
        let img = self.image.as_ref()?;
        let s = |p: [u8; 3]| p.map(|v| v as f32);
        let [a, b, c, d, fx, fy] = self.corners(img.width(), img.height(), x, y);
        let at = |(i, j): (u32, u32)| s(img.get_pixel(i, j).0);
        let (p00, p10, p01, p11) = (at((a as u32, c as u32)), at((b as u32, c as u32)), at((a as u32, d as u32)), at((b as u32, d as u32)));
        Some(std::array::from_fn(|k| {
            let top = p00[k] + (p10[k] - p00[k]) * fx as f32;
            let bottom = p01[k] + (p11[k] - p01[k]) * fx as f32;
            top + (bottom - top) * fy as f32
        }))
    }

    /// The side picture's colour at `along` mm along the edge and `up` (0 bottom face, 1 top face).
    pub fn side_colour(&self, along: f64, up: f64) -> Option<[f32; 3]> {
        let img = self.side.as_ref()?;
        let (w, h) = (img.width(), img.height());
        let u = along / self.side_length * w as f64 - 0.5;
        // Pictures are top down: the top face is row 0.
        let v = ((1.0 - up.clamp(0.0, 1.0)) * h as f64 - 0.5).clamp(0.0, h as f64 - 1.0);
        let a = u.floor();
        let wrap = |i: f64| match self.tiling {
            Tiling::Repeat => i.rem_euclid(w as f64),
            Tiling::Mirror => {
                let p = i.rem_euclid(2.0 * w as f64);
                if p < w as f64 { p } else { 2.0 * w as f64 - 1.0 - p }
            }
        };
        let (c, d) = (v.floor(), (v.floor() + 1.0).min(h as f64 - 1.0));
        let at = |i: f64, j: f64| img.get_pixel(i as u32, j as u32).0.map(|x| x as f32);
        let (fx, fy) = ((u - a) as f32, (v - c) as f32);
        let (p00, p10, p01, p11) = (at(wrap(a), c), at(wrap(a + 1.0), c), at(wrap(a), d), at(wrap(a + 1.0), d));
        Some(std::array::from_fn(|k| {
            let top = p00[k] + (p10[k] - p00[k]) * fx;
            let bottom = p01[k] + (p11[k] - p01[k]) * fx;
            top + (bottom - top) * fy
        }))
    }

    /// The bump map's slope at sheet point (x, y) mm: how much the height grows per mm along x and
    /// y (heights 0 to 1), times the strength.
    pub fn slope(&self, x: f64, y: f64) -> Option<[f64; 2]> {
        let img = self.bump.as_ref()?;
        let (w, h) = (img.width(), img.height());
        let (mx, my) = (self.size[0] / w as f64, self.size[1] / h as f64);
        let height = |x: f64, y: f64| {
            let [a, b, c, d, fx, fy] = self.corners(w, h, x, y);
            let at = |i: f64, j: f64| img.get_pixel(i as u32, j as u32).0[0] as f64 / 255.0;
            let top = at(a, c) + (at(b, c) - at(a, c)) * fx;
            let bottom = at(a, d) + (at(b, d) - at(a, d)) * fx;
            top + (bottom - top) * fy
        };
        let dx = (height(x + mx, y) - height(x - mx, y)) / (2.0 * mx);
        let dy = (height(x, y + my) - height(x, y - my)) / (2.0 * my);
        Some([dx * self.strength, dy * self.strength])
    }

    /// The four pixels around sheet point (x, y) in a `w` × `h` picture covering `size` (repeated
    /// or mirrored beyond it): columns a, b, rows c, d, and how far between them.
    fn corners(&self, w: u32, h: u32, x: f64, y: f64) -> [f64; 6] {
        let u = x / self.size[0] * w as f64 - 0.5;
        let v = y / self.size[1] * h as f64 - 0.5;
        let (a, c) = (u.floor(), v.floor());
        let wrap = |i: f64, n: u32| {
            let n = n as f64;
            match self.tiling {
                Tiling::Repeat => i.rem_euclid(n),
                // Pixel i of a copy mirrored every other time: 0..n, then n-1 down to 0.
                Tiling::Mirror => {
                    let p = i.rem_euclid(2.0 * n);
                    if p < n { p } else { 2.0 * n - 1.0 - p }
                }
            }
        };
        [wrap(a, w), wrap(a + 1.0, w), wrap(c, h), wrap(c + 1.0, h), u - a, v - c]
    }
}

type Key = (Option<String>, Option<String>, [u64; 2], u64, Tiling, Option<String>, u64);

static CACHE: LazyLock<parking_lot::Mutex<HashMap<Key, Option<Arc<Loaded>>>>> = LazyLock::new(Default::default);

/// The texture, decoded (cached). None when it has neither picture nor bump map that can be read,
/// or its size is not positive.
pub fn load(t: &Texture) -> Option<Arc<Loaded>> {
    if !(t.size[0] > 0.0 && t.size[1] > 0.0) {
        return None;
    }
    let key = (t.image.clone(), t.bump.clone(), t.size.map(f64::to_bits), t.bump_strength.to_bits(), t.tiling, t.side.clone(), t.side_length.to_bits());
    if let Some(l) = CACHE.lock().get(&key) {
        return l.clone();
    }
    let read = |name: &Option<String>| name.as_deref().and_then(find).and_then(|p| image::open(p).ok());
    let image = read(&t.image).map(|i| i.to_rgb8());
    let bump = read(&t.bump).map(|i| i.to_luma8());
    let side = read(&t.side).map(|i| i.to_rgb8());
    let loaded = (image.is_some() || bump.is_some() || side.is_some()).then(|| {
        Arc::new(Loaded { image, bump, size: t.size, strength: t.bump_strength.clamp(0.0, 1.0), tiling: t.tiling, side, side_length: t.side_length.max(0.1) })
    });
    CACHE.lock().insert(key, loaded.clone());
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(rgb: [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_fn(4, 4, |x, _| if x < 2 { image::Rgb(rgb) } else { image::Rgb([0, 0, 0]) });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn textures_are_kept_by_content_and_sampled_repeating() {
        let name = add_bytes(&png([200, 100, 50])).unwrap();
        assert!(valid_name(&name) && find(&name).is_some());
        assert_eq!(add_bytes(&png([200, 100, 50])).unwrap(), name, "the same picture, the same name");
        assert!(add_bytes(b"not a picture").is_err());
        assert!(!valid_name("../../etc/passwd.png") && find("../x.png").is_none());
        let t = Texture { image: Some(name), bump: None, size: [40.0, 40.0], bump_strength: 0.5, tiling: Default::default(), side: None, side_length: 50.0 };
        let l = load(&t).unwrap();
        // The left half is the colour, the right half black, and it repeats every 40 mm.
        let c = l.colour(5.0, 5.0).unwrap();
        assert!((c[0] - 200.0).abs() < 1.0 && (c[2] - 50.0).abs() < 1.0, "{c:?}");
        assert!(l.colour(45.0, 5.0).unwrap()[0] > 190.0 && l.colour(35.0, 5.0).unwrap()[0] < 10.0);
        assert!(l.slope(5.0, 5.0).is_none());
        // Mirrored: the next copy starts with what the last one ended with (black), no seam.
        let m = load(&Texture { tiling: Tiling::Mirror, ..t }).unwrap();
        assert!(m.colour(45.0, 5.0).unwrap()[0] < 10.0 && m.colour(75.0, 5.0).unwrap()[0] > 190.0);
        assert!(m.colour(-5.0, 5.0).unwrap()[0] > 190.0, "mirrored at 0 too");
    }
}
