//! Local, user-selected event snapshot only. Return counts, never text or paths.
use super::gui::wide;
use std::{
    fs::OpenOptions,
    io::BufReader,
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{Foundation::HWND, UI::Controls::Dialogs::*};
#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}

pub(super) unsafe fn choose(h: HWND) -> Option<PathBuf> {
    pick(h, false, false)
}
pub(super) unsafe fn pick(h: HWND, archive: bool, source: bool) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let title = wide(if source {
        "选择已退出的旧版 WULU.sqlite · 创建新备份"
    } else if archive {
        "选择可信的 WULU.sqlite 独立备份 · 只读查看各智能体历史"
    } else {
        "只读检查 · 选择本地记忆事件副本（最大 32 MiB）"
    });
    let filter = wide(if archive {
        "对话备份 (*.sqlite)\0*.sqlite\0"
    } else {
        "记忆事件 (*.jsonl)\0*.jsonl\0"
    });
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        Flags: OFN_DONTADDTORECENT
            | OFN_NOCHANGEDIR
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // Dialog and backing buffers are live until the synchronous picker returns.
    if GetOpenFileNameW(&mut dialog) == 0 {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0)?;
    Some(std::ffi::OsString::from_wide(&buf[..len]).into())
}
pub(super) fn local_file(path: &Path, extension: &str) -> Option<std::fs::File> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Component::Prefix(p) = parts.next()? else {
        return None;
    };
    let Prefix::Disk(drive) = p.kind() else {
        return None;
    };
    if !path.is_absolute()
        || path.extension()? != extension
        || path.as_os_str().as_encoded_bytes()[2..].contains(&b':')
    {
        return None;
    }
    let root = [drive as u16, 58, 92, 0];
    // SAFETY: root is a NUL-terminated local drive specifier.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
        return None;
    }
    for parent in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if parent.symlink_metadata().ok()?.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    // Reject reparse points on the opened handle and decline concurrent writers.
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return None;
    }
    Some(file)
}
fn inspect(path: &Path) -> Option<String> {
    let file = local_file(path, "jsonl")?;
    if file.metadata().ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    let report = wulu_memory::read(BufReader::new(file)).ok()?;
    if !report.issues.is_empty() {
        return Some(format!(
            "发现 {} 处异常，结果不完整。未写入。",
            report.issues.len()
        ));
    }
    let summary = report.summary();
    let stats = &summary["stats"];
    Some(format!(
        "{} 条事件    ·    有效 {}    ·    墓碑 {}    ·    隔离 {}",
        stats["events"], stats["active"], stats["deleted"], stats["quarantined"]
    ))
}
pub(super) fn scan(path: PathBuf) -> String {
    inspect(&path).unwrap_or_else(|| "无法检查。请使用本地、未占用的 JSONL 副本。".into())
}

#[test]
fn reads_counts_only() {
    use std::io::Write;
    let p = std::env::temp_dir().join(format!("wulu-test-{}.jsonl", std::process::id()));
    let data = br#"{"type":"add","id":"1","memoryId":"m","ts":1,"text":"PRIVATE_VALUE"}"#;
    std::fs::File::create_new(&p)
        .unwrap()
        .write_all(data)
        .unwrap();
    let out = scan(p.clone());
    assert_eq!(std::fs::read(&p).unwrap(), data);
    std::fs::write(&p, b"PRIVATE_VALUE").unwrap();
    let malformed = scan(p.clone());
    std::fs::remove_file(p).unwrap();
    assert!(
        out.contains("1 条事件") && !out.contains("PRIVATE_VALUE"),
        "{out}"
    );
    assert!(malformed.contains("异常") && !malformed.contains("PRIVATE_VALUE"));
    assert!(inspect(Path::new(r"\\server\share\events.jsonl")).is_none());
}
