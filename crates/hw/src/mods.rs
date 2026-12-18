//! The disc as the mods turned on make it: their files in place of the disc's.
//!
//! The game finds a file through the file table (FST) the disc's loader puts in memory: its
//! place on the disc and its size. A replacing file may be larger, so each one is given a new
//! place past the end of the disc's own files, and the table the game gets says that place
//! and its size ([`sb4_disc::with_files_moved`]). The disc drive then reads it from the
//! mod's folder. The disc's files themselves are never changed. What the mods replace is
//! [`crate::riivolution`]'s to say.

use crate::riivolution;
use sb4_disc::Fst;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

static MODS: OnceLock<Vec<PathBuf>> = OnceLock::new();
static LAYOUT: OnceLock<Result<Layout, String>> = OnceLock::new();

/// The folders of the mods turned on, the first winning where two replace the same file; set
/// before the game starts.
pub fn set(mods: Vec<PathBuf>) {
    if LAYOUT.get().is_some() || MODS.set(mods).is_err() {
        eprintln!("[mods] the mods were given after the disc was laid out: not applied");
    }
}

/// Where the replacing files go: past every file of the disc, on a boundary of this.
const ALIGN: u64 = 0x8000;

pub(crate) struct Layout {
    /// The file table the game gets.
    pub fst: Arc<Vec<u8>>,
    /// For a disc path, the mod's file read in its place.
    pub hosts: HashMap<String, PathBuf>,
}

/// The disc's layout with the mods, made once.
pub(crate) fn layout(disc: &Path) -> Result<&'static Layout, String> {
    LAYOUT.get_or_init(|| make(disc, MODS.get().map_or(&[][..], Vec::as_slice))).as_ref().map_err(Clone::clone)
}

fn make(disc: &Path, mods: &[PathBuf]) -> Result<Layout, String> {
    let sys = disc.join("sys");
    let fst_bytes = std::fs::read(sys.join("fst.bin")).map_err(|e| format!("{}: {e}", sys.join("fst.bin").display()))?;
    if mods.is_empty() {
        return Ok(Layout { fst: Arc::new(fst_bytes), hosts: HashMap::new() });
    }
    let fst = Fst::parse(&fst_bytes).map_err(|e| e.to_string())?;
    let boot = std::fs::read(sys.join("boot.bin")).unwrap_or_default();
    let game_id = String::from_utf8_lossy(boot.get(..6).unwrap_or(b"SB4E01")).into_owned();
    let paths: Vec<String> = fst.files.iter().map(|f| f.path.clone()).collect();
    let applied = riivolution::apply(mods, &game_id, &paths);
    for skipped in &applied.skipped {
        eprintln!("[mods] not applied: {skipped}");
    }
    // A path may name more than one file: the table's names are made safe for the host's
    // folders, and two names can become one.
    let mut number: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, p) in paths.iter().enumerate() {
        number.entry(p.as_str()).or_default().push(i);
    }
    // Past the disc's last file, and past its system files (the program and the table).
    let be32 = |at: usize| boot.get(at..at + 4).map_or(0, |b| u64::from(u32::from_be_bytes(b.try_into().unwrap())) << 2);
    let system_end = [(be32(0x420), sys.join("main.dol")), (be32(0x424), sys.join("fst.bin"))]
        .into_iter()
        .map(|(at, path)| at + std::fs::metadata(path).map_or(0, |m| m.len()))
        .max()
        .unwrap_or(0);
    let mut next = fst.files.iter().map(|f| f.offset + u64::from(f.size)).max().unwrap_or(0).max(system_end).next_multiple_of(ALIGN);
    // The farthest an FST can place a file: offsets are written in 4-byte units in 32 bits.
    const DISC_END: u64 = 1 << 34;
    let mut moved = HashMap::new();
    let mut hosts = HashMap::new();
    for replacement in applied.replacements {
        let size = match std::fs::metadata(&replacement.host).map(|m| m.len()) {
            Ok(size) if u32::try_from(size).is_ok() => size,
            Ok(_) => {
                eprintln!("[mods] not applied: {} is 4 GiB or more", replacement.host.display());
                continue;
            }
            Err(e) => {
                eprintln!("[mods] not applied: {}: {e}", replacement.host.display());
                continue;
            }
        };
        let Some(files) = number.get(replacement.disc.as_str()) else { continue };
        if next + size > DISC_END {
            eprintln!("[mods] not applied: {} does not fit in the disc's 16 GiB with the mods' other files", replacement.host.display());
            continue;
        }
        for &file in files {
            moved.insert(file, (next, size as u32));
        }
        next = (next + size.max(1)).next_multiple_of(ALIGN);
        hosts.insert(replacement.disc, replacement.host);
    }
    if !sb4_disc::set_replaced(disc.join("files"), hosts.clone()) {
        eprintln!("[mods] the disc's replaced files were said already");
    }
    eprintln!("[mods] {} of the disc's files replaced by {} mod{}", hosts.len(), mods.len(), if mods.len() == 1 { "" } else { "s" });
    let fst = sb4_disc::with_files_moved(&fst_bytes, &moved).map_err(|e| e.to_string())?;
    Ok(Layout { fst: Arc::new(fst), hosts })
}
