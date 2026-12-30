//! Export the fixed bridge between the host hooks and the portable program.
//! Inputs are the public configuration and hand-written declarations only.
use std::{collections::BTreeSet, env, fmt::Write, fs, path::PathBuf};

#[path = "../../game/commit.rs"]
mod commit;

fn main() {
    commit::tell();
    println!("cargo:rustc-cfg=faceship_phone");
    println!("cargo:rerun-if-changed=../../game/sb4.cfg");
    println!("cargo:rerun-if-changed=../../game/app/src");
    let mut code =
        String::from("use sb4_runtime::{Cpu,GuestFn};\nuse sb4_interp::mobile::{at,run};\n");
    let mut hooks = vec![];
    let mut declared = BTreeSet::new();
    for line in include_str!("../../game/sb4.cfg").lines() {
        let fields = line
            .split('#')
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>();
        if let ["hook", address, name] = fields.as_slice() {
            let address = u32::from_str_radix(address, 16).unwrap();
            if declared.insert(*name) {
                writeln!(
                    code,
                    "unsafe extern \"Rust\" {{ safe fn hle_{name}(c:&mut Cpu); }}"
                )
                .unwrap();
            }
            hooks.push(format!("(at({address}),hle_{name} as GuestFn)"));
        }
    }
    writeln!(
        code,
        "pub fn hooks()->Vec<(u32,GuestFn)>{{vec![{}]}}",
        hooks.join(",")
    )
    .unwrap();
    let mut symbols = BTreeSet::new();
    for entry in fs::read_dir("../../game/app/src").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        for line in fs::read_to_string(path).unwrap().lines() {
            let Some(symbol) = line
                .trim()
                .strip_prefix("safe fn ")
                .and_then(|x| x.split_once('('))
                .map(|x| x.0)
            else {
                continue;
            };
            if symbol.starts_with("fn_") || symbol.starts_with("orig_fn_") {
                symbols.insert(symbol.to_string());
            }
        }
    }
    for symbol in symbols {
        let addr = u32::from_str_radix(symbol.rsplit('_').next().unwrap(), 16).unwrap();
        // orig_fn bypasses the hook exactly once. Subsequent calls use the dispatch table.
        let body = if symbol.starts_with("orig_") {
            format!("run(c,at({addr}))")
        } else {
            format!("c.call_indirect(at({addr}))")
        };
        writeln!(
            code,
            "#[unsafe(no_mangle)] pub fn {symbol}(c:&mut Cpu){{{body}}}"
        )
        .unwrap();
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("phone.rs"),
        code,
    )
    .unwrap();
}
