//! Native controls for IME, keyboard navigation and assistive technology.
//! Model input is only ever rendered in a read-only EDIT. No markup or command links.
use super::{cloud, gui::wide};
use crate::agent::{self, Gate, Provider, Result};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, Sender},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
const LOGIN: i32 = 201;
const REFRESH: i32 = 202;
const FORGET: i32 = 203;
const MODELS: i32 = 204;
const HISTORY: i32 = 205;
const INPUT: i32 = 206;
const SEND: i32 = 207;
const PAUSE: i32 = 208;
const TAKE: i32 = 209;
const CLEAR: i32 = 210;
const TASKS: i32 = 211;
const STATUS: i32 = 212;
const LOCAL: i32 = 213;
const BG: u32 = 0x21130f;
const PANEL: u32 = 0x39261e;
enum Update {
    Local(String),
    Progress(String),
    List(String, Vec<String>),
    Reply(String, String),
    Note(&'static str),
}
struct Job {
    gate: Gate,
    rx: Receiver<Result<Update>>,
    paused: bool,
    sending: bool,
}
#[derive(Default)]
struct Ui {
    fixture: bool,
    account: String,
    models: Vec<String>,
    history: Vec<(String, String)>,
    job: Option<Job>,
    fonts: Vec<HFONT>,
    bg: HBRUSH,
    panel: HBRUSH,
}
thread_local! {static UI:RefCell<Ui>=RefCell::new(Ui::default());}
struct Demo(u8);
impl Provider for Demo {
    fn catalog(&mut self) -> Result<Value> {
        Ok(json!({"code":0,"accountId":"test","data":[{"modelId":"offline-fixture"}]}))
    }
    fn complete(&mut self, _: &Value) -> Result<Value> {
        std::thread::sleep(std::time::Duration::from_millis(250));
        self.0 += 1;
        if self.0 == 1 {
            return Ok(
                json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","tool_calls":[{"id":"calc","type":"function","function":{"name":"calculate","arguments":r#"{"op":"mul","a":6,"b":7}"#}}]}}]}),
            );
        }
        Ok(
            json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"离线测试 · 6 × 7 = 42。"}}]}),
        )
    }
}
fn account(v: &Value) -> Result<&str> {
    v["accountId"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("缺少账号标识")
}
fn list(mut p: impl Provider) -> Result<Update> {
    let v = p.catalog()?;
    Ok(Update::List(account(&v)?.into(), agent::models(&v)?))
}
unsafe fn label(h: HWND, id: i32, s: &str) {
    SetWindowTextW(GetDlgItem(h, id), wide(s).as_ptr());
}
unsafe fn status(h: HWND, s: &str) {
    label(h, STATUS, s)
}
unsafe fn enable(h: HWND) {
    let (busy, sending, paused, ready) = UI.with_borrow(|u| {
        (
            u.job.is_some(),
            u.job.as_ref().is_some_and(|j| j.sending),
            u.job.as_ref().is_some_and(|j| j.paused),
            !u.models.is_empty(),
        )
    });
    for id in [
        LOGIN, REFRESH, FORGET, MODELS, CLEAR, SEND, INPUT, PAUSE, TAKE, LOCAL,
    ] {
        let yes = match id {
            SEND => !busy && ready,
            PAUSE | TAKE => sending,
            _ => !busy,
        };
        EnableWindow(GetDlgItem(h, id), yes as i32);
    }
    label(h, PAUSE, if paused { "继续" } else { "暂停" });
}
unsafe fn run(
    h: HWND,
    sending: bool,
    job: impl FnOnce(Gate, Sender<Result<Update>>) -> Result<Update> + Send + 'static,
) {
    let (tx, rx) = mpsc::channel();
    let gate = Gate::default();
    let worker = gate.clone();
    if SetTimer(h, 8, 50, None) == 0 {
        return;
    }
    if std::thread::Builder::new()
        .spawn(move || {
            let r = job(worker, tx.clone());
            let _ = tx.send(r);
        })
        .is_err()
    {
        KillTimer(h, 8);
        status(h, "无法启动工作线程");
        return;
    }
    UI.with_borrow_mut(|u| {
        u.job = Some(Job {
            gate,
            rx,
            paused: false,
            sending,
        })
    });
    enable(h);
    status(h, "正在处理…");
}
unsafe fn clear(h: HWND) {
    UI.with_borrow_mut(|u| u.history.clear());
    label(h, HISTORY, "");
    label(h, INPUT, "");
}
unsafe fn tick(h: HWND) {
    let next = UI.with_borrow(|u| {
        let j = u.job.as_ref()?;
        if j.paused {
            return None;
        }
        match j.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("工作线程退出")),
        }
    });
    let Some(result) = next else { return };
    if let Ok(Update::Progress(ref msg)) = result {
        status(h, msg);
        return;
    }
    KillTimer(h, 8);
    UI.with_borrow_mut(|u| u.job = None);
    match result {
        Ok(Update::Local(answer)) => {
            status(h, "本机计算完成 · 结果未加入对话");
            label(h, INPUT, "");
            MessageBoxW(
                h,
                wide(&answer).as_ptr(),
                wide("伍陆 · 本机核算").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        Ok(Update::List(id, models)) => {
            if UI.with_borrow(|u| !u.account.is_empty() && u.account != id) {
                clear(h)
            }
            let combo = GetDlgItem(h, MODELS);
            for m in &models {
                SendMessageW(combo, CB_ADDSTRING, 0, wide(m).as_ptr() as isize);
            }
            SendMessageW(combo, CB_SETCURSEL, 0, 0);
            UI.with_borrow_mut(|u| {
                u.models = models;
                u.account = id
            });
            status(h, "在线授权已核对 · 选择模型后发送");
        }
        Ok(Update::Reply(q, a)) => {
            let all = UI.with_borrow_mut(|u| {
                u.history.push((q, a));
                if u.history.len() > 20 {
                    u.history.remove(0);
                }
                u.history
                    .iter()
                    .map(|(q, a)| format!("你\r\n{q}\r\n\r\n伍陆\r\n{a}"))
                    .collect::<Vec<_>>()
                    .join("\r\n\r\n")
            });
            label(h, HISTORY, &all.replace("\r\n", "\n").replace('\n', "\r\n"));
            let view = GetDlgItem(h, HISTORY);
            SendMessageW(view, 0xb1, all.encode_utf16().count() + all.len(), -1);
            SendMessageW(view, 0xb7, 0, 0);
            label(h, INPUT, "");
            status(h, "已完成 · 对话仅保留在当前窗口");
        }
        Ok(Update::Note(msg)) | Err(msg) => status(h, msg),
        _ => {}
    }
    enable(h);
    SetFocus(GetDlgItem(h, INPUT));
}
unsafe fn confirm(h: HWND, msg: &str) -> bool {
    MessageBoxW(
        h,
        wide(msg).as_ptr(),
        wide("伍陆 · 本次授权").as_ptr(),
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) == IDYES
}
unsafe fn command(h: HWND, id: i32) {
    if IsWindowEnabled(h) == 0 || IsWindowEnabled(GetDlgItem(h, id)) == 0 {
        return;
    }
    let demo = UI.with_borrow(|u| u.fixture);
    match id {
        LOGIN | REFRESH | FORGET => {
            if demo {
                if id != REFRESH {
                    return;
                }
            } else {
                let note=match id{
 LOGIN=>"登录将清空当前对话并替换本机聊天凭据。旧会话需先撤销，否则会保留至到期。继续？",
 REFRESH=>"允许使用 Windows 凭据库中的伍陆会话向 ai.005656.xyz 查询本账号可用模型？",
 _=>"清空当前对话并删除本机凭据，向 ai.005656.xyz 撤销此会话？离线时服务端会话可能保留至到期。"
 };
                if !confirm(h, note) {
                    return;
                }
            }
            let form = if id == LOGIN {
                match cloud::prompt(h) {
                    Ok(f) => Some(f),
                    Err(m) => {
                        status(h, m);
                        return;
                    }
                }
            } else {
                None
            };
            if id != REFRESH {
                clear(h)
            }
            UI.with_borrow_mut(|u| u.models.clear());
            SendMessageW(GetDlgItem(h, MODELS), CB_RESETCONTENT, 0, 0);
            run(h, false, move |_, _| {
                if demo {
                    return list(Demo(0));
                }
                if id == FORGET {
                    cloud::forget()?;
                    return Ok(Update::Note("会话已撤销，本机凭据已删除"));
                }
                if let Some(form) = form {
                    cloud::login(form)?;
                    return Ok(Update::Note("登录成功 · 点击刷新查询模型"));
                }
                list(cloud::session()?)
            });
        }
        LOCAL => {
            let mut buf = [0u16; 4097];
            let n = GetWindowTextW(GetDlgItem(h, INPUT), buf.as_mut_ptr(), 4097);
            let expression = String::from_utf16_lossy(&buf[..n as usize]);
            run(h, true, move |g, tx| {
                let result = agent::local(&expression, &g, |m| {
                    let _ = tx.send(Ok(Update::Progress(m)));
                })?;
                Ok(Update::Local(result))
            });
        }
        SEND => {
            let index = SendMessageW(GetDlgItem(h, MODELS), CB_GETCURSEL, 0, 0) as usize;
            let Some((model, history, owner)) = UI.with_borrow(|u| {
                u.models
                    .get(index)
                    .map(|m| (m.clone(), u.history.clone(), u.account.clone()))
            }) else {
                return;
            };
            let mut buf = [0u16; 4097];
            let n = GetWindowTextW(GetDlgItem(h, INPUT), buf.as_mut_ptr(), 4097);
            let q = String::from_utf16_lossy(&buf[..n as usize])
                .trim()
                .to_owned();
            if q.is_empty() {
                status(h, "请输入消息");
                return;
            }
            if !demo&&!confirm(h,&format!("允许使用已保存的会话，将输入框内容及最近 {} 轮对话发给 ai.005656.xyz 的 {model}？\n最多调用模型 4 次，可能消耗额度。本机仅允许 6 次隔离整数计算。",history.len().min(6))){return}
            run(h, true, move |g, tx| {
                let progress = |m| {
                    let _ = tx.send(Ok(Update::Progress(m)));
                };
                let a = if demo {
                    agent::chat(&mut Demo(0), &model, &history, &q, &g, progress)?
                } else {
                    g.check()?;
                    let mut p = cloud::session()?;
                    if account(&p.catalog()?)? != owner {
                        return Err("账号发生变化，请刷新模型");
                    }
                    agent::chat(&mut p, &model, &history, &q, &g, progress)?
                };
                Ok(Update::Reply(q, a))
            });
        }
        PAUSE => {
            let paused = UI.with_borrow_mut(|u| {
                let j = u.job.as_mut().unwrap();
                j.paused = !j.paused;
                j.gate.pause(j.paused);
                j.paused
            });
            enable(h);
            status(
                h,
                if paused {
                    "已暂停后续步骤 · 已发请求可能仍在处理"
                } else {
                    "继续执行…"
                },
            );
        }
        TAKE => {
            if let Some(j) = UI.with_borrow_mut(|u| u.job.take()) {
                j.gate.cancel()
            }
            KillTimer(h, 8);
            enable(h);
            status(h, "你已接管 · 已发请求无法撤回，迟到回复会丢弃");
            SetFocus(GetDlgItem(h, INPUT));
        }
        CLEAR => {
            clear(h);
            status(h, "已清空当前对话")
        }
        TASKS
            if !demo
                && std::env::current_exe()
                    .and_then(|exe| std::process::Command::new(exe).arg("--tasks").spawn())
                    .is_err() =>
        {
            status(h, "无法打开本机任务")
        }
        _ => {}
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_DESTROY => {
            UI.with_borrow_mut(|u| {
                if let Some(j) = u.job.take() {
                    j.gate.cancel()
                }
            });
            PostQuitMessage(0)
        }
        WM_TIMER if a == 8 => tick(h),
        WM_COMMAND
            if ((201..=211).contains(&a) || a == LOCAL as usize)
                && b != 0
                && GetDlgItem(h, a as i32) == b as HWND =>
        {
            command(h, a as i32)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let id = GetDlgCtrlID(b as HWND);
            let edit = id == INPUT || id == HISTORY;
            SetBkColor(a as HDC, if edit { PANEL } else { BG });
            SetTextColor(
                a as HDC,
                if id == STATUS || id == 1 {
                    0xe8de79
                } else {
                    0xfff5ec
                },
            );
            return UI.with_borrow(|u| if edit { u.panel } else { u.bg }) as isize;
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
pub(super) fn open(fixture: bool) {
    // SAFETY: all HWNDs are owned by this thread, no borrowed state crosses
    // synchronous control creation or modal re-entry. Workers only own channel senders.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let px = |n: i32| n * GetDpiForSystem() as i32 / 96;
        let name = wide("WuluNativeChat");
        let instance = GetModuleHandleW(null());
        let bg = CreateSolidBrush(BG);
        UI.with_borrow_mut(|u| {
            u.fixture = fixture;
            u.bg = bg;
            u.panel = CreateSolidBrush(PANEL)
        });
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: bg,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            std::process::exit(1)
        }
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut rect = RECT {
            right: px(744),
            bottom: px(618),
            ..Default::default()
        };
        AdjustWindowRect(&mut rect, style, 0);
        let h = CreateWindowExW(
            0,
            name.as_ptr(),
            wide(if fixture {
                "WULU · 离线测试"
            } else {
                "WULU · 对话"
            })
            .as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            std::process::exit(1)
        }
        for (id, title, x, y, width, height, size) in [
            (1, "W U L U    /    伍陆", 24, 21, 265, 36, 23),
            (LOGIN, "登录", 404, 18, 82, 34, 15),
            (REFRESH, "刷新模型", 494, 18, 96, 34, 15),
            (FORGET, "撤销并删除", 598, 18, 122, 34, 15),
            (2, "模型", 24, 79, 48, 28, 15),
            (MODELS, "", 80, 74, 340, 240, 16),
            (TASKS, "本机任务与记忆", 430, 72, 160, 34, 15),
            (CLEAR, "新对话", 598, 72, 122, 34, 15),
            (3, "对话记录", 24, 124, 100, 24, 14),
            (
                STATUS,
                if fixture {
                    "离线测试 · 无网络和凭据访问"
                } else {
                    "登录或刷新模型，也可离线核算 12 × 8 + 6"
                },
                140,
                124,
                580,
                24,
                14,
            ),
            (HISTORY, "", 24, 152, 696, 251, 16),
            (4, "消息     /     请勿输入密码或密钥", 24, 422, 520, 26, 15),
            (INPUT, "", 24, 452, 696, 78, 16),
            (PAUSE, "暂停", 24, 550, 100, 42, 16),
            (TAKE, "我来接管", 134, 550, 130, 42, 16),
            (LOCAL, "本机核算", 382, 550, 150, 42, 16),
            (SEND, "发送", 542, 550, 178, 42, 17),
        ] {
            let (class, flags) = match id {
                STATUS | 1..=4 => ("STATIC", 0),
                MODELS => (
                    "COMBOBOX",
                    WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                ),
                INPUT | HISTORY => (
                    "EDIT",
                    WS_TABSTOP
                        | WS_VSCROLL
                        | (ES_AUTOVSCROLL
                            | ES_MULTILINE
                            | ES_WANTRETURN
                            | if id == HISTORY { ES_READONLY } else { 0 })
                            as u32,
                ),
                _ => ("BUTTON", WS_TABSTOP),
            };
            let ctrl = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(title).as_ptr(),
                WS_CHILD | WS_VISIBLE | flags,
                px(x),
                px(y),
                px(width),
                px(height),
                h,
                id as usize as HMENU,
                instance,
                null(),
            );
            if ctrl.is_null() {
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
            UI.with_borrow_mut(|u| u.fonts.push(font));
            SendMessageW(ctrl, WM_SETFONT, font as usize, 1);
            if id == INPUT || id == HISTORY {
                SendMessageW(ctrl, 0xc5, if id == INPUT { 4096 } else { 1000000 }, 0);
                SendMessageW(ctrl, 0xd3, 3, (px(12) * 65537) as isize);
            }
        }
        enable(h);
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        SetFocus(GetDlgItem(h, INPUT));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN
                && msg.wParam == VK_ESCAPE as usize
                && UI.with_borrow(|u| u.job.as_ref().is_some_and(|j| j.sending))
            {
                command(h, TAKE);
                continue;
            }
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        UnregisterClassW(name.as_ptr(), instance);
        UI.with_borrow_mut(|u| {
            for font in u.fonts.drain(..) {
                DeleteObject(font);
            }
            DeleteObject(u.bg);
            DeleteObject(u.panel);
        });
    }
}
