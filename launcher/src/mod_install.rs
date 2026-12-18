//! Installing a mod from its archive: unpacked, and each folder in it laid out as an SD card
//! for Riivolution (one with `riivolution/*.xml`) put in the mods folder as a mod of its own.
//! After twoxy's `tools/mod/import.py` (github.com/adriadam10/twoxy, GPL-3.0). Zip only: rar
//! and 7z archives are refused with what to do instead.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// An archive that unpacks to more is refused (a zip bomb, or not a mod): the game's largest
/// level packs on GameBanana are a few hundred MB.
const MAX_BYTES: u64 = 4 << 30;
const MAX_FILES: usize = 50_000;

/// The folders under `top` that hold `riivolution/*.xml` (in any letter case), shallowest first;
/// what is under one of them is its files, not another mod.
pub fn riivolution_roots(top: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut stack = vec![top.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "__MACOSX"))
            .collect();
        dirs.sort();
        let xml_dir = dirs.iter().find(|d| d.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("riivolution")));
        let has_xml = xml_dir.is_some_and(|d| {
            std::fs::read_dir(d).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("xml")))
        });
        if has_xml {
            roots.push(dir);
        } else {
            stack.extend(dirs.into_iter().rev());
        }
    }
    roots.sort_by_key(|r| r.components().count());
    roots
}

/// Unpacks the zip `archive` into the empty folder `to`, refusing names that leave it, links,
/// and more than [`MAX_BYTES`] or [`MAX_FILES`].
pub fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| {
        format!("{} is not a zip archive. Rar and 7z ones are not unpacked here: unpack it yourself and put its folder in the mods folder", archive.display())
    })?;
    if zip.len() > MAX_FILES {
        return Err(format!("{} holds {} files, more than a mod has", archive.display(), zip.len()));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("{}: {e}", archive.display()))?;
        let Some(name) = entry.enclosed_name() else {
            return Err(format!("{} holds a name that leaves its folder ({})", archive.display(), String::from_utf8_lossy(entry.name_raw())));
        };
        if name.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(format!("{} holds a name that leaves its folder ({})", archive.display(), String::from_utf8_lossy(entry.name_raw())));
        }
        if entry.is_symlink() {
            return Err(format!("{} holds a link ({}): not a mod", archive.display(), String::from_utf8_lossy(entry.name_raw())));
        }
        let out = to.join(&name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            continue;
        }
        total += entry.size();
        if total > MAX_BYTES {
            return Err(format!("{} unpacks to more than {} GiB: not a mod", archive.display(), MAX_BYTES >> 30));
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut writer = std::fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        // The size each entry says is checked as it unpacks, not trusted.
        let said = entry.size();
        let copied = std::io::copy(&mut (&mut entry).take(MAX_BYTES - total + said + 1), &mut writer).map_err(|e| format!("{}: {e}", out.display()))?;
        if copied > said {
            return Err(format!("{} says less than it holds ({}): not a mod", archive.display(), String::from_utf8_lossy(entry.name_raw())));
        }
    }
    Ok(())
}

/// A folder name for a mod: letters, digits, spaces, `-`, `_` and `.`, not starting with `.`.
pub fn folder_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    // (Windows drops dots and spaces at a name's end: the folder would not be the name saved.)
    let cleaned = cleaned.trim().trim_start_matches('.').trim_end_matches(['.', ' ']).trim().to_string();
    if cleaned.is_empty() { "mod".into() } else { cleaned }
}

/// Installs the zip `archive` as mods named after `name` in `mods_dir`: one folder for each
/// Riivolution root in it. The names of the folders made.
pub fn install(archive: &Path, name: &str, mods_dir: &Path) -> Result<Vec<String>, String> {
    let staging = mods_dir.join(format!(".unpacking-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    let result = (|| {
        unpack(archive, &staging)?;
        let roots = riivolution_roots(&staging);
        if roots.is_empty() {
            return Err("the archive has no riivolution folder with an XML in it: it is not a Riivolution mod".to_string());
        }
        let base = folder_name(name);
        let mut made = Vec::new();
        for (i, root) in roots.iter().enumerate() {
            let first = if roots.len() == 1 { base.clone() } else { format!("{base} {}", i + 1) };
            let mut folder = first.clone();
            let mut n = 2;
            while mods_dir.join(&folder).exists() {
                folder = format!("{first} ({n})");
                n += 1;
            }
            if let Err(e) = std::fs::rename(root, mods_dir.join(&folder)) {
                // All of the archive or none of it: what was moved already goes again.
                for moved in &made {
                    let _ = std::fs::remove_dir_all(mods_dir.join(moved));
                }
                return Err(format!("{}: {e}", mods_dir.join(&folder).display()));
            }
            made.push(folder);
        }
        Ok(made)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn a_mod_is_installed_from_its_riivolution_root() {
        let dir = std::env::temp_dir().join(format!("sb4-mod-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        let archive = dir.join("luigi.zip");
        zip_with(&archive, &[("Luigi v2/Riivolution/luigi.xml", b"<wiidisc/>"), ("Luigi v2/Luigi/files/a.arc", b"a"), ("__MACOSX/x", b"")]);
        assert_eq!(install(&archive, "Luigi: the mod", &dir.join("mods")).unwrap(), vec!["Luigi_ the mod"]);
        assert!(dir.join("mods/Luigi_ the mod/Riivolution/luigi.xml").is_file());
        assert!(dir.join("mods/Luigi_ the mod/Luigi/files/a.arc").is_file());
        // Again: another folder, and nothing left of the unpacking.
        assert_eq!(install(&archive, "Luigi: the mod", &dir.join("mods")).unwrap(), vec!["Luigi_ the mod (2)"]);
        assert_eq!(std::fs::read_dir(dir.join("mods")).unwrap().count(), 2);

        let not_a_mod = dir.join("textures.zip");
        zip_with(&not_a_mod, &[("tex1_64x64_abc.png", b"x")]);
        assert!(install(&not_a_mod, "t", &dir.join("mods")).is_err());
        let unsafe_zip = dir.join("bad.zip");
        zip_with(&unsafe_zip, &[("../evil.txt", b"x")]);
        assert!(unpack(&unsafe_zip, &dir.join("out")).is_err());
        assert!(!dir.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(folder_name("../a/b"), "_a_b");
        assert_eq!(folder_name(""), "mod");
        assert_eq!(folder_name("Galaxy Remix v1. "), "Galaxy Remix v1");
    }
}
