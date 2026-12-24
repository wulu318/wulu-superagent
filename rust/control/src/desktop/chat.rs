//! Native controls for IME, keyboard navigation and assistive technology.
//! Model input is only ever rendered in a read-only EDIT. No markup or command links.
use super::{cloud, gui::wide};
use crate::archive::{Archive, Catalog, Entry, Transcript, PAGE_SIZE as COUNT};
mod browse;
mod context;
const CONTEXT: i32 = 236;
mod delegation;
const RUNS: i32 = 234;
const DETAIL: i32 = 235;
use std::sync::{Arc, Mutex};
mod shelf;
mod transcript;
const SAVE: i32 = 225;
const RESTORE: i32 = 226;
const ERASE: i32 = 227;
pub(super) mod view;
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
const LOAD: i32 = 214;
const PREV: i32 = 215;
const NEXT: i32 = 216;
const CLOSE: i32 = 217;
const QUOTE: i32 = 218;
const FIRST: i32 = 220;
const LAST: i32 = 223;
const AGENT: i32 = 228;
const PIN: i32 = 229;
const FIND: i32 = 230;
const BODY: i32 = 231;
const OLDER: i32 = 232;
const NEWER: i32 = 233;
const SEARCH: i32 = 219;
const BACKUP: i32 = 224;
const BG: u32 = 0xffffff;
const SIDE: u32 = 0xfbf6f5;
type Book = Arc<Mutex<Archive>>;
enum Update {
    Book(Archive),
    Catalog(Catalog),
    Runs(delegation::Panel),
    Context(crate::archive::context::Context),
    Page(Entry, Vec<usize>, Transcript),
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
    book: Option<Book>,
    agents: Vec<String>,
    catalog: Catalog,
    panel: Option<delegation::Panel>,
    active: Option<Entry>,
    offsets: Vec<usize>,
    older: bool,
    original: Vec<(bool, String)>,
    shown: Vec<u16>,
    selected: usize,
    scale: i32,
    width: i32,
    height: i32,
    art: Vec<u32>,
    job: Option<Job>,
    copying: bool,
    fonts: Vec<HFONT>,
    bg: HBRUSH,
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
    let browsing = UI.with_borrow(|u| u.panel.is_some());
    for id in [
        LOGIN, REFRESH, FORGET, MODELS, CLEAR, SEND, INPUT, PAUSE, TAKE, LOCAL, LOAD, PREV, NEXT,
        CLOSE, QUOTE, SEARCH, 220, 221, 222, 223, BACKUP, SAVE, RESTORE, ERASE, AGENT, PIN, FIND,
        BODY, OLDER, NEWER, RUNS, CONTEXT,
    ] {
        let yes = match id {
            _ if browsing => {
                !busy
                    && matches!(
                        id,
                        RUNS | FIRST..=LAST | PIN | PREV | NEXT | OLDER | NEWER | CLOSE
                    )
            }
            SEND => !busy && ready,
            PAUSE | TAKE => sending,
            _ => !busy,
        };
        EnableWindow(GetDlgItem(h, id), yes as i32);
    }
    label(h, PAUSE, if paused { "继续" } else { "暂停" });
    view::layout(h);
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
    UI.with_borrow_mut(|u| {
        u.history.clear();
        u.panel = None;
        u.active = None;
        u.offsets.clear();
        u.older = false;
        u.original.clear();
        u.shown.clear()
    });
    label(h, HISTORY, "");
    label(h, DETAIL, "");
    label(h, INPUT, "");
}
unsafe fn release(h: HWND) {
    clear(h);
    UI.with_borrow_mut(|u| {
        u.book = None;
        u.catalog = Catalog::default();
        u.agents.clear();
    });
    label(h, SEARCH, "");
}
unsafe fn replace_ok(h: HWND) -> bool {
    (UI.with_borrow(|u| u.history.is_empty()) && GetWindowTextLengthW(GetDlgItem(h, INPUT)) == 0)
        || confirm(
            h,
            "切换将清除当前窗口的新消息和草稿，原始备份保持不变。继续？",
        )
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
    UI.with_borrow_mut(|u| {
        u.job = None;
        u.copying = false
    });
    match result {
        Ok(Update::Context(info)) => context::show(h, info),
        Ok(Update::Runs(p)) => delegation::show(h, p),
        Ok(Update::Book(book)) => {
            release(h);
            let limited = book.more_agents;
            UI.with_borrow_mut(|u| {
                u.catalog = book.initial.clone();
                u.agents = book.agents.clone();
                u.book = Some(Arc::new(Mutex::new(book)));
            });
            status(
                h,
                if limited {
                    "只读备份 · 仅列出前 128 个智能体"
                } else {
                    "只读备份已打开 · 可切换智能体或搜索"
                },
            );
        }
        Ok(Update::Catalog(list)) => {
            let switched = UI.with_borrow(|u| u.catalog.filter.agent != list.filter.agent);
            if switched {
                clear(h);
                label(h, SEARCH, "");
            }
            let count = list.total;
            let mode = if list.filter.body && !list.filter.query.is_empty() {
                "仅显示命中正文"
            } else {
                "只读历史"
            };
            UI.with_borrow_mut(|u| u.catalog = list);
            status(h, &format!("{mode} · {count} 个对话"));
        }
        Ok(Update::Page(item, offsets, page)) => {
            if offsets.is_empty() && UI.with_borrow(|u| u.active.as_ref() != Some(&item)) {
                clear(h)
            }
            let number = offsets.len() + 1;
            UI.with_borrow_mut(|u| {
                u.original = page.lines;
                u.active = Some(item);
                u.offsets = offsets;
                u.older = page.more;
            });
            transcript::render(h, false);
            let detail = if page.shortened {
                "有超长消息未展示"
            } else if UI.with_borrow(|u| u.active.as_ref().is_some_and(Entry::matches_only)) {
                "仅显示命中正文"
            } else {
                "可选中文字引用到草稿"
            };
            status(h, &format!("只读历史 · 第 {number} 页 · {detail}"));
        }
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
                release(h)
            }
            label(h, MODELS, &models[0]);
            UI.with_borrow_mut(|u| {
                u.models = models;
                u.selected = 0;
                u.account = id
            });
            status(h, "在线授权已核对 · 选择模型后发送");
        }
        Ok(Update::Reply(q, a)) => {
            UI.with_borrow_mut(|u| {
                u.history.push((q, a));
                if u.history.len() > 20 {
                    u.history.remove(0);
                }
            });
            transcript::render(h, true);
            label(h, INPUT, "");
            status(h, "已完成 · 可在左侧加密保存最近 20 轮");
        }
        Ok(Update::Note(msg)) | Err(msg) => status(h, msg),
        _ => {}
    }
    enable(h);
    SetFocus(GetDlgItem(
        h,
        if UI.with_borrow(|u| u.panel.is_some()) {
            HISTORY
        } else {
            INPUT
        },
    ));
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
        CONTEXT => context::load(h, 0),
        RUNS => delegation::navigate(h, id),
        FIRST..=LAST | OLDER | NEWER | PIN | PREV | NEXT
            if UI.with_borrow(|u| u.panel.is_some()) =>
        {
            delegation::navigate(h, id)
        }
        SAVE | RESTORE | ERASE => {
            if let Err(msg) = shelf::action(h, id) {
                status(h, msg)
            }
        }
        LOAD | BACKUP => {
            if !replace_ok(h) {
                return;
            }
            let path = if demo {
                None
            } else {
                let Some(p) = super::audit::pick(h, true, id == BACKUP) else {
                    return;
                };
                Some(p)
            };
            let mut dest = None;
            if id == BACKUP {
                let Some(src) = path.as_ref() else { return };
                let Some(parent) = src.parent() else { return };
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let dir = parent.join(format!("WULU-backup-{stamp}"));
                if src.to_str().is_none_or(|s| {
                    s.chars().any(|c| {
                        c.is_control()
                            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                }) {
                    status(h, "路径无法安全显示，请另选文件");
                    return;
                }
                let note=format!("请先退出旧版伍陆。将复制完整数据库，包含旧登录信息和密钥。目标目录继承原目录权限，请确认目录私有且未开启云同步。\n\n来源\n{}\n\n新副本\n{}\n\n备份完成后只读打开。确认创建？",src.display(),dir.join("WULU.sqlite").display());
                if !confirm(h, &note) {
                    return;
                }
                dest = Some(dir);
            }
            run(h, false, move |_, _| {
                let invalid = "请选用本地独立的 WULU.sqlite 备份";
                let db = if let Some(path) = path {
                    let _guard = super::audit::local_file(&path, "sqlite").ok_or(invalid)?;
                    let path = if let Some(dir) = dest {
                        let report = crate::snapshot::snapshot(&path, Some(&dir))
                            .map_err(|_| "备份未验证 · 请检查磁盘与文件权限，不要使用残留文件")?;
                        if report["foreignKeyViolations"] != 0 {
                            return Err("备份有外键异常，已停止打开");
                        }
                        dir.join("WULU.sqlite")
                    } else {
                        path
                    };
                    for suffix in ["-wal", "-shm", "-journal"] {
                        let mut name = path.as_os_str().to_owned();
                        name.push(suffix);
                        if std::path::Path::new(&name).try_exists().unwrap_or(true) {
                            return Err(invalid);
                        }
                    }
                    Archive::open(&path)
                } else {
                    Archive::example()
                };
                Ok(Update::Book(db.map_err(|_| {
                    if id == BACKUP {
                        "副本已创建，但对话表结构不兼容"
                    } else {
                        invalid
                    }
                })?))
            });
            if id == BACKUP {
                UI.with_borrow_mut(|u| u.copying = u.job.is_some());
                status(h, "正在创建副本并核对数据，请勿关闭窗口…")
            }
        }
        FIRST..=LAST | OLDER | NEWER => browse::messages(h, id),
        AGENT | PIN | BODY | FIND | PREV | NEXT => browse::catalog(h, id),
        CLOSE => {
            if replace_ok(h) {
                release(h);
                enable(h);
                status(h, "备份已关闭")
            }
        }
        QUOTE => {
            let view = GetDlgItem(h, HISTORY);
            let mut start = 0u32;
            let mut end = 0u32;
            SendMessageW(
                view,
                0xb0,
                (&mut start as *mut u32) as usize,
                (&mut end as *mut u32) as isize,
            );
            let input = GetDlgItem(h, INPUT);
            if end <= start
                || end - start > 2000
                || GetWindowTextLengthW(input) as u32 + end - start + 12 > 4096
            {
                status(h, "请在历史中选取 1 至 2000 个字符，并为草稿留出空间");
                return;
            }
            let Some(s) = UI.with_borrow(|u| {
                u.shown
                    .get(start as usize..end as usize)
                    .map(String::from_utf16_lossy)
            }) else {
                return;
            };
            let value = format!("「{}」\r\n", s.replace('\r', "\r\n"));
            let len = GetWindowTextLengthW(input) as usize;
            if len + value.encode_utf16().count() > 4096 {
                status(h, "草稿空间不足");
                return;
            }
            SendMessageW(input, 0xb1, len, len as isize);
            SendMessageW(input, 0xc2, 1, wide(&value).as_ptr() as isize);
            SetFocus(input);
            status(h, "已引用到草稿 · 发送前请检查隐私内容");
        }
        MODELS => {
            let choices = UI.with_borrow(|u| u.models.clone());
            if choices.is_empty() {
                command(h, REFRESH);
                return;
            }
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            for (i, name) in choices.iter().enumerate() {
                AppendMenuW(menu, MF_STRING, i + 1, wide(name).as_ptr());
            }
            let mut r = RECT::default();
            GetWindowRect(GetDlgItem(h, MODELS), &mut r);
            let pick = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                r.left,
                r.bottom,
                0,
                h,
                null(),
            );
            DestroyMenu(menu);
            if pick > 0 && (pick as usize) <= choices.len() {
                let i = pick as usize - 1;
                UI.with_borrow_mut(|u| u.selected = i);
                label(h, MODELS, &choices[i]);
            }
        }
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
                release(h)
            }
            UI.with_borrow_mut(|u| {
                u.models.clear();
                if id != REFRESH {
                    u.account.clear()
                }
            });
            label(h, MODELS, "选择模型");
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
            let index = UI.with_borrow(|u| u.selected);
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
            enable(h);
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
        WM_CLOSE if UI.with_borrow(|u| u.copying) => {
            status(h, "备份正在写入或校验，完成后即可退出")
        }
        WM_DESTROY => {
            UI.with_borrow_mut(|u| {
                if let Some(j) = u.job.take() {
                    j.gate.cancel()
                }
            });
            PostQuitMessage(0)
        }
        WM_TIMER if a == 8 => tick(h),
        WM_SIZE => {
            if !GetDlgItem(h, INPUT).is_null() {
                view::layout(h)
            }
        }
        WM_GETMINMAXINFO => {
            let d = GetDpiForSystem() as i32;
            let size = &mut *(b as *mut MINMAXINFO);
            size.ptMinTrackSize = POINT {
                x: 804 * d / 96,
                y: 585 * d / 96,
            };
        }
        WM_PAINT => view::paint(h),
        WM_DRAWITEM if b != 0 => {
            view::button(
                h,
                &*(b as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT),
            );
            return 1;
        }
        WM_COMMAND
            if ((201..=234).contains(&a) || a == CONTEXT as usize)
                && b != 0
                && GetDlgItem(h, a as i32) == b as HWND =>
        {
            command(h, a as i32)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let dc = a as HDC;
            SetBkColor(dc, BG);
            SetTextColor(
                dc,
                if GetDlgCtrlID(b as HWND) == STATUS {
                    0x8b776c
                } else {
                    0x382a25
                },
            );
            return UI.with_borrow(|u| u.bg) as isize;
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
            u.scale = GetDpiForSystem() as i32;
            u.art = view::ribbon();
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
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let mut rect = RECT {
            right: px(1024),
            bottom: px(670),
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
        view::build(h, instance);
        enable(h);
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        SetFocus(GetDlgItem(h, INPUT));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN
                && msg.wParam == VK_RETURN as usize
                && msg.hwnd == GetDlgItem(h, SEARCH)
                && msg.lParam & (1 << 30) == 0
            {
                command(h, FIND);
                continue;
            }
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
        });
    }
}
