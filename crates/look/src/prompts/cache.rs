//! The private, optional cache of the same prompts that Art draws on demand.
//! The file is independent of the full HD texture pack. Only the index is
//! read at startup. A changed binding selects another entry, and custom
//! combinations that cannot be enumerated are still composed on demand.
use super::*;
use crate::gamefiles::GameDir;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use xxhash_rust::xxh3::{Xxh3, xxh3_64};

type Entry = (Symbol, bool);
const MAGIC: &[u8; 8] = b"FSBTN001";
const LIMIT: u32 = 2048;

fn entries() -> Vec<Entry> {
    let mut out = vec![
        Symbol::Stick(true),
        Symbol::Stick(false),
        Symbol::Dpad,
        Symbol::KeyboardItself,
        Symbol::Unbound,
    ];
    for kind in [
        PadKind::Xbox,
        PadKind::PlayStation,
        PadKind::Switch,
        PadKind::Steam,
    ] {
        out.push(Symbol::PadItself(kind));
        out.extend(
            PadButton::ALL
                .iter()
                .map(|&b| Symbol::Pad(kind, GamepadBind::Button(b))),
        );
        for &axis in PadAxis::ALL.iter() {
            for direction in [AxisDirection::Positive, AxisDirection::Negative] {
                out.push(Symbol::Pad(kind, GamepadBind::Axis(axis, direction)));
            }
        }
    }
    out.extend(
        MouseButton::ALL
            .iter()
            .map(|&b| Symbol::Input(InputBind::Mouse(b))),
    );
    out.extend(Key::ALL.iter().map(|&k| Symbol::Input(InputBind::Key(k))));
    out.extend(vr_symbols());
    for wii in Wii::ALL {
        if let Some(cluster @ Symbol::Cluster(_)) =
            symbol(wii, Prompts::KeyboardMouse, &InputSettings::default())
        {
            if !out.contains(&cluster) {
                out.push(cluster);
            }
        }
    }
    let mut result: Vec<_> = out.into_iter().map(|s| (s, false)).collect();
    result.extend(
        Key::ALL
            .iter()
            .map(|&k| (Symbol::Input(InputBind::Key(k)), true)),
    );
    result
}

// Key the file by the source pixels, glyph mapping and the order of the
// controller labels. Language changes and replacement fonts cannot reuse
// one another's labels. The same cache is readable on ARM and x86.
fn name(pictures: &BitmapFont, text: &BitmapFont, keys: &[Entry]) -> String {
    let mut hash = Xxh3::new();
    hash.update(MAGIC);
    hash.update(format!("{keys:?}").as_bytes());
    for font in [pictures, text] {
        hash.update(&font.cell_width.to_le_bytes());
        hash.update(&font.cell_height.to_le_bytes());
        let mut glyphs: Vec<_> = font.glyphs.iter().collect();
        glyphs.sort_unstable_by_key(|(ch, _)| **ch);
        for (&ch, g) in glyphs {
            for n in [
                ch as u32,
                g.sheet,
                g.x,
                g.y,
                g.width,
                g.advance as u32,
                g.left as u32,
            ] {
                hash.update(&n.to_le_bytes());
            }
        }
        for sheet in &font.sheets {
            let (w, h, rgba) = match &sheet.hd {
                Some((w, h, rgba)) => (*w, *h, rgba),
                None => (sheet.width, sheet.height, &sheet.rgba),
            };
            hash.update(&w.to_le_bytes());
            hash.update(&h.to_le_bytes());
            hash.update(rgba);
        }
    }
    format!("{:016x}.buttons", hash.digest())
}

pub(super) struct Cache {
    file: File,
    index: HashMap<Entry, (u64, u32, u32, u64)>,
}

impl Cache {
    fn open(path: &Path, keys: &[Entry]) -> Option<Self> {
        let mut file = BufReader::new(File::open(path).ok()?);
        let mut header = [0; 8];
        file.read_exact(&mut header).ok()?;
        if &header != MAGIC {
            return None;
        }
        let mut offset = 8 + 16 * keys.len() as u64;
        let mut index = HashMap::new();
        for &entry in keys {
            let mut record = [0; 16];
            file.read_exact(&mut record).ok()?;
            let w = u32::from_le_bytes(record[..4].try_into().ok()?);
            let h = u32::from_le_bytes(record[4..8].try_into().ok()?);
            let check = u64::from_le_bytes(record[8..].try_into().ok()?);
            if w == 0 || h == 0 || w > LIMIT || h > LIMIT {
                return None;
            }
            index.insert(entry, (offset, w, h, check));
            offset += u64::from(w * h * 4);
        }
        let file = file.into_inner();
        (file.metadata().ok()?.len() == offset).then_some(Self { file, index })
    }

    pub(super) fn read(&mut self, entry: Entry) -> Option<Bitmap> {
        let &(at, w, h, check) = self.index.get(&entry)?;
        self.file.seek(SeekFrom::Start(at)).ok()?;
        let mut image = Bitmap::new(w, h);
        self.file.read_exact(&mut image.rgba).ok()?;
        (xxh3_64(&image.rgba) == check).then_some(image)
    }
}

impl Art {
    pub fn for_ui(
        pictures: &BitmapFont,
        text: &BitmapFont,
        extracted: Option<&Path>,
    ) -> Option<Self> {
        let Some(mut art) = Self::new(pictures, text, true) else {
            return Self::new(pictures, text, false);
        };
        let exe = std::env::current_exe().ok();
        let checkout = exe
            .as_deref()
            .into_iter()
            .flat_map(|p| p.ancestors().skip(1).take(8));
        let mut dirs = extracted
            .into_iter()
            .chain(checkout)
            .map(|root| root.join("hd/prompts"))
            .filter(|p| p.is_dir())
            .peekable();
        if dirs.peek().is_some() {
            let keys = entries();
            let file = name(pictures, text, &keys);
            art.prepared = dirs
                .find_map(|dir| Cache::open(&dir.join(&file), &keys))
                .map(Mutex::new);
        }
        Some(art)
    }
}

fn store(dir: &Path, pictures: &BitmapFont, text: &BitmapFont) -> io::Result<PathBuf> {
    let keys = entries();
    let path = dir.join(name(pictures, text, &keys));
    if Cache::open(&path, &keys)
        .is_some_and(|mut cache| keys.iter().all(|&k| cache.read(k).is_some()))
    {
        return Ok(path);
    }
    let mut art = Art::new(pictures, text, true)
        .ok_or_else(|| io::Error::other("the button font is incomplete"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut write = || -> io::Result<()> {
        let mut file = BufWriter::new(File::create(&tmp)?);
        file.write_all(MAGIC)?;
        file.seek(SeekFrom::Start(8 + 16 * keys.len() as u64))?;
        let mut index = Vec::new();
        for &(symbol, roomy) in &keys {
            let image = art.made(symbol, roomy);
            if image.width == 0 || image.height == 0 || image.width > LIMIT || image.height > LIMIT
            {
                return Err(io::Error::other("unsupported controller prompt size"));
            }
            index.extend_from_slice(&image.width.to_le_bytes());
            index.extend_from_slice(&image.height.to_le_bytes());
            index.extend_from_slice(&xxh3_64(&image.rgba).to_le_bytes());
            file.write_all(&image.rgba)?;
            // The runtime memoizes the few bindings in use. The builder
            // walks all of them once and can release each one immediately.
            art.made
                .get_mut()
                .unwrap_or_else(|err| err.into_inner())
                .clear();
        }
        file.seek(SeekFrom::Start(8))?;
        file.write_all(&index)?;
        file.flush()?;
        drop(file);
        std::fs::rename(&tmp, &path)
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(tmp);
        return Err(e);
    }
    Ok(path)
}

/// Called by setup on a worker during the game build. No models or GPU
/// are required. This cache stays with the player's local game files.
pub fn prepare(root: &Path, game: &Path, hd: bool) -> io::Result<PathBuf> {
    let game = GameDir::locate(game).ok_or_else(|| io::Error::other("game files not found"))?;
    let pack = sb4_hd::pack_dir_in_checkout(root);
    let (pictures, text) = sb4_formats::hd::with_pack(hd.then_some(pack.as_path()), || {
        crate::assets::prompt_fonts(&game)
    })
    .ok_or_else(|| io::Error::other("message or picture font unavailable"))?;
    store(&root.join("hd/prompts"), &pictures, &text)
}

#[cfg(test)]
mod tests {
    use super::super::testing::test_fonts;
    use super::*;

    #[test]
    fn every_controller_and_menu_binding_is_in_the_build_list() {
        let keys = entries();
        let input = InputSettings::default();
        let mut styles = vec![Prompts::KeyboardMouse];
        styles.extend(
            [
                PadKind::Xbox,
                PadKind::PlayStation,
                PadKind::Switch,
                PadKind::Steam,
            ]
            .map(Prompts::Gamepad),
        );
        styles.extend(VrPad::ALL.map(Prompts::Vr));
        for style in styles {
            for action in Action::ALL {
                if let Some(s) = action_symbol(action, style, &input) {
                    assert!(keys.contains(&(s, false)), "{style:?} {s:?}");
                }
            }
            for wii in Wii::SECOND {
                if let Some(s) = second_symbol(wii, style) {
                    assert!(keys.contains(&(s, false)), "{style:?} {s:?}");
                }
            }
            for accept in [false, true] {
                let s = menu_symbol(accept, style).unwrap();
                assert!(keys.contains(&(s, matches!(s, Symbol::Input(InputBind::Key(_))))));
            }
        }
        assert_eq!(
            keys.iter().collect::<std::collections::HashSet<_>>().len(),
            keys.len()
        );
    }

    #[test]
    fn without_a_full_pack_the_cache_survives_a_round_trip_and_recovers_from_corruption() {
        let (pictures, text) = test_fonts(false);
        let root = std::env::temp_dir().join(format!("faceship-buttons-{}", std::process::id()));
        let dir = root.join("hd/prompts");
        let keys = entries();
        let path = store(&dir, &pictures, &text).unwrap();
        let mut cache = Cache::open(&path, &keys).unwrap();
        let live = Art::new(&pictures, &text, true).unwrap();
        let loaded = Art::for_ui(&pictures, &text, Some(&root)).unwrap();
        assert_eq!(loaded.scale(), sb4_hd::SCALE);
        assert!(loaded.prepared.is_some());
        for &(symbol, roomy) in &keys {
            assert_eq!(
                cache.read((symbol, roomy)).unwrap(),
                live.made(symbol, roomy),
                "{symbol:?}"
            );
        }
        drop(loaded);
        drop(cache);
        std::fs::write(&path, b"short").unwrap();
        assert!(Cache::open(&path, &keys).is_none());
        assert!(
            Art::for_ui(&pictures, &text, Some(&root))
                .unwrap()
                .prepared
                .is_none()
        );
        store(&dir, &pictures, &text).unwrap();
        assert!(Cache::open(&path, &keys).is_some());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_pages_never_disable_the_other_hd_glyphs() {
        let (mut pictures, mut text) = test_fonts(true);
        let normal = Art::new(&pictures, &text, true).unwrap();
        let other = test_fonts(false).1.sheets.remove(0);
        pictures.sheets.push(other.clone());
        text.sheets.push(other);
        text.glyphs.get_mut(&'H').unwrap().sheet = 1;
        let mixed = Art::new(&pictures, &text, true).unwrap();
        assert_eq!(mixed.cell(), normal.cell());
        assert_eq!(mixed.letters.scale, sb4_hd::SCALE);
        assert!(mixed.letters.line("H").is_some());
        assert!(mixed.letters.font.sheets[0].hd.is_some());
    }
}
