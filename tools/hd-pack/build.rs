//! Links the C++ runtime where `intel_tex_2` needs it and does not say so.
//!
//! `intel_tex_2` (the BC7/ASTC texture compressor) links a prebuilt static library of its own,
//! `libispc_texcomp_astc<target>.a`, which is C++: it refers to the C++ runtime
//! (`__gxx_personality_v0` and others) but its build script does not link one. On Windows MSVC
//! brings its own; on Linux the link fails with `undefined symbol: __gxx_personality_v0` unless
//! the GNU C++ library is linked, which is done here.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os == "linux" && env == "gnu" {
        println!("cargo:rustc-link-lib=dylib=stdc++");
    }
}
