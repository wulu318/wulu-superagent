#![forbid(unsafe_code)]
use std::{path::Path, process::ExitCode};
use wulu_control::snapshot::snapshot;
fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [flag, path] if flag == "inspect" => snapshot(Path::new(path), None),
        [flag, path, dir] if flag == "backup" => snapshot(Path::new(path), Some(Path::new(dir))),
        _ => {
            eprintln!("wulu-snapshot inspect WULU.sqlite | backup WULU.sqlite NEW_PRIVATE_DIR");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(_) => {
            eprintln!("Snapshot not verified. Do not use partial output.");
            ExitCode::from(1)
        }
    }
}
