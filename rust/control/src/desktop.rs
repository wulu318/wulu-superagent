//! Trusted host commands only. No shell, paths, application names or document content on input.
#[cfg(all(windows, target_arch = "x86_64"))]
#[allow(unsafe_code)]
mod audit;
#[cfg(all(windows, target_arch = "x86_64"))]
#[allow(unsafe_code)]
mod chat;
#[cfg(all(windows, target_arch = "x86_64"))]
#[allow(unsafe_code)]
mod cloud;
#[cfg(all(windows, target_arch = "x86_64"))]
#[allow(unsafe_code)]
pub mod gui;
use super::{Input, Phase, Task};
use serde::Deserialize;
use std::io::{self, BufRead, Read, Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    seq: u32,
    command: Command,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Command {
    Check,
    Approve,
    Pause,
    Takeover,
    Resume,
    Stop,
}
trait Desktop {
    fn visible(&self) -> bool;
    fn launch(&mut self) -> io::Result<()>;
}
struct Fake(bool);
impl Desktop for Fake {
    fn visible(&self) -> bool {
        self.0
    }
    fn launch(&mut self) -> io::Result<()> {
        self.0 = true;
        Ok(())
    }
}
pub fn simulate() -> io::Result<()> {
    drive(Fake(false))
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn native() -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn native() -> io::Result<()> {
    drive(windows::System)
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[allow(unsafe_code)]
mod windows {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use std::{
        ffi::OsString,
        path::PathBuf,
        process::{Command, Stdio},
    };
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(buf: *mut u16, len: u32) -> u32;
    }
    pub(super) struct System;
    impl Desktop for System {
        fn visible(&self) -> bool {
            let class: Vec<_> = "Notepad\0".encode_utf16().collect();
            // SAFETY: class is NUL terminated and valid during the call. A null title matches any title.
            unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) != 0 }
        }
        fn launch(&mut self) -> io::Result<()> {
            let mut buf = [0u16; 512];
            // SAFETY: size is expressed in UTF-16 units of the writable stack buffer.
            let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
            if n == 0 || n >= buf.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let dir = PathBuf::from(OsString::from_wide(&buf[..n]));
            if !dir.is_absolute() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let _process = Command::new(dir.join("notepad.exe"))
                .current_dir(dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            Ok(())
        }
    }
}
fn apply(task: &mut Task, request: Request, desktop: &mut dyn Desktop) -> io::Result<()> {
    use Command::*;
    let seq = task.seq;
    if request.seq != seq {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let input = match request.command {
        Check if matches!(task.phase, Phase::Observe | Phase::Verify) => Input::Seen {
            seq,
            present: desktop.visible(),
        },
        Approve if task.phase == Phase::Confirm => {
            if desktop.visible() {
                Input::Seen { seq, present: true }
            } else {
                if !task.step(Input::Allow { seq }) {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                desktop.launch()?;
                Input::Launched { seq: task.seq }
            }
        }
        Pause => Input::Pause,
        Takeover => Input::Takeover,
        Resume => Input::Resume,
        Stop => Input::Stop,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    if task.step(input) {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}
fn drive(mut desktop: impl Desktop) -> io::Result<()> {
    let mut task = Task::start("notepad.exe".into()).unwrap();
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    for _ in 0..256 {
        serde_json::to_writer(&mut out, &task)?;
        out.write_all(b"\n")?;
        out.flush()?;
        if matches!(task.phase, Phase::Done | Phase::Unverified | Phase::Stopped) {
            return Ok(());
        }
        let mut line = Vec::new();
        if input.by_ref().take(257).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.len() > 256 || !line.ends_with(b"\n") {
            break;
        }
        apply(&mut task, serde_json::from_slice(&line)?, &mut desktop)?;
    }
    Err(io::ErrorKind::InvalidData.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn send(t: &mut Task, d: &mut Fake, seq: u32, command: Command) -> io::Result<()> {
        apply(t, Request { seq, command }, d)
    }
    #[test]
    fn takeover_invalidates_confirmation() {
        let mut t = Task::start("notepad.exe".into()).unwrap();
        let mut d = Fake(false);
        send(&mut t, &mut d, 1, Command::Check).unwrap();
        send(&mut t, &mut d, 2, Command::Takeover).unwrap();
        send(&mut t, &mut d, 3, Command::Resume).unwrap();
        send(&mut t, &mut d, 4, Command::Check).unwrap();
        assert!(send(&mut t, &mut d, 2, Command::Approve).is_err());
        assert!(!d.0);
        d.0 = true;
        send(&mut t, &mut d, 5, Command::Approve).unwrap();
        assert_eq!(t.phase, Phase::Done);
        assert!(!t.attempted);
    }
    #[test]
    fn host_cannot_select_program() {
        for text in [
            r#"{"seq":2,"command":"approve","app":"other.exe"}"#,
            r#"{"seq":2,"command":"launch"}"#,
        ] {
            assert!(serde_json::from_str::<Request>(text).is_err())
        }
    }
}
