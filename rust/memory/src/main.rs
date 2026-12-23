#![forbid(unsafe_code)]
use std::{io, process::ExitCode};

fn main() -> ExitCode {
    if std::env::args_os().len() != 1 || io::IsTerminal::is_terminal(&io::stdin()) {
        eprintln!("usage: wulu-memory < events.jsonl");
        return ExitCode::from(2);
    }
    match wulu_memory::read(io::stdin().lock()) {
        Ok(report) => {
            if serde_json::to_writer(io::stdout().lock(), &report.summary()).is_err() {
                return ExitCode::from(2);
            }
            if report.issues.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(code) => {
            eprintln!("{code}");
            ExitCode::from(2)
        }
    }
}
