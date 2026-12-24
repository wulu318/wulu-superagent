//! Single UI thread. Handles belong to this thread. Never borrow the state across a modal dialog.
use super::*;
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const CLASS: &str = "WuluTaskWindow";
const BG: u32 = 0x21130f;
const ACTION: i32 = 101;
const PAUSE: i32 = 102;
const MANUAL: i32 = 103;
const STOP: i32 = 104;
const AUDIT: i32 = 105;
struct Window {
    task: Task,
    device: Box<dyn Desktop>,
    scale: i32,
    brush: HBRUSH,
    fonts: Vec<HFONT>,
    scan: Option<std::thread::JoinHandle<String>>,
    fixture: bool,
}
thread_local! {static STATE:RefCell<Option<Window>>=const{RefCell::new(None)};}
pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn run_window() {
    let fixture = match std::env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        [] => return super::chat::open(false),
        [s] if s == "--test-chat" => return super::chat::open(true),
        [s] if s == "--tasks" => false,
        [s] if s == "--test-window" => true,
        _ => std::process::exit(2),
    };
    // SAFETY: this process owns the UI thread, class and message loop. All string
    // buffers live through the respective synchronous Win32 call.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let scale = GetDpiForSystem() as i32;
        let px = |n: i32| n * scale / 96;
        let instance = GetModuleHandleW(null());
        let name = wide(CLASS);
        let brush = CreateSolidBrush(BG);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            std::process::exit(1)
        }
        STATE.with(|s| {
            s.replace(Some(Window {
                task: Task::start("notepad.exe".into()).unwrap(),
                device: if fixture {
                    Box::new(Fake(false))
                } else {
                    Box::new(windows::System)
                },
                scale,
                brush,
                fonts: vec![],
                scan: None,
                fixture,
            }))
        });
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT {
            right: px(660),
            bottom: px(474),
            ..Default::default()
        };
        AdjustWindowRect(&mut r, style, 0);
        let h = CreateWindowExW(
            0,
            name.as_ptr(),
            wide(if fixture {
                "WULU · 测试窗口"
            } else {
                "WULU · 电脑操作"
            })
            .as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            std::process::exit(1)
        }
        for (id, text, x, y, w, height, size) in [
            (1, "W U L U    /    本机任务", 36, 24, 290, 24, 15),
            (2, "检查记事本", 34, 70, 320, 48, 32),
            (
                3,
                "01   查找窗口       /       02   按需启动       /       03   验证结果",
                36,
                169,
                590,
                26,
                16,
            ),
            (4, "", 36, 226, 590, 32, 22),
            (5, "", 36, 270, 590, 32, 15),
            (ACTION, "开始检查", 36, 328, 202, 44, 16),
            (PAUSE, "暂停", 254, 328, 110, 44, 16),
            (MANUAL, "我来接管", 380, 328, 126, 44, 16),
            (STOP, "停止", 522, 328, 102, 44, 16),
            (6, "仅显示事件统计，保留原文件。", 36, 413, 420, 42, 14),
            (AUDIT, "只读检查记忆…", 462, 401, 162, 44, 16),
        ] {
            let button = id >= ACTION;
            let child = CreateWindowExW(
                0,
                wide(if button { "BUTTON" } else { "STATIC" }).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | if button { WS_TABSTOP } else { 0 },
                px(x),
                px(y),
                px(w),
                px(height),
                h,
                id as usize as HMENU,
                instance,
                null(),
            );
            if child.is_null() {
                std::process::exit(1)
            }
            let font = CreateFontW(
                -px(size),
                0,
                0,
                0,
                if size > 18 { 650 } else { 450 },
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            );
            STATE.with_borrow_mut(|s| s.as_mut().unwrap().fonts.push(font));
            SendMessageW(child, WM_SETFONT, font as usize, 1);
        }
        update(h);
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        SetFocus(GetDlgItem(h, ACTION));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                act(h, MANUAL);
                continue;
            }
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        for f in STATE.with(|s| s.take().unwrap()).fonts {
            DeleteObject(f);
        }
        UnregisterClassW(name.as_ptr(), instance);
        DeleteObject(brush);
    }
}
fn status() -> (Phase, u32) {
    STATE.with_borrow(|s| {
        let t = &s.as_ref().unwrap().task;
        (t.phase, t.seq)
    })
}
unsafe fn update(h: HWND) {
    use Phase::*;
    let (phase, _) = status();
    let (title, note, button) = match phase {
        Observe => ("准备就绪", "仅查找记事本窗口，不读取文档内容。", "开始检查"),
        Confirm => (
            "未发现记事本窗口",
            "需要启动系统记事本。你也可以接管并手动打开。",
            "查看并确认启动",
        ),
        Paused => ("已暂停", "恢复后将重新检查窗口。", "恢复检查"),
        Manual => (
            "你已接管",
            "自动操作已暂停。完成手动操作后，可重新检查。",
            "恢复检查",
        ),
        Done => (
            "已找到匹配窗口",
            "仅匹配窗口类名，未验证进程身份或文档内容。",
            "重新检查",
        ),
        Unverified => (
            "未能核实结果",
            "不会再次启动。请手动核对记事本。",
            "重新检查",
        ),
        Stopped => ("任务已停止", "已打开的应用会保持原样。", "重新检查"),
        Launch | Verify => (
            "正在核对启动结果",
            "不会重复启动。按 Esc 可接管本次检查。",
            "正在检查",
        ),
    };
    for (id, value) in [(4, title), (5, note), (ACTION, button)] {
        SetWindowTextW(GetDlgItem(h, id), wide(value).as_ptr());
    }
    let active = matches!(phase, Observe | Confirm | Verify);
    for (id, on) in [
        (ACTION, phase != Verify),
        (PAUSE, active),
        (MANUAL, active || phase == Paused),
        (STOP, active || matches!(phase, Manual | Paused)),
    ] {
        EnableWindow(GetDlgItem(h, id), on as i32);
    }
    if IsWindowEnabled(GetFocus()) == 0 {
        SetFocus(GetDlgItem(
            h,
            if active && phase == Verify {
                MANUAL
            } else {
                ACTION
            },
        ));
    }
    InvalidateRect(h, null(), 0);
}
unsafe fn act(h: HWND, id: i32) {
    if IsWindowEnabled(h) == 0 {
        return;
    }
    if id == AUDIT {
        if STATE.with_borrow(|s| s.as_ref().unwrap().scan.is_some()) {
            return;
        }
        let fixture = STATE.with_borrow(|s| s.as_ref().unwrap().fixture);
        let file = if fixture {
            std::path::PathBuf::new()
        } else if let Some(path) = audit::choose(h) {
            path
        } else {
            return;
        };
        if SetTimer(h, 2, 80, None) == 0 {
            return;
        }
        let Ok(job) = std::thread::Builder::new().spawn(move || audit::scan(file)) else {
            KillTimer(h, 2);
            return;
        };
        STATE.with_borrow_mut(|s| s.as_mut().unwrap().scan = Some(job));
        SetWindowTextW(GetDlgItem(h, 6), wide("正在只读检查…").as_ptr());
        EnableWindow(GetDlgItem(h, AUDIT), 0);
        return;
    }
    use Phase::*;
    let (phase, seq) = status();
    let cmd = match (id, phase) {
        (ACTION, Stopped | Done | Unverified) => {
            STATE.with_borrow_mut(|s| {
                s.as_mut().unwrap().task = Task::start("notepad.exe".into()).unwrap()
            });
            update(h);
            return;
        }
        (ACTION, Observe) => Command::Check,
        (ACTION, Paused | Manual) => Command::Resume,
        (ACTION, Confirm) => {
            if MessageBoxW(h,wide("允许本次启动 Windows 系统目录下的 notepad.exe？\n不传入文件或参数。启动后仅检查窗口。").as_ptr(),wide("伍陆 · 确认启动").as_ptr(),MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION)!=IDYES || status()!=(phase,seq){return}
            Command::Approve
        }
        (0, Verify) => Command::Check,
        (PAUSE, Observe | Confirm | Verify) => Command::Pause,
        (MANUAL, Paused | Observe | Confirm | Verify) => Command::Takeover,
        (STOP, Observe | Confirm | Verify | Manual | Paused) => Command::Stop,
        _ => return,
    };
    KillTimer(h, 1);
    STATE.with_borrow_mut(|s| {
        let w = s.as_mut().unwrap();
        let send = |w: &mut Window, command| {
            let seq = w.task.seq;
            apply(&mut w.task, Request { seq, command }, w.device.as_mut())
        };
        if send(w, cmd).is_err()
            || matches!(phase, Paused | Manual)
                && w.task.phase == Observe
                && send(w, Command::Check).is_err()
        {
            w.task.phase = Unverified;
        }
    });
    if status().0 == Verify && SetTimer(h, 1, 1400, None) == 0 {
        act(h, 0);
        return;
    }
    update(h);
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_DESTROY => PostQuitMessage(0),
        WM_TIMER if a == 1 => act(h, 0),
        WM_TIMER if a == 2 => {
            let job = STATE.with_borrow_mut(|s| {
                let slot = &mut s.as_mut().unwrap().scan;
                if slot.as_ref().is_some_and(|job| job.is_finished()) {
                    slot.take()
                } else {
                    None
                }
            });
            if let Some(job) = job {
                KillTimer(h, 2);
                let text = job.join().unwrap_or_else(|_| "记忆检查失败。".into());
                SetWindowTextW(GetDlgItem(h, 6), wide(&text).as_ptr());
                EnableWindow(GetDlgItem(h, AUDIT), 1);
            }
        }
        WM_COMMAND
            if a >> 16 == 0
                && (101..=105).contains(&a)
                && GetDlgItem(h, a as i32) == b as HWND
                && b != 0 =>
        {
            act(h, a as i32)
        }
        WM_CTLCOLORSTATIC => {
            let dc = a as HDC;
            SetBkColor(dc, BG);
            SetTextColor(
                dc,
                match GetDlgCtrlID(b as HWND) {
                    1 | 4 => 0xeadc7b,
                    2 => 0xfff8f6,
                    _ => 0xe4c7b6,
                },
            );
            return STATE.with_borrow(|s| s.as_ref().unwrap().brush as isize);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            STATE.with_borrow(|s| {
                let w = s.as_ref().unwrap();
                let px = |v: i32| v * w.scale / 96;
                FillRect(dc, &ps.rcPaint, w.brush);
                // Fine orbital arcs and stars, rendered locally without timers or bitmaps.
                for j in 0..24 {
                    let pen = CreatePen(PS_SOLID, 1, 0x643d35 + j as u32 * 0x060603);
                    let old = SelectObject(dc, pen);
                    let points: Vec<POINT> = (0..=80)
                        .map(|i| {
                            let t = i as f64 / 80.;
                            let y = 96. - t * 26.
                                + (t * 6.3 + j as f64 * 0.082).sin() * 31.
                                + (j as f64 - 12.) * 1.1;
                            POINT {
                                x: px(344 + i * 4),
                                y: (y * w.scale as f64 / 96.).round() as i32,
                            }
                        })
                        .collect();
                    Polyline(dc, points.as_ptr(), points.len() as i32);
                    SelectObject(dc, old);
                    DeleteObject(pen);
                }
                for i in 1..100 {
                    SetPixelV(
                        dc,
                        px(342 + i * 47 % 282),
                        px(17 + i * i * 27 % 117),
                        0xa98b6a,
                    );
                }
                for i in 0..3 {
                    let brush = CreateSolidBrush(if i < i32::from(w.task.progress) {
                        0xeadc7b
                    } else {
                        0x50362c
                    });
                    FillRect(
                        dc,
                        &RECT {
                            left: px(36 + i * 198),
                            top: px(203),
                            right: px(228 + i * 198),
                            bottom: px(206),
                        },
                        brush,
                    );
                    DeleteObject(brush);
                }
            });
            EndPaint(h, &ps);
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
