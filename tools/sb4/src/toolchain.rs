//! Linux with no C compiler and no way to install one without a password (SteamOS, whose system is
//! read-only and put back by every update): a C toolchain of Starship's own, in Starship's folder.
//!
//! Zig's release for the PC, from ziglang.org and checked against the checksum ziglang.org lists
//! for it, is a clang with its own linker and glibc's headers. Setup unpacks it in
//! `build-tools/zig`, and writes small programs beside it in `build-tools/bin`, under the names the
//! build looks for: `cc` and `c++` (Zig's clang, for an older glibc than the PC's so that what it
//! makes runs here), `ar` and `ranlib`, and a `pkg-config` that knows only libudev (the system's
//! own `libudev.so.1`, linked through `build-tools/lib`), the one library the build links that it
//! does not build itself. The build puts `build-tools/bin` first on its programs' path when it is
//! there (`find`). Nothing outside the folder is touched, so no password is needed, and setup
//! removes the whole folder once the build is done.

use crate::AnyResult;
use crate::build::command;
use std::path::{Path, PathBuf};

/// The folder in Starship's folder.
pub const DIR: &str = "build-tools";

/// Zig's release that is fetched: one that builds Rust's C dependencies well (as cargo-zigbuild
/// uses it).
const ZIG_VERSION: &str = "0.14.1";

/// ziglang.org's list of its releases, with each file's address and checksum.
const INDEX: &str = "https://ziglang.org/download/index.json";

/// The newest glibc the toolchain builds for: what it makes then runs on that glibc and every
/// newer one. The PC's own is used when it is older.
const NEWEST_GLIBC: (u32, u32) = (2, 38);

/// The oldest glibc the toolchain builds for, where the PC's cannot be read.
const OLDEST_GLIBC: (u32, u32) = (2, 33);

/// The folder of the toolchain's programs for a build started in `dir`: Starship's folder, its
/// `game`, or a folder below `tools`, when the toolchain is there.
pub fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().take(3).map(|d| d.join(DIR).join("bin")).find(|bin| bin.join("cc").is_file())
}

/// A file's address and SHA-256 in ziglang.org's list (`index.json`), for `version` on `host`
/// (`x86_64-linux`): read by hand, as the list is all this program reads of JSON.
pub fn zig_release(index: &str, version: &str, host: &str) -> Option<(String, String)> {
    let after_version = &index[index.find(&format!("\"{version}\""))?..];
    let after_host = &after_version[after_version.find(&format!("\"{host}\""))?..];
    let entry = &after_host[..after_host.find('}')?];
    let field = |name: &str| -> Option<String> {
        let rest = &entry[entry.find(&format!("\"{name}\""))? + name.len() + 2..];
        let rest = &rest[rest.find('"')? + 1..];
        Some(rest[..rest.find('"')?].to_string())
    };
    Some((field("tarball")?, field("shasum")?))
}

/// The glibc version `getconf GNU_LIBC_VERSION` gives (`glibc 2.41`).
pub fn glibc_version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.split_whitespace().nth(1)?.split('.');
    Some((numbers.next()?.parse().ok()?, numbers.next()?.trim().parse().ok()?))
}

/// The glibc the toolchain builds for on this PC.
fn target_glibc() -> (u32, u32) {
    let here = command("getconf").arg("GNU_LIBC_VERSION").output().ok().and_then(|out| glibc_version(&String::from_utf8_lossy(&out.stdout)));
    here.map_or(OLDEST_GLIBC, |v| v.min(NEWEST_GLIBC))
}

/// `text` quoted for sh.
fn quoted(text: &Path) -> String {
    format!("'{}'", text.to_string_lossy().replace('\'', "'\\''"))
}

/// The `cc` (or `c++`) program: Zig's clang, for x86-64 Linux with `glibc`, without the few
/// arguments rustc and the cc crate give that Zig does not take (as cargo-zigbuild leaves them
/// out). Linking lets the system's libraries (libudev) need a newer glibc than the one built for.
pub fn compiler_script(zig: &Path, cache: &Path, driver: &str, glibc: (u32, u32)) -> String {
    format!(
        r#"#!/bin/sh
# Starship's C compiler where the system has none: Zig's (`zig {driver}`), written by setup.
export ZIG_GLOBAL_CACHE_DIR={cache} ZIG_LOCAL_CACHE_DIR={cache}
# Asked only what it is: clang does not take a glibc version in the target it is told for that.
case "$*" in --version|-v|-dumpversion|-dumpmachine|-dumpfullversion) exec {zig} {driver} "$@" ;; esac
link=yes
for arg do
  shift
  case "$arg" in
    --target=*|-fuse-ld=*|-B*|-Wl,-O1|-Wl,--no-undefined-version|-Wl,-znostart-stop-gc|-Wl,-z,nostart-stop-gc) continue ;;
    -lgcc_s) set -- "$@" -lunwind; continue ;;
    -c|-E|-S|-M|-MM) link=no ;;
  esac
  set -- "$@" "$arg"
done
if [ "$link" = yes ]; then set -- "$@" -Wl,--allow-shlib-undefined; fi
exec {zig} {driver} -target x86_64-linux-gnu.{major}.{minor} "$@"
"#,
        zig = quoted(zig),
        cache = quoted(cache),
        major = glibc.0,
        minor = glibc.1,
    )
}

/// `ar` or `ranlib`: Zig's.
pub fn tool_script(zig: &Path, tool: &str) -> String {
    format!("#!/bin/sh\n# Starship's {tool}, Zig's, written by setup.\nexec {} {tool} \"$@\"\n", quoted(zig))
}

/// `pkg-config`, knowing libudev only: other libraries the build asks after are not there, and it
/// builds its own of each.
pub fn pkg_config_script(lib: &Path) -> String {
    format!(
        r#"#!/bin/sh
# Starship's pkg-config, written by setup: it knows libudev (the system's) and nothing else.
found=no
for arg do
  case "$arg" in
    libudev|libudev\ *) found=yes ;;
    -*|*[\<\>=]*|[0-9]*) ;;
    *) exit 1 ;;
  esac
done
[ "$found" = yes ] || exit 1
for arg do
  case "$arg" in
    --libs) echo "-L"{lib}" -ludev" ;;
    --modversion) echo 1 ;;
  esac
done
exit 0
"#,
        lib = quoted(lib),
    )
}

/// The system's `libudev.so.1`.
fn system_libudev() -> Option<PathBuf> {
    ["/usr/lib", "/usr/lib64", "/lib", "/usr/lib/x86_64-linux-gnu", "/lib/x86_64-linux-gnu"]
        .iter()
        .map(|dir| Path::new(dir).join("libudev.so.1"))
        .find(|path| path.exists())
}

/// Fetches and writes the toolchain in `root`'s `build-tools`, as the module says.
pub fn install(root: &Path) -> AnyResult<()> {
    use std::os::unix::fs::PermissionsExt;
    if std::env::consts::ARCH != "x86_64" {
        return Err("Starship's own C compiler is set up for x86-64 PCs only: install your system's C compiler, then run setup again".into());
    }
    let libudev = system_libudev().ok_or("this system has no libudev.so.1, which the launcher reads gamepads through: install systemd's libudev, then run setup again")?;
    let dir = root.join(DIR);
    // Whatever was there (a toolchain stopped half-way) is made again.
    let _ = std::fs::remove_dir_all(&dir);
    let (bin, lib, cache, download) = (dir.join("bin"), dir.join("lib"), dir.join("cache"), dir.join("download"));
    for d in [&bin, &lib, &cache, &download] {
        std::fs::create_dir_all(d)?;
    }

    println!("Downloading {INDEX} ...");
    let index_file = download.join("index.json");
    sb4_kits::net::download_capped(INDEX, &index_file, 4 << 20)?;
    let index = std::fs::read_to_string(&index_file)?;
    let (url, want) = zig_release(&index, ZIG_VERSION, "x86_64-linux").ok_or(format!("ziglang.org's list has no Zig {ZIG_VERSION} for this PC"))?;
    if !url.starts_with("https://ziglang.org/") {
        return Err(format!("ziglang.org's list gives Zig {ZIG_VERSION} from somewhere else ({url}), so it was not fetched").into());
    }
    println!("Downloading {url} ...");
    let tarball = download.join("zig.tar.xz");
    sb4_kits::net::download_capped(&url, &tarball, 256 << 20)?;
    let got = {
        use sha2::{Digest, Sha256};
        Sha256::digest(std::fs::read(&tarball)?).iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    if !got.eq_ignore_ascii_case(&want) {
        return Err("Zig did not match the checksum ziglang.org gives for it, so it was not used: run setup again".into());
    }

    let unpacked = dir.join("unpacked");
    std::fs::create_dir_all(&unpacked)?;
    let ok = command("tar").arg("-xJf").arg(&tarball).arg("-C").arg(&unpacked).status().is_ok_and(|s| s.success());
    if !ok {
        return Err("Zig could not be unpacked (tar with xz): run setup again".into());
    }
    let top = std::fs::read_dir(&unpacked)?.flatten().map(|e| e.path()).find(|p| p.join("zig").is_file()).ok_or("Zig's download had no zig program in it")?;
    let zig_dir = dir.join("zig");
    std::fs::rename(&top, &zig_dir)?;
    let _ = std::fs::remove_dir_all(&unpacked);
    let _ = std::fs::remove_dir_all(&download);
    let zig = zig_dir.join("zig");

    std::os::unix::fs::symlink(&libudev, lib.join("libudev.so"))?;
    let glibc = target_glibc();
    let scripts = [
        ("cc", compiler_script(&zig, &cache, "cc", glibc)),
        ("c++", compiler_script(&zig, &cache, "c++", glibc)),
        ("ar", tool_script(&zig, "ar")),
        ("ranlib", tool_script(&zig, "ranlib")),
        ("pkg-config", pkg_config_script(&lib)),
    ];
    for (name, text) in scripts {
        let file = bin.join(name);
        std::fs::write(&file, text)?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    }
    // A program compiled, linked and run, as the build's will be.
    let (source, program) = (cache.join("check.c"), cache.join("check"));
    std::fs::write(&source, "int main(void) { return 0; }\n")?;
    let works = command(bin.join("cc")).arg(&source).arg("-o").arg(&program).status().is_ok_and(|s| s.success())
        && command(&program).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_file(&program);
    if !works {
        return Err(format!("Starship's C compiler ({}) does not start: run setup again", bin.join("cc").display()).into());
    }
    println!("C compiler: Zig {ZIG_VERSION}, for glibc {}.{}, in {}.", glibc.0, glibc.1, dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zigs_list_gives_the_file_and_its_checksum() {
        let index = r#"{"master": {"x86_64-linux": {"tarball": "https://ziglang.org/builds/x.tar.xz", "shasum": "aa", "size": "1"}},
            "0.14.1": {"date": "2025-05-21", "aarch64-linux": {"tarball": "https://ziglang.org/download/0.14.1/arm.tar.xz", "shasum": "bb", "size": "2"},
            "x86_64-linux": {"tarball": "https://ziglang.org/download/0.14.1/zig-x86_64-linux-0.14.1.tar.xz", "shasum": "cc", "size": "3"}}}"#;
        assert_eq!(
            zig_release(index, "0.14.1", "x86_64-linux"),
            Some(("https://ziglang.org/download/0.14.1/zig-x86_64-linux-0.14.1.tar.xz".into(), "cc".into()))
        );
        assert_eq!(zig_release(index, "0.15.0", "x86_64-linux"), None);
    }

    #[test]
    fn glibc_versions_are_read() {
        assert_eq!(glibc_version("glibc 2.41\n"), Some((2, 41)));
        assert_eq!(glibc_version("nothing"), None);
    }

    #[test]
    fn paths_are_quoted_for_sh() {
        assert_eq!(quoted(Path::new("/home/deck/it's here")), r"'/home/deck/it'\''s here'");
    }
}
