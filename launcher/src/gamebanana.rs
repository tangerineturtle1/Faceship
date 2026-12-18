//! GameBanana, where the game's mods are shared: its list of them, a mod's files, and
//! downloading one. Through GameBanana's public API (`apiv11`, no key), after twoxy's
//! `tools/mod/gamebanana.py` (github.com/adriadam10/twoxy, GPL-3.0).
//!
//! What is trusted: only files GameBanana's own scan calls `clean`, only from GameBanana's
//! hosts (also after a redirect), and only when their MD5 is the one GameBanana gives. The
//! reading of the answers is apart from the network ([`parse_list`], [`parse_files`]) and
//! tested without it.

use md5::{Digest, Md5};
use serde::Deserialize;
use ureq::ResponseExt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Super Mario Galaxy 2 on GameBanana.
pub const GAME: u64 = 6867;
const API: &str = "https://gamebanana.com/apiv11";
const USER_AGENT: &str = "Faceship launcher (+https://github.com/tangerineturtle1/Faceship)";
pub const PER_PAGE: u32 = 20;
/// The largest mod downloaded: GameBanana's own limit for a file is lower.
const MAX_DOWNLOAD: u64 = 2 << 30;

/// One mod in GameBanana's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: u64,
    pub name: String,
    pub author: String,
    pub category: String,
    pub likes: u64,
    pub views: u64,
    /// A small picture of it, on GameBanana's image host.
    pub thumbnail: Option<String>,
}

/// One downloadable file of a mod.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub md5: String,
    /// GameBanana's own scan of the file: only `clean` ones are taken.
    pub scan: String,
    pub url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Named {
    #[serde(rename = "_sName")]
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Image {
    #[serde(rename = "_sBaseUrl")]
    base: String,
    #[serde(rename = "_sFile220")]
    small: Option<String>,
    #[serde(rename = "_sFile")]
    file: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Media {
    #[serde(rename = "_aImages")]
    images: Vec<Image>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Record {
    #[serde(rename = "_idRow")]
    id: u64,
    #[serde(rename = "_sModelName")]
    model: Option<String>,
    #[serde(rename = "_sName")]
    name: String,
    #[serde(rename = "_aSubmitter")]
    submitter: Named,
    #[serde(rename = "_aRootCategory")]
    category: Named,
    #[serde(rename = "_nLikeCount")]
    likes: u64,
    #[serde(rename = "_nViewCount")]
    views: u64,
    #[serde(rename = "_aPreviewMedia")]
    media: Media,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Metadata {
    #[serde(rename = "_nRecordCount")]
    count: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    #[serde(rename = "_aMetadata")]
    metadata: Metadata,
    #[serde(rename = "_aRecords")]
    records: Vec<Record>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct FileRecord {
    #[serde(rename = "_idRow")]
    id: u64,
    #[serde(rename = "_sFile")]
    name: String,
    #[serde(rename = "_nFilesize")]
    size: u64,
    #[serde(rename = "_sMd5Checksum")]
    md5: String,
    #[serde(rename = "_sAvResult")]
    scan: String,
    #[serde(rename = "_sDownloadUrl")]
    url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Game {
    #[serde(rename = "_idRow")]
    id: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Profile {
    #[serde(rename = "_aGame")]
    game: Game,
    #[serde(rename = "_aFiles")]
    files: Vec<FileRecord>,
}

/// A page of the list, and how many mods there are in all.
pub fn parse_list(json: &str) -> Result<(Vec<Listed>, u64), String> {
    let page: Page = serde_json::from_str(json).map_err(|e| format!("GameBanana's list could not be read: {e}"))?;
    let listed = page
        .records
        .into_iter()
        .filter(|r| r.model.as_deref().is_none_or(|m| m == "Mod"))
        .map(|r| Listed {
            id: r.id,
            name: r.name,
            author: r.submitter.name,
            category: r.category.name,
            likes: r.likes,
            views: r.views,
            thumbnail: r.media.images.first().map(|i| format!("{}/{}", i.base, i.small.as_deref().unwrap_or(&i.file))),
        })
        .collect();
    Ok((listed, page.metadata.count))
}

/// A mod's files, from its profile; an error for a mod of another game.
pub fn parse_files(json: &str) -> Result<Vec<File>, String> {
    let profile: Profile = serde_json::from_str(json).map_err(|e| format!("GameBanana's page of the mod could not be read: {e}"))?;
    if profile.game.id != GAME {
        return Err("this is not a Super Mario Galaxy 2 mod".into());
    }
    Ok(profile
        .files
        .into_iter()
        .map(|f| File { id: f.id, name: f.name, size: f.size, md5: f.md5.to_ascii_lowercase(), scan: f.scan, url: f.url })
        .collect())
}

/// Whether `url` is on one of GameBanana's own hosts, over HTTPS.
fn on_gamebanana(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").split(':').next().unwrap_or("");
    host == "gamebanana.com" || host.ends_with(".gamebanana.com")
}

/// A file name of GameBanana's, safe to write: letters, digits, `.`, `-`, `_` and spaces.
fn safe_name(name: &str, id: u64) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_alphanumeric() || ".-_ ".contains(c) { c } else { '_' }).collect();
    let cleaned = cleaned.trim_start_matches('.').trim().to_string();
    if cleaned.is_empty() { format!("{id}.zip") } else { cleaned }
}

/// An agent for GameBanana: an answer of the API comes whole within a minute; a download may
/// take as long as it takes, but not a minute without a byte.
fn agent(download: bool) -> ureq::Agent {
    let minute = Some(Duration::from_secs(60));
    let config = ureq::Agent::config_builder().user_agent(USER_AGENT).timeout_connect(Some(Duration::from_secs(20)));
    let config = if download { config.timeout_recv_response(minute).timeout_per_read(minute) } else { config.timeout_recv_body(minute) };
    config.build().into()
}

fn get_text(url: &str) -> Result<String, String> {
    agent(false).get(url).call().map_err(|e| format!("GameBanana: {e}"))?.body_mut().read_to_string().map_err(|e| format!("GameBanana: {e}"))
}

/// A page of the game's mods, most downloaded first.
pub fn list(page: u32) -> Result<(Vec<Listed>, u64), String> {
    let url = format!("{API}/Mod/Index?_aFilters%5BGeneric_Game%5D={GAME}&_sSort=Generic_MostDownloaded&_nPage={page}&_nPerpage={PER_PAGE}");
    parse_list(&get_text(&url)?)
}

/// A mod's files.
pub fn files(mod_id: u64) -> Result<Vec<File>, String> {
    parse_files(&get_text(&format!("{API}/Mod/{mod_id}/ProfilePage"))?)
}

/// Downloads `file` into `folder`, checked; `progress` is told the bytes so far. The path of
/// the file written.
pub fn download(file: &File, folder: &Path, progress: impl Fn(u64)) -> Result<PathBuf, String> {
    if file.scan != "clean" {
        return Err(format!("GameBanana's scan of {} says \"{}\", not clean: it is not downloaded", file.name, file.scan));
    }
    if file.md5.is_empty() {
        return Err(format!("GameBanana gives no MD5 for {}, so it could not be checked: it is not downloaded", file.name));
    }
    let url = if file.url.is_empty() { format!("https://gamebanana.com/dl/{}", file.id) } else { file.url.clone() };
    if !on_gamebanana(&url) {
        return Err(format!("{url} is not on GameBanana: it is not downloaded"));
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let out = folder.join(safe_name(&file.name, file.id));
    let part = out.with_extension("part");
    let mut response = agent(true).get(&url).call().map_err(|e| format!("GameBanana: {e}"))?;
    // Where the redirect led: files.gamebanana.com, and nowhere else.
    let at = response.get_uri().to_string();
    if !on_gamebanana(&at) {
        return Err(format!("the download went on to {at}, not GameBanana: it is not kept"));
    }
    let result = (|| {
        let mut reader = response.body_mut().with_config().limit(MAX_DOWNLOAD).reader();
        let mut writer = std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        let mut md5 = Md5::new();
        let (mut buffer, mut done) = (vec![0u8; 1 << 16], 0u64);
        loop {
            let n = reader.read(&mut buffer).map_err(|e| format!("GameBanana: {e}"))?;
            if n == 0 {
                break;
            }
            writer.write_all(&buffer[..n]).map_err(|e| format!("{}: {e}", part.display()))?;
            md5.update(&buffer[..n]);
            done += n as u64;
            progress(done);
        }
        let got = format!("{:x}", md5.finalize());
        if !got.eq_ignore_ascii_case(&file.md5) {
            return Err(format!("{} came in damaged (its MD5 is {got}, GameBanana's {}): try again", file.name, file.md5));
        }
        writer.flush().map_err(|e| format!("{}: {e}", part.display()))?;
        drop(writer);
        std::fs::rename(&part, &out).map_err(|e| format!("{}: {e}", out.display()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map(|()| out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_page_is_read() {
        let json = r#"{"_aMetadata":{"_nRecordCount":49,"_nPerpage":20,"_bIsComplete":false},"_aRecords":[
            {"_idRow":1,"_sModelName":"Mod","_sName":"Luigi","_aSubmitter":{"_sName":"someone"},"_aRootCategory":{"_sName":"Skins"},
             "_nLikeCount":5,"_nViewCount":900,"_aPreviewMedia":{"_aImages":[{"_sBaseUrl":"https://images.gamebanana.com/img/ss/mods","_sFile":"a.jpg","_sFile220":"220-90_a.jpg"}]}},
            {"_idRow":2,"_sModelName":"Wip","_sName":"not a mod"}]}"#;
        let (listed, count) = parse_list(json).unwrap();
        assert_eq!(count, 49);
        assert_eq!(
            listed,
            vec![Listed {
                id: 1,
                name: "Luigi".into(),
                author: "someone".into(),
                category: "Skins".into(),
                likes: 5,
                views: 900,
                thumbnail: Some("https://images.gamebanana.com/img/ss/mods/220-90_a.jpg".into()),
            }]
        );
    }

    #[test]
    fn a_mods_files_are_read_and_another_games_refused() {
        let json = r#"{"_aGame":{"_idRow":6867},"_aFiles":[{"_idRow":7,"_sFile":"luigi.zip","_nFilesize":100,"_sMd5Checksum":"ABC","_sAvResult":"clean","_sDownloadUrl":"https://gamebanana.com/dl/7"}]}"#;
        let files = parse_files(json).unwrap();
        assert_eq!(files[0].md5, "abc");
        assert_eq!(files[0].scan, "clean");
        assert!(parse_files(&json.replace("6867", "297")).is_err());
    }

    #[test]
    fn only_gamebanana_and_safe_names() {
        assert!(on_gamebanana("https://gamebanana.com/dl/7"));
        assert!(on_gamebanana("https://files.gamebanana.com/mods/a.zip"));
        assert!(!on_gamebanana("http://gamebanana.com/dl/7"));
        assert!(!on_gamebanana("https://gamebanana.com.evil.example/a"));
        assert!(!on_gamebanana("https://evil.example/?gamebanana.com"));
        assert_eq!(safe_name("../../a b.zip", 7), "_.._a b.zip");
        assert_eq!(safe_name("", 7), "7.zip");
    }
}
