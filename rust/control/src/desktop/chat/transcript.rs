//! Rich Edit 4.1. Only the host assigns styles. Never interpret user data as RTF.
use super::*;

// Win32 RichEdit.h CHARFORMATW and PARAFORMAT2, four-byte packing.
#[repr(C)]
#[derive(Default)]
struct Character {
    size: u32,
    mask: u32,
    effects: u32,
    height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    pitch: u8,
    face: [u16; 32],
}
#[repr(C)]
#[derive(Default)]
struct Paragraph {
    size: u32,
    mask: u32,
    numbering: u32,
    indent: i32,
    right: i32,
    offset: i32,
    alignment: u16,
    count: i16,
    tabs: [i32; 32],
    before: i32,
    after: i32,
    spacing: i32,
    style: i16,
    rule: u8,
    level: u8,
    other: [u16; 8],
}
const _: () =
    assert!(std::mem::size_of::<Character>() == 92 && std::mem::size_of::<Paragraph>() == 188);

pub(super) unsafe fn render(h: HWND, last: bool) {
    let edit = GetDlgItem(h, HISTORY);
    let mut content = vec![];
    let mut styles = vec![];
    UI.with_borrow(|u| {
        let mut line = |user: bool, s: &str, archived: bool| {
            if !content.is_empty() {
                content.push(13)
            }
            let start = content.len();
            let role = match (u.panel.is_some(), user) {
                (true, true) => "任务输入",
                (true, false) => "子智能体",
                (false, true) => "你",
                (false, false) => "伍陆",
            };
            content.extend(role.encode_utf16());
            let header = content.len();
            content.push(13);
            content.extend(s.replace("\r\n", "\n").replace('\n', "\r").encode_utf16());
            styles.push((start, header, content.len(), user, archived))
        };
        if let Some(p) = &u.panel {
            for (user, s) in &p.text.lines {
                line(*user, s, true)
            }
            return;
        }
        for (user, s) in &u.original {
            line(*user, s, true)
        }
        for (q, a) in &u.history {
            line(true, q, false);
            line(false, a, false)
        }
    });
    if content.is_empty() {
        content.extend("没有可显示的用户或助手消息".encode_utf16())
    }
    content.push(0);
    SendMessageW(edit, WM_SETREDRAW, 0, 0);
    SendMessageW(edit, WM_SETTEXT, 0, content.as_ptr() as isize);
    let select = |start: usize, end: usize| {
        SendMessageW(edit, 0xb1, start, end as isize);
    };
    for (start, header, end, user, archived) in styles {
        for is_header in [true, false] {
            if is_header {
                select(start, header)
            } else {
                select(header + 1, end)
            }
            let font = Character {
                size: std::mem::size_of::<Character>() as u32,
                mask: 0xc0000001,
                effects: u32::from(is_header),
                height: if is_header { 195 } else { 232 },
                color: if !is_header {
                    0x392d28
                } else if user {
                    0x906852
                } else if archived {
                    0xda4e67
                } else {
                    0xa64e32
                },
                ..Default::default()
            };
            let para = Paragraph {
                size: std::mem::size_of::<Paragraph>() as u32,
                mask: 0x1cb,
                alignment: if user { 2 } else { 1 },
                indent: if user { 780 } else { 30 },
                right: if user { 40 } else { 630 },
                before: if is_header && start > 0 { 210 } else { 0 },
                after: if is_header { 80 } else { 36 },
                spacing: if is_header { 295 } else { 372 },
                rule: 3,
                ..Default::default()
            };
            SendMessageW(edit, WM_USER + 68, 1, (&font as *const Character) as isize);
            SendMessageW(edit, WM_USER + 71, 0, (&para as *const Paragraph) as isize);
        }
    }
    content.pop();
    let pos = if last { content.len() } else { 0 };
    select(pos, pos);
    UI.with_borrow_mut(|u| u.shown = content);
    SendMessageW(edit, WM_SETREDRAW, 1, 0);
    SendMessageW(edit, 0xb7, 0, 0);
    InvalidateRect(edit, null(), 1);
}
