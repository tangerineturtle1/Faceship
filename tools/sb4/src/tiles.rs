//! The pictures Steam's library shows for the non-Steam shortcut (Big Picture, the Steam Deck's
//! Game Mode, the library's grid), made from the launcher's own icon: without them the shortcut is
//! a plain grey tile there. Steam takes them from `config/grid` of each Steam user, named by the
//! shortcut's app id: `<id>p.png` the upright tile, `<id>.png` the wide one, `<id>_hero.png` the
//! banner over the game's page. A picture already there (one the player chose, in Steam or with
//! a tool) is never written over.

use std::path::Path;

/// Each picture: the ending of its name, its width and height, how big the icon is in it (a share
/// of the shorter side) and where its middle is across (a share of the width).
const TILES: [(&str, u32, u32, f32, f32); 3] = [("p", 600, 900, 0.8, 0.5), ("", 920, 430, 0.86, 0.5), ("_hero", 1920, 620, 0.82, 0.74)];

/// The launcher's icon as RGBA pixels and its side: the PNG `sb4 build` puts beside the launcher
/// on Linux, or else the largest picture of the icon file built into the program on Windows (the
/// 256-pixel one there is a PNG).
pub fn launcher_icon(root: &Path) -> Option<(Vec<u8>, u32)> {
    let png = root.join("target").join("release").join("sb4-launcher.png");
    let bytes = match std::fs::read(&png) {
        Ok(bytes) => bytes,
        Err(_) => png_in_ico(&std::fs::read(root.join("launcher").join("icon.ico")).ok()?)?,
    };
    let (rgba, width, height) = decode(&bytes)?;
    (width == height && width > 0).then_some((rgba, width))
}

/// The largest PNG among the pictures of an `.ico` file.
fn png_in_ico(ico: &[u8]) -> Option<Vec<u8>> {
    let count = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?) as usize;
    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..count {
        let entry = ico.get(6 + 16 * i..6 + 16 * (i + 1))?;
        let side = if entry[0] == 0 { 256 } else { u32::from(entry[0]) };
        let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let at = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        let Some(image) = ico.get(at..at.checked_add(len)?) else { continue };
        if image.starts_with(b"\x89PNG\r\n\x1a\n") && best.is_none_or(|(s, _)| side > s) {
            best = Some((side, image));
        }
    }
    best.map(|(_, image)| image.to_vec())
}

/// A PNG file as RGBA pixels, with its width and height.
pub fn decode(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(frame.buffer_size());
    let rgba = match frame.color_type {
        png::ColorType::Rgba => pixels,
        png::ColorType::Rgb => pixels.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => pixels.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some((rgba, frame.width, frame.height))
}

/// Writes the pictures for the shortcut `id` into one Steam user's `config` folder, leaving any
/// that is there. Says how many were written.
pub fn write(config: &Path, id: u32, icon: &(Vec<u8>, u32)) -> Result<usize, String> {
    let grid = config.join("grid");
    let mut written = 0;
    for (ending, width, height, size, across) in TILES {
        let path = grid.join(format!("{id}{ending}.png"));
        if std::fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        std::fs::create_dir_all(&grid).map_err(|e| format!("{}: {e}", grid.display()))?;
        let rgb = tile(width, height, size, across, icon);
        let mut file = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut file, width, height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
        }
        // Written beside it and moved over: Steam never finds half a picture.
        let part = path.with_extension("png.part");
        std::fs::write(&part, file).and_then(|()| std::fs::rename(&part, &path)).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("{}: {e}", path.display())
        })?;
        written += 1;
    }
    Ok(written)
}

/// One picture as RGB pixels: a night sky, darker at the top, with a few stars and a glow behind
/// the icon, which is drawn over it at `size` of the shorter side, its middle `across` the width.
fn tile(width: u32, height: u32, size: f32, across: f32, (icon, side): &(Vec<u8>, u32)) -> Vec<u8> {
    let (w, h) = (width as f32, height as f32);
    let drawn = size * w.min(h);
    let (cx, cy) = (across * w, 0.5 * h);
    let (left, top) = (cx - drawn / 2.0, cy - drawn / 2.0);
    let scale = *side as f32 / drawn;
    let mut out = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        let t = y as f32 / (h - 1.0).max(1.0);
        for x in 0..width {
            // The sky: from a deep blue at the top to a violet one at the bottom.
            let mut c = [10.0 + 22.0 * t, 14.0 + 12.0 * t, 40.0 + 46.0 * t];
            // The glow behind the icon.
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() / (0.62 * drawn);
            let glow = (-d * d).exp();
            for (c, add) in c.iter_mut().zip([70.0, 80.0, 150.0]) {
                *c += add * glow;
            }
            // A star now and then, the same ones each time.
            let hash = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)).wrapping_mul(2_654_435_761);
            if hash % 1500 == 0 {
                let bright = 90.0 + (hash >> 24) as f32 * 0.6;
                for c in &mut c {
                    *c += bright * (1.0 - glow);
                }
            }
            // The icon, its pixels blended with their neighbours' as it is made larger.
            let (u, v) = ((x as f32 + 0.5 - left) * scale - 0.5, (y as f32 + 0.5 - top) * scale - 0.5);
            if u > -1.0 && v > -1.0 && u < *side as f32 && v < *side as f32 {
                let [r, g, b, a] = sample(icon, *side, u, v);
                if a > 0.0 {
                    // (The colours were weighted by their cover when sampled.)
                    c = [r + c[0] * (1.0 - a), g + c[1] * (1.0 - a), b + c[2] * (1.0 - a)];
                }
            }
            out.extend(c.map(|c| c.round().clamp(0.0, 255.0) as u8));
        }
    }
    out
}

/// The icon at a point between its pixels: the four around it, each colour weighted by how much
/// it covers, so that the clear edge around the picture does not darken it.
fn sample(icon: &[u8], side: u32, u: f32, v: f32) -> [f32; 4] {
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let mut sum = [0.0f32; 4];
    for (dx, dy, weight) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
        let (x, y) = (x0 as i64 + dx, y0 as i64 + dy);
        if x < 0 || y < 0 || x >= side as i64 || y >= side as i64 {
            continue;
        }
        let p = &icon[((y as u32 * side + x as u32) * 4) as usize..][..4];
        let a = f32::from(p[3]) / 255.0 * weight;
        sum[0] += f32::from(p[0]) * a;
        sum[1] += f32::from(p[1]) * a;
        sum[2] += f32::from(p[2]) * a;
        sum[3] += a;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A red square icon with a clear border.
    fn icon() -> (Vec<u8>, u32) {
        let side = 16;
        let rgba = (0..side * side).flat_map(|i| if (2..14).contains(&(i % side)) && (2..14).contains(&(i / side)) { [255, 0, 0, 255] } else { [0, 0, 0, 0] }).collect();
        (rgba, side)
    }

    fn encode(rgba: &[u8], side: u32) -> Vec<u8> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, side, side);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(rgba).unwrap();
        file
    }

    #[test]
    fn the_icon_sits_in_the_middle_of_a_dark_sky() {
        let icon = icon();
        for (_, width, height, size, across) in TILES {
            let rgb = tile(width, height, size, across, &icon);
            assert_eq!(rgb.len(), (width * height * 3) as usize);
            let at = |x: u32, y: u32| &rgb[((y * width + x) * 3) as usize..][..3];
            let middle = at((across * width as f32) as u32, height / 2);
            assert!(middle[0] > 240 && middle[1] < 20 && middle[2] < 20, "{middle:?}");
            let corner = at(1, 1);
            assert!(corner.iter().all(|&c| c < 60), "{corner:?}");
        }
    }

    #[test]
    fn pictures_are_written_once_and_the_players_own_stay() {
        let dir = std::env::temp_dir().join(format!("sb4-tiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let grid = dir.join("grid");
        std::fs::create_dir_all(&grid).unwrap();
        std::fs::write(grid.join("123_hero.png"), b"the player's own").unwrap();
        assert_eq!(write(&dir, 123, &icon()), Ok(2));
        let upright = std::fs::read(grid.join("123p.png")).unwrap();
        assert_eq!(decode(&upright).map(|(_, w, h)| (w, h)), Some((600, 900)));
        assert!(grid.join("123.png").is_file());
        assert_eq!(std::fs::read(grid.join("123_hero.png")).unwrap(), b"the player's own");
        assert_eq!(write(&dir, 123, &icon()), Ok(0), "nothing is written over");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_largest_png_of_an_icon_file_is_taken() {
        let (rgba, side) = icon();
        let small = encode(&rgba[..], side);
        let big_pixels: Vec<u8> = (0..32 * 32).flat_map(|_| [0, 255, 0, 255]).collect();
        let big = encode(&big_pixels, 32);
        // Two pictures: a bitmap-sized entry of 16, then the PNG of 32 (the side byte is 32).
        let mut ico = Vec::new();
        ico.extend([0, 0, 1, 0, 2, 0]);
        let first = 6 + 32;
        for (side, image, at) in [(16u8, &small, first), (32, &big, first + small.len())] {
            ico.extend([side, side, 0, 0, 1, 0, 32, 0]);
            ico.extend((image.len() as u32).to_le_bytes());
            ico.extend((at as u32).to_le_bytes());
        }
        ico.extend(&small);
        ico.extend(&big);
        assert_eq!(png_in_ico(&ico), Some(big));
        assert_eq!(png_in_ico(b"not an icon"), None);
    }
}
