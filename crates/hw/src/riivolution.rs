//! Riivolution mods: the disc's files a mod replaces with its own.
//!
//! A mod is a folder laid out as the root of an SD card for Riivolution: `riivolution/*.xml`
//! (each a `<wiidisc version="1">` with its options and patches) and the files they name, and
//! optionally `riivolution/config/SB4E.xml`, the choices made in Riivolution or Dolphin. Without
//! that file every option takes its first choice: turning a mod on means playing it.
//!
//! What is applied: `<file disc= external=>` and `<folder disc= external= recursive=>` that
//! replace whole files the disc has. Not applied, and said in the log: parts of a file
//! (`offset`, `fileoffset`, `length`), files the disc does not have (`create`), patches to the
//! game's memory (`<memory>`: the game is native code here, not the disc's) and saves
//! (`<savegame>`). Most of the game's mods replace files, which is all they need.
//!
//! The reading of the XML follows twoxy's `runtime/include/hle/riivolution_contract.h`
//! (github.com/adriadam10/twoxy, GPL-3.0, commit ec226e8), itself a port of Dolphin's
//! `Source/Core/DiscIO/RiivolutionParser.cpp` and the path rules of its `RiivolutionPatcher.cpp`
//! (dolphin-emu/dolphin, GPL-2.0-or-later).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One disc file and the file of a mod that the game reads in its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Replacement {
    /// Its path in the disc's file tree, as [`sb4_disc::Fst`] gives it (`StageData/X/X.arc`).
    pub disc: String,
    pub host: PathBuf,
}

/// What the mods given replace, the last one first where two replace the same file, and what
/// of them could not be applied, in words for the log.
#[derive(Debug, Default)]
pub struct Applied {
    pub replacements: Vec<Replacement>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct Patch {
    id: String,
    root: String,
    files: Vec<FilePatch>,
    folders: Vec<FolderPatch>,
    others: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct FilePatch {
    disc: String,
    external: String,
    create: bool,
    partial: bool,
}

#[derive(Debug, Default, Clone)]
struct FolderPatch {
    disc: String,
    external: String,
    create: bool,
    recursive: bool,
}

#[derive(Debug, Default)]
struct Choice {
    patches: Vec<(String, HashMap<String, String>)>,
}

#[derive(Debug, Default)]
struct OptionNode {
    id: String,
    /// Section name and option name: Riivolution's id for an option without one.
    full_name: String,
    /// 1-based; 0 is off.
    selected: u32,
    choices: Vec<Choice>,
}

#[derive(Debug, Default)]
struct Disc {
    game: Option<String>,
    options: Vec<OptionNode>,
    patches: Vec<Patch>,
}

/// A number as Riivolution writes one: decimal or `0x` hexadecimal.
fn number(text: &str) -> Option<u32> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn flag(node: roxmltree::Node, name: &str, default: bool) -> bool {
    match node.attribute(name) {
        Some("true" | "1" | "yes") => true,
        Some("false" | "0" | "no") => false,
        _ => default,
    }
}

fn params(node: roxmltree::Node, mut inherited: HashMap<String, String>) -> HashMap<String, String> {
    for param in node.children().filter(|n| n.has_tag_name("param")) {
        inherited.insert(param.attribute("name").unwrap_or("").to_string(), param.attribute("value").unwrap_or("").to_string());
    }
    inherited
}

fn parse(xml: &str) -> Option<Disc> {
    let document = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let root = document.root_element();
    if !root.has_tag_name("wiidisc") || root.attribute("version").and_then(number) != Some(1) {
        return None;
    }
    let default_root = root.attribute("root").unwrap_or("").to_string();
    let mut disc = Disc::default();
    for node in root.children().filter(roxmltree::Node::is_element) {
        match node.tag_name().name() {
            "id" => disc.game = node.attribute("game").map(str::to_string),
            "options" => {
                for section in node.children().filter(|n| n.has_tag_name("section")) {
                    let section_name = section.attribute("name").unwrap_or("");
                    for option in section.children().filter(|n| n.has_tag_name("option")) {
                        let option_params = params(option, HashMap::new());
                        let choices = option
                            .children()
                            .filter(|n| n.has_tag_name("choice"))
                            .map(|choice| {
                                let choice_params = params(choice, option_params.clone());
                                let patches = choice
                                    .children()
                                    .filter(|n| n.has_tag_name("patch"))
                                    .map(|p| (p.attribute("id").unwrap_or("").to_string(), params(p, choice_params.clone())))
                                    .collect();
                                Choice { patches }
                            })
                            .collect();
                        disc.options.push(OptionNode {
                            id: option.attribute("id").unwrap_or("").to_string(),
                            full_name: format!("{section_name}{}", option.attribute("name").unwrap_or("")),
                            selected: option.attribute("default").and_then(number).unwrap_or(0),
                            choices,
                        });
                    }
                }
            }
            "patch" => {
                let mut patch = Patch {
                    id: node.attribute("id").unwrap_or("").to_string(),
                    root: node.attribute("root").filter(|r| !r.is_empty()).unwrap_or(&default_root).to_string(),
                    ..Patch::default()
                };
                for item in node.children().filter(roxmltree::Node::is_element) {
                    let text = |name: &str| item.attribute(name).unwrap_or("").to_string();
                    match item.tag_name().name() {
                        "file" => patch.files.push(FilePatch {
                            disc: text("disc"),
                            external: text("external"),
                            create: flag(item, "create", false),
                            partial: ["offset", "fileoffset", "length"].iter().any(|a| item.attribute(*a).and_then(number).is_some_and(|n| n != 0)),
                        }),
                        "folder" => patch.folders.push(FolderPatch {
                            disc: text("disc"),
                            external: text("external"),
                            create: flag(item, "create", false),
                            recursive: flag(item, "recursive", true),
                        }),
                        other => patch.others.push(other.to_string()),
                    }
                }
                disc.patches.push(patch);
            }
            _ => {}
        }
    }
    Some(disc)
}

/// The choices of `riivolution/config/<id>.xml`: option id and choice.
fn parse_config(xml: &str) -> Option<Vec<(String, u32)>> {
    let document = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let root = document.root_element();
    if !root.has_tag_name("riivolution") || root.attribute("version").and_then(number) != Some(2) {
        return None;
    }
    Some(
        root.children()
            .filter(|n| n.has_tag_name("option"))
            .map(|n| (n.attribute("id").unwrap_or("").to_string(), n.attribute("default").and_then(number).unwrap_or(0)))
            .collect(),
    )
}

/// `{$name}` in `text` replaced by its value.
fn fill(text: &str, values: &[(String, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'outer: while !rest.is_empty() {
        for (name, value) in values {
            if let Some(after) = rest.strip_prefix(name.as_str()) {
                out.push_str(value);
                rest = after;
                continue 'outer;
            }
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The patches the choices turn on, with their `{$…}` filled in.
fn chosen(disc: &Disc, game_id: &str) -> Vec<Patch> {
    let mut out = Vec::new();
    for option in &disc.options {
        let Some(choice) = option.selected.checked_sub(1).and_then(|i| option.choices.get(i as usize)) else {
            continue;
        };
        for (id, params) in &choice.patches {
            let Some(patch) = disc.patches.iter().find(|p| &p.id == id) else { continue };
            let mut values = vec![
                ("{$__gameid}".to_string(), game_id.get(..3).unwrap_or("").to_string()),
                ("{$__region}".to_string(), game_id.get(3..4).unwrap_or("").to_string()),
                ("{$__maker}".to_string(), game_id.get(4..6).unwrap_or("").to_string()),
            ];
            values.extend(params.iter().map(|(k, v)| (format!("{{${k}}}"), v.clone())));
            let mut patch = patch.clone();
            patch.root = fill(&patch.root, &values);
            for file in &mut patch.files {
                file.disc = fill(&file.disc, &values);
                file.external = fill(&file.external, &values);
            }
            for folder in &mut patch.folders {
                folder.disc = fill(&folder.disc, &values);
                folder.external = fill(&folder.external, &values);
            }
            out.push(patch);
        }
    }
    out
}

/// A path the XML gives, inside the mod's folder: from the mod's root when it starts with `/`,
/// else from the patch's root. `None` when it would leave the folder or uses `\`.
fn inside(sd_root: &Path, patch_root: &Path, path: &str) -> Option<PathBuf> {
    if path.contains('\\') {
        return None;
    }
    let mut out = if path.starts_with('/') { sd_root.to_path_buf() } else { patch_root.to_path_buf() };
    let floor = sd_root.components().count();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if out.components().count() <= floor || !out.pop() {
                    return None;
                }
            }
            part => out.push(part),
        }
    }
    Some(out)
}

/// `path` as it is on the disk, its parts found in any letter case: Riivolution reads an SD
/// card (FAT, where case does not matter) and mods are made on Windows, so the XML may write
/// `Mod/Files` for a folder `mod/files`. As given, where nothing matches.
/// Two folders whose names differ only in case (`Music` and `music`, made on a disk that tells
/// them apart) are one on the SD card: every one is looked in, the name as written first.
fn on_disk(path: &Path) -> PathBuf {
    if path.exists() {
        return path.to_path_buf();
    }
    let parts: Vec<_> = path.components().collect();
    // The root (and the drive, on Windows) as given; below it, each part in any case.
    let from = parts.iter().take_while(|c| matches!(c, std::path::Component::Prefix(_) | std::path::Component::RootDir)).count();
    let start: PathBuf = parts[..from].iter().collect();
    found_in(&start, &parts[from..]).unwrap_or_else(|| path.to_path_buf())
}

fn found_in(dir: &Path, rest: &[std::path::Component]) -> Option<PathBuf> {
    let Some((part, rest)) = rest.split_first() else { return Some(dir.to_path_buf()) };
    let wanted = part.as_os_str().to_string_lossy().to_lowercase();
    let mut matches: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().to_lowercase() == wanted)
        .map(|e| e.path())
        .collect();
    matches.sort_by_key(|p| p.file_name() != Some(part.as_os_str()));
    matches.into_iter().find_map(|candidate| {
        if rest.is_empty() {
            Some(candidate)
        } else {
            found_in(&candidate, rest)
        }
    })
}

/// The disc's files, found as Riivolution finds the file a patch names.
struct DiscFiles<'a> {
    /// By the whole path, in lower case.
    by_path: HashMap<String, &'a String>,
    /// By the file's name alone, in lower case: the first in the table's order.
    by_name: HashMap<String, &'a String>,
}

impl<'a> DiscFiles<'a> {
    fn new(files: &'a [String], skipped: &mut Vec<String>) -> DiscFiles<'a> {
        let mut by_path = HashMap::new();
        let mut by_name = HashMap::new();
        for file in files {
            if let Some(other) = by_path.insert(file.to_lowercase(), file) {
                skipped.push(format!("the disc has {other} and {file}, which differ only in case: a mod replaces the second"));
            }
            let name = file.rsplit('/').next().unwrap_or(file).to_lowercase();
            by_name.entry(name).or_insert(file);
        }
        DiscFiles { by_path, by_name }
    }

    /// The file `disc` names: from the top of the tree when it starts with `/`, else the first
    /// file with that name anywhere (Dolphin's `ApplyFilePatchToFST`). Any letter case.
    fn find(&self, disc: &str) -> Option<&'a String> {
        match disc.strip_prefix('/') {
            Some(path) => self.by_path.get(&path.to_lowercase()).copied(),
            None => self.by_name.get(&disc.to_lowercase()).copied(),
        }
    }
}

/// A folder patch's disc path and a name in it, joined as Dolphin's `ApplyFolderPatchToFST`
/// does: an empty `disc` keeps names alone, which then match a file by its name anywhere.
fn join_disc(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        return name.to_string();
    }
    format!("{}/{}", dir.strip_suffix('/').unwrap_or(dir), name.strip_prefix('/').unwrap_or(name))
}

/// The files the mods replace. `mods` are the mods' folders in order of precedence, the first
/// winning; `disc_files` the disc's file paths, which a replacement must name (in any case).
pub fn apply(mods: &[PathBuf], game_id: &str, disc_files: &[String]) -> Applied {
    let mut applied = Applied::default();
    let disc_files = DiscFiles::new(disc_files, &mut applied.skipped);
    let mut chosen_by_disc: HashMap<String, PathBuf> = HashMap::new();
    // Later mods first, so that earlier ones overwrite what they replace.
    for sd_root in mods.iter().rev() {
        let name = sd_root.file_name().map_or_else(|| sd_root.display().to_string(), |n| n.to_string_lossy().into_owned());
        let xml_dir = on_disk(&sd_root.join("riivolution"));
        let config = std::fs::read_to_string(on_disk(&xml_dir.join("config").join(format!("{}.xml", game_id.get(..4).unwrap_or(game_id)))))
            .ok()
            .and_then(|text| parse_config(&text));
        let mut xmls: Vec<PathBuf> = std::fs::read_dir(&xml_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) && p.is_file())
            .collect();
        xmls.sort();
        if xmls.is_empty() {
            applied.skipped.push(format!("{name}: no riivolution/*.xml"));
        }
        for xml in xmls {
            let Some(mut disc) = std::fs::read_to_string(&xml).ok().and_then(|text| parse(&text)) else {
                applied.skipped.push(format!("{name}: {} is not a Riivolution file", xml.display()));
                continue;
            };
            if disc.game.as_ref().is_some_and(|g| !game_id.starts_with(g.as_str())) {
                continue;
            }
            for option in &mut disc.options {
                let id = if option.id.is_empty() { &option.full_name } else { &option.id };
                match &config {
                    Some(config) => {
                        if let Some((_, choice)) = config.iter().find(|(c, _)| c == id) {
                            option.selected = *choice;
                        }
                    }
                    None if option.selected == 0 && !option.choices.is_empty() => option.selected = 1,
                    None => {}
                }
            }
            for patch in chosen(&disc, game_id) {
                let Some(patch_root) = inside(sd_root, &xml_dir, &patch.root) else {
                    applied.skipped.push(format!("{name}: patch {}, whose root {} leaves the mod's folder", patch.id, patch.root));
                    continue;
                };
                for other in &patch.others {
                    applied.skipped.push(format!("{name}: <{other}> in patch {}", patch.id));
                }
                for file in &patch.files {
                    let Some(host) = inside(sd_root, &patch_root, &file.external).map(|p| on_disk(&p)) else {
                        applied.skipped.push(format!("{name}: {} leaves the mod's folder", file.external));
                        continue;
                    };
                    let target = &file.disc;
                    if file.partial {
                        applied.skipped.push(format!("{name}: part of {target}"));
                    } else if target.eq_ignore_ascii_case("main.dol") {
                        applied.skipped.push(format!("{name}: main.dol (the game is native code here)"));
                    } else if let Some(disc_name) = disc_files.find(target) {
                        if host.is_file() {
                            chosen_by_disc.insert(disc_name.clone(), host);
                        } else {
                            applied.skipped.push(format!("{name}: {} for {target} is not in the mod", file.external));
                        }
                    } else if file.create {
                        applied.skipped.push(format!("{name}: new file {target}"));
                    } else {
                        applied.skipped.push(format!("{name}: {target} is not on the disc"));
                    }
                }
                for folder in &patch.folders {
                    let Some(host_dir) = inside(sd_root, &patch_root, &folder.external).map(|p| on_disk(&p)) else {
                        applied.skipped.push(format!("{name}: {} leaves the mod's folder", folder.external));
                        continue;
                    };
                    if !host_dir.is_dir() {
                        applied.skipped.push(format!("{name}: folder {} is not in the mod", folder.external));
                        continue;
                    }
                    let mut stack = vec![(host_dir, folder.disc.clone())];
                    while let Some((dir, under)) = stack.pop() {
                        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                            let target = join_disc(&under, &entry.file_name().to_string_lossy());
                            let path = entry.path();
                            if path.is_dir() {
                                if folder.recursive {
                                    stack.push((path, target));
                                }
                            } else if let Some(disc_name) = disc_files.find(&target) {
                                chosen_by_disc.insert(disc_name.clone(), path);
                            } else if folder.create {
                                applied.skipped.push(format!("{name}: new file {target}"));
                            } else {
                                applied.skipped.push(format!("{name}: {target} is not on the disc"));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut replacements: Vec<Replacement> = chosen_by_disc.into_iter().map(|(disc, host)| Replacement { disc, host }).collect();
    replacements.sort_by(|a, b| a.disc.cmp(&b.disc));
    applied.replacements = replacements;
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    const XML: &str = r#"<?xml version="1.0"?>
<wiidisc version="1" root="/Mod">
  <id game="SB4" />
  <options>
    <section name="Mod">
      <option name="Enabled" id="on">
        <choice name="Yes"><patch id="files" /></choice>
      </option>
      <option name="Music">
        <param name="which" value="a" />
        <choice name="A"><patch id="music" /></choice>
        <choice name="B"><patch id="music"><param name="which" value="b" /></patch></choice>
      </option>
    </section>
  </options>
  <patch id="files">
    <folder external="files" disc="/" />
    <file external="extra/new.arc" disc="/StageData/New/New.arc" create="true" />
    <memory offset="0x80001000" value="60000000" />
  </patch>
  <patch id="music">
    <file external="music/{$which}.brstm" disc="/AudioRes/Stream/Title.brstm" />
  </patch>
</wiidisc>"#;

    #[test]
    fn a_mod_replaces_the_files_its_choices_name() {
        let dir = std::env::temp_dir().join(format!("sb4-riivolution-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let one = dir.join("one");
        write(&one.join("riivolution/mod.xml"), XML);
        write(&one.join("Mod/files/StageData/Sky/SkyMap.arc"), "map");
        write(&one.join("Mod/files/ObjectData/notondisc.arc"), "x");
        write(&one.join("Mod/Music/a.brstm"), "a");
        write(&one.join("Mod/music/b.brstm"), "b");
        let disc = vec!["StageData/Sky/SkyMap.arc".to_string(), "AudioRes/Stream/Title.brstm".to_string()];

        let applied = apply(std::slice::from_ref(&one), "SB4E01", &disc);
        let got: Vec<(&str, PathBuf)> = applied.replacements.iter().map(|r| (r.disc.as_str(), r.host.clone())).collect();
        assert_eq!(
            got,
            vec![("AudioRes/Stream/Title.brstm", one.join("Mod/Music/a.brstm")), ("StageData/Sky/SkyMap.arc", one.join("Mod/files/StageData/Sky/SkyMap.arc"))],
            "{:?}",
            applied.skipped
        );
        assert!(applied.skipped.iter().any(|s| s.contains("<memory>")), "{:?}", applied.skipped);
        assert!(applied.skipped.iter().any(|s| s.contains("new file /StageData/New/New.arc")), "{:?}", applied.skipped);
        assert!(applied.skipped.iter().any(|s| s.contains("/ObjectData/notondisc.arc is not on the disc")), "{:?}", applied.skipped);

        // The choices remembered: music B, and the files off.
        write(&one.join("riivolution/config/SB4E.xml"), r#"<riivolution version="2"><option id="on" default="0"/><option id="ModMusic" default="2"/></riivolution>"#);
        let applied = apply(std::slice::from_ref(&one), "SB4E01", &disc);
        assert_eq!(applied.replacements, vec![Replacement { disc: "AudioRes/Stream/Title.brstm".into(), host: one.join("Mod/music/b.brstm") }]);

        // Another mod for another game changes nothing; the first mod wins over a later one.
        let two = dir.join("two");
        write(&two.join("riivolution/mod.xml"), &XML.replace("SB4", "RMG").replace("/Mod", "/Two"));
        write(&two.join("Two/music/b.brstm"), "b2");
        assert_eq!(apply(&[one.clone(), two.clone()], "SB4E01", &disc).replacements, applied.replacements);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_without_its_folder_replaces_the_first_file_of_that_name() {
        let dir = std::env::temp_dir().join(format!("sb4-riivolution-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let one = dir.join("one");
        write(
            &one.join("riivolution/mod.xml"),
            r#"<wiidisc version="1" root="/m">
  <options><section name="S"><option name="O"><choice name="Y"><patch id="p" /></choice></option></section></options>
  <patch id="p">
    <file external="map.arc" disc="skymap.arc" />
    <folder external="loose" disc="" />
    <file external="missing.arc" disc="/ObjectData/A.arc" />
    <file external="x.dol" disc="main.dol" />
  </patch>
  <patch id="q" root="/../outside"><file external="a" disc="/ObjectData/A.arc" /></patch>
</wiidisc>"#,
        );
        write(&one.join("m/map.arc"), "map");
        write(&one.join("m/loose/Title.brstm"), "t");
        write(&one.join("m/x.dol"), "x");
        let disc = vec![
            "AudioRes/Stream/Title.brstm".to_string(),
            "ObjectData/A.arc".to_string(),
            "StageData/Sky/SkyMap.arc".to_string(),
            "StageData/Sky2/SkyMap.arc".to_string(),
        ];
        let applied = apply(std::slice::from_ref(&one), "SB4E01", &disc);
        assert_eq!(
            applied.replacements,
            vec![
                Replacement { disc: "AudioRes/Stream/Title.brstm".into(), host: one.join("m/loose/Title.brstm") },
                Replacement { disc: "StageData/Sky/SkyMap.arc".into(), host: one.join("m/map.arc") },
            ]
        );
        assert!(applied.skipped.iter().any(|s| s.contains("missing.arc for /ObjectData/A.arc is not in the mod")), "{:?}", applied.skipped);
        assert!(applied.skipped.iter().any(|s| s.contains("main.dol")), "{:?}", applied.skipped);

        // A patch whose root leaves the mod is not applied, and said.
        let xml = std::fs::read_to_string(one.join("riivolution/mod.xml")).unwrap().replace(r#"<patch id="p" />"#, r#"<patch id="q" />"#);
        write(&one.join("riivolution/mod.xml"), &xml);
        let applied = apply(std::slice::from_ref(&one), "SB4E01", &disc);
        assert!(applied.replacements.is_empty());
        assert!(applied.skipped.iter().any(|s| s.contains("root /../outside leaves the mod's folder")), "{:?}", applied.skipped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_paths_join_as_dolphin_joins_them() {
        assert_eq!(join_disc("", "a.arc"), "a.arc");
        assert_eq!(join_disc("/", "StageData"), "/StageData");
        assert_eq!(join_disc("/StageData/", "X"), "/StageData/X");
    }

    #[test]
    fn paths_stay_inside_the_mod() {
        let sd = Path::new("/sd");
        assert_eq!(inside(sd, Path::new("/sd/riivolution"), "../Mod/a"), Some(PathBuf::from("/sd/Mod/a")));
        assert_eq!(inside(sd, Path::new("/sd/x"), "/Mod/./a"), Some(PathBuf::from("/sd/Mod/a")));
        assert_eq!(inside(sd, Path::new("/sd"), "../../etc/passwd"), None);
        assert_eq!(inside(sd, Path::new("/sd"), "a\\b"), None);
    }

    #[test]
    fn numbers_and_values() {
        assert_eq!(number("0x10"), Some(16));
        assert_eq!(number("12"), Some(12));
        assert_eq!(fill("a/{$x}/{$__gameid}", &[("{$x}".into(), "1".into()), ("{$__gameid}".into(), "SB4".into())]), "a/1/SB4");
    }
}
