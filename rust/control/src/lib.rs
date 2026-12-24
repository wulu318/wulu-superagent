#![deny(unsafe_code)]
pub mod agent;
pub mod archive;
mod desktop;
pub mod snapshot;
#[cfg(all(windows, target_arch = "x86_64"))]
pub use desktop::gui::run_window;
// A single trusted host owns this pipe. Never expose its commands to model output.
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read, Write};

#[derive(Debug, PartialEq, Eq, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Observe,
    Confirm,
    Launch,
    Verify,
    Paused,
    Manual,
    Done,
    Stopped,
    Unverified,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    Start { app: String },
    Seen { seq: u32, present: bool },
    Allow { seq: u32 },
    Launched { seq: u32 },
    Pause,
    Takeover,
    Resume,
    Stop,
}
#[derive(Serialize)]
struct Task {
    app: String,
    seq: u32,
    phase: Phase,
    progress: u8,
    attempted: bool,
}
impl Task {
    fn start(app: String) -> Option<Self> {
        let app = app.to_ascii_lowercase();
        if app.len() > 96
            || !app.ends_with(".exe")
            || !app.as_bytes()[0].is_ascii_alphanumeric()
            || !app
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return None;
        }
        Some(Self {
            app,
            seq: 1,
            phase: Phase::Observe,
            progress: 0,
            attempted: false,
        })
    }
    fn step(&mut self, input: Input) -> bool {
        use Phase::*;
        if matches!(self.phase, Done | Stopped | Unverified) {
            return false;
        }
        let next = match (self.phase, input) {
            (_, Input::Stop) => Stopped,
            (_, Input::Takeover) => Manual,
            (Observe | Confirm | Launch | Verify, Input::Pause) => Paused,
            (Paused | Manual, Input::Resume) => {
                if self.attempted {
                    Verify
                } else {
                    Observe
                }
            }
            (Observe | Verify, Input::Seen { seq, present }) if seq == self.seq => {
                if present {
                    Done
                } else if self.attempted {
                    Unverified
                } else {
                    Confirm
                }
            }
            (Confirm, Input::Seen { seq, present: true }) if seq == self.seq => Done,
            (Confirm, Input::Allow { seq }) if seq == self.seq => {
                self.attempted = true;
                Launch
            }
            (Launch, Input::Launched { seq }) if seq == self.seq => Verify,
            _ => return false,
        };
        self.seq += 1;
        self.phase = next;
        self.progress = match next {
            Observe => 0,
            Confirm | Launch => 1,
            Verify | Unverified => 2,
            Done => 3,
            _ => self.progress,
        };
        true
    }
}
fn run() -> io::Result<()> {
    let mut task: Option<Task> = None;
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    for _ in 0..256 {
        let mut line = Vec::new();
        if input.by_ref().take(1025).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.len() > 1024 || !line.ends_with(b"\n") {
            break;
        }
        let Ok(event) = serde_json::from_slice::<Input>(&line) else {
            break;
        };
        match (&mut task, event) {
            (None, Input::Start { app }) => {
                task = Task::start(app);
                if task.is_none() {
                    break;
                }
            }
            (Some(t), ev) => {
                if !t.step(ev) {
                    break;
                }
            }
            _ => break,
        }
        serde_json::to_writer(&mut out, &task)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Err(io::ErrorKind::InvalidData.into())
}
pub fn cli() {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [] => run(),
        [mode] if mode == "--desktop" => desktop::native(),
        [mode] if mode == "--dry-run" => desktop::simulate(),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    };
    if result.is_err() {
        eprintln!("control rejected");
        std::process::exit(2)
    }
}

#[cfg(test)]
mod tests {
    use super::{Input::*, Phase::*, Task};
    fn task() -> Task {
        Task::start("Notes.exe".into()).unwrap()
    }
    #[test]
    fn skip_existing() {
        let mut t = task();
        assert!(t.step(Seen {
            seq: 1,
            present: true
        }));
        assert_eq!(t.phase, Done);
        assert!(!t.attempted);
        assert!(!t.step(Resume));
    }
    #[test]
    fn takeover_invalidates_approval() {
        let mut t = task();
        assert!(t.step(Seen {
            seq: 1,
            present: false
        }));
        assert!(t.step(Takeover));
        assert!(!t.step(Allow { seq: 2 }));
        assert!(t.step(Resume));
        assert_eq!(t.phase, Observe);
        assert!(t.step(Seen {
            seq: 4,
            present: false
        }));
        assert!(!t.step(Allow { seq: 2 }));
    }
    #[test]
    fn never_repeat_uncertain_launch() {
        let mut t = task();
        assert!(t.step(Seen {
            seq: 1,
            present: false
        }));
        assert!(t.step(Allow { seq: 2 }));
        assert!(t.step(Pause));
        assert!(t.step(Resume));
        assert_eq!(t.phase, Verify);
        assert!(t.step(Seen {
            seq: 5,
            present: false
        }));
        assert_eq!(t.phase, Unverified);
        assert!(!t.step(Resume));
    }
    #[test]
    fn verify_after_launch() {
        let mut t = task();
        assert!(t.step(Seen {
            seq: 1,
            present: false
        }));
        assert!(t.step(Allow { seq: 2 }));
        assert!(t.step(Launched { seq: 3 }));
        assert!(t.step(Seen {
            seq: 4,
            present: true
        }));
        assert_eq!(t.phase, Done);
    }
    #[test]
    fn stop_is_terminal() {
        let mut t = task();
        assert!(t.step(Stop));
        assert!(!t.step(Resume));
        assert!(!t.step(Seen {
            seq: 1,
            present: false
        }));
    }
    #[test]
    fn deny_paths_and_arguments() {
        for v in ["", "x.exe /c", "../x.exe", "C:\\x.exe", "x\n.exe", "x"] {
            assert!(Task::start(v.into()).is_none())
        }
    }
}
