//! Compiles the vendored rcheevos (`rcheevos/`, see its VERSION) into a static library.
//!
//! Left out on purpose: `rc_libretro.c` (for libretro cores), `rc_client_raintegration.c` (the
//! Windows toolkit for achievement authors) and all of `rhash/` but its MD5 (FaceShip runs one disc, whose hash is a
//! constant: see `GAME_HASH`), so `RC_CLIENT_SUPPORTS_HASH` is not defined.

use std::path::Path;

fn main() {
    let root = Path::new("rcheevos");
    let mut build = cc::Build::new();
    build.include(root.join("include")).warnings(false);
    for dir in ["src", "src/rapi", "src/rcheevos", "src/rhash"] {
        let mut files: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap_or_else(|e| panic!("rcheevos/{dir}: {e}"))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "c"))
            .collect();
        files.sort();
        build.files(files);
    }
    build.compile("rcheevos");
    println!("cargo:rerun-if-changed=rcheevos");
}
