//! Test the same compiler and game entry point without Android hardware.
use std::process::ExitCode;
fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--build-phone")) {
        let Some(root) = args.next() else {
            eprintln!("Give the path to a staging copy of the extracted game.");
            return ExitCode::FAILURE;
        };
        return match sb4_interp::mobile::build(std::path::Path::new(&root)) {
            Ok(count) => {
                println!("Built {count} instructions");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        };
    }
    faceship_engine::main()
}
