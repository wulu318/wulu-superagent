//! Native, DPI-scaled layout. Keep EDIT and BUTTON for selection, IME and keyboard navigation.
use super::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};
const RAIL: i32 = 222;
const INK: u32 = 0x332420;
const MUTED: u32 = 0x8d7d74;
const PURPLE: u32 = 0xe45566;
const TINT: u32 = 0xffeeeb;
const LINE: u32 = 0xf1e8e6;
const ART_W: i32 = 1000;
const ART_H: i32 = 324;

// Parametric folded ribbons. Each band is sampled once at launch, not on idle frames.
pub(in crate::desktop) fn ribbon() -> Vec<u32> {
    let mut pixels = vec![0xffffff; (ART_W * ART_H) as usize];
    for x in 0..ART_W {
        let t = x as f32 / ART_W as f32;
        let d = (t - 0.5) * 2.;
        let fade = (1. - d * d).max(0.).powf(2.0);
        let hue = (t * 3.4 - 0.7).clamp(0., 1.);
        let pink = ((t - 0.52) * 3.4).clamp(0., 1.);
        let a = [
            35. + 65. * hue + 123. * pink,
            184. - 110. * hue + 56. * pink,
            233. + 14. * hue - 21. * pink,
        ];
        for j in 0..=240 {
            let s = j as f32 / 240.;
            let phase = (d * 6.65 + s * 2.05 - 0.86).sin();
            let wave = phase * (0.6 + s * 0.34) + (d * 3.7 - s * 3.2).cos() * 0.40;
            let y = 164. + (wave * 91. + (s - 0.5) * 62.) * fade + d * 9.;
            let shine = (s * 8.6 + d * 3.2).sin() * 0.22 + 0.37;
            let alpha = (if j % 6 == 0 { 0.83 } else { 0.18 }) * fade;
            for delta in -1..=1 {
                let row = y.round() as i32 + delta;
                if !(0..ART_H).contains(&row) {
                    continue;
                }
                let p = &mut pixels[(row * ART_W + x) as usize];
                let k = alpha * (1. - (row as f32 - y).abs() * 0.76).max(0.);
                let mut out = 0;
                for (channel, v) in a.iter().enumerate() {
                    let shift = 16 - channel * 8;
                    let prev = ((*p >> shift) & 255) as f32;
                    let col = v + (255. - v) * shine;
                    out |= ((prev * (1. - k) + col * k).round() as u32) << shift;
                }
                *p = out;
            }
        }
    }
    pixels
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    SetDCBrushColor(dc, c);
    FillRect(dc, &r, GetStockObject(DC_BRUSH) as HBRUSH);
}
unsafe fn round(dc: HDC, r: RECT, diam: i32, color: u32) {
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
    SetDCBrushColor(dc, color);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, diam, diam);
    SelectObject(dc, brush);
    SelectObject(dc, pen);
}
unsafe fn text(dc: HDC, mut r: RECT, s: &str, font: HFONT, color: u32, align: u32) {
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut r,
        align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(dc, old);
}
pub(super) unsafe fn build(h: HWND, instance: HINSTANCE) {
    use windows_sys::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    if LoadLibraryExW(
        wide("Msftedit.dll").as_ptr(),
        null_mut(),
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    )
    .is_null()
    {
        std::process::exit(1)
    }
    let dpi = UI.with_borrow(|u| u.scale);
    for (size, weight, family) in [
        (14, 400, "Microsoft YaHei UI"),
        (14, 600, "Microsoft YaHei UI"),
        (16, 400, "Microsoft YaHei UI"),
        (12, 400, "Microsoft YaHei UI"),
        (26, 700, "Microsoft YaHei UI"),
        (20, 700, "Segoe UI"),
        (16, 400, "Segoe MDL2 Assets"),
        (18, 600, "Microsoft YaHei UI"),
    ] {
        let f = CreateFontW(
            -size * dpi / 96,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide(family).as_ptr(),
        );
        UI.with_borrow_mut(|u| u.fonts.push(f));
    }
    for (id, title) in [
        (CLEAR, "新对话"),
        (TASKS, "本机任务与记忆"),
        (LOAD, "打开历史备份"),
        (BACKUP, "创建旧版备份"),
        (SAVE, "加密保存"),
        (RESTORE, "恢复对话"),
        (ERASE, "删除副本"),
        (CLOSE, "关闭备份"),
        (220, ""),
        (221, ""),
        (222, ""),
        (223, ""),
        (AGENT, "主智能体"),
        (PIN, "置顶"),
        (SEARCH, ""),
        (BODY, "标题"),
        (FIND, "搜索"),
        (OLDER, "更早"),
        (NEWER, "较新"),
        (PREV, "上一页"),
        (NEXT, "下一页"),
        (LOGIN, "登录伍陆"),
        (FORGET, "撤销并删除"),
        (MODELS, "选择模型"),
        (REFRESH, "刷新模型"),
        (HISTORY, ""),
        (QUOTE, "引用选中内容"),
        (RUNS, "子任务"),
        (CONTEXT, "目标与分叉"),
        (DETAIL, ""),
        (INPUT, ""),
        (LOCAL, "本机核算"),
        (PAUSE, "暂停"),
        (TAKE, "我来接管"),
        (SEND, "发送"),
        (
            STATUS,
            if UI.with_borrow(|u| u.fixture) {
                "离线测试 · 无网络和凭据访问"
            } else {
                "请勿在对话中输入密码或密钥"
            },
        ),
    ] {
        let (class, flags) = match id {
            STATUS => ("STATIC", 0),
            SEARCH => ("EDIT", WS_TABSTOP | ES_AUTOHSCROLL as u32),
            INPUT | HISTORY | DETAIL => (
                if id == HISTORY { "RICHEDIT50W" } else { "EDIT" },
                WS_TABSTOP
                    | (ES_AUTOVSCROLL
                        | ES_MULTILINE
                        | ES_WANTRETURN
                        | if id != INPUT {
                            ES_READONLY | ES_NOHIDESEL
                        } else {
                            0
                        }) as u32,
            ),
            _ => ("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32),
        };
        let ctrl = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(title).as_ptr(),
            WS_CHILD | flags,
            0,
            0,
            1,
            1,
            h,
            id as usize as HMENU,
            instance,
            null(),
        );
        if ctrl.is_null() {
            std::process::exit(1)
        }
        let font = UI.with_borrow(|u| {
            u.fonts[match id {
                HISTORY | INPUT => 2,
                STATUS => 3,
                _ => 0,
            }]
        });
        SendMessageW(ctrl, WM_SETFONT, font as usize, 0);
        if id == SEARCH {
            SendMessageW(ctrl, 0xc5, 96, 0);
            SendMessageW(ctrl, 0x1501, 1, wide("关键词").as_ptr() as isize);
        }
        if id == HISTORY {
            SendMessageW(ctrl, WM_USER + 67, 0, BG as isize);
            SendMessageW(ctrl, WM_USER + 53, 0, 1_000_000);
        }
        if id == INPUT || id == HISTORY {
            SendMessageW(ctrl, 0xc5, if id == INPUT { 4096 } else { 1000000 }, 0);
        }
    }
}
fn margins(width: i32) -> (i32, i32) {
    let w = (width - RAIL - 72).min(770);
    (RAIL + (width - RAIL - w) / 2, w)
}
pub(super) unsafe fn layout(h: HWND) {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    if r.right == 0 || r.bottom == 0 {
        return;
    }
    let (d, w, b, active, empty, sending, rows, page, total) = UI.with_borrow_mut(|u| {
        u.width = r.right * 96 / u.scale;
        u.height = r.bottom * 96 / u.scale;
        (
            u.scale,
            u.width,
            u.height,
            u.active.is_some(),
            u.active.is_none() && u.history.is_empty(),
            u.job.as_ref().is_some_and(|j| j.sending),
            if let Some(p) = &u.panel {
                p.list
                    .rows
                    .iter()
                    .map(|r| format!("{} · {}", r.status, r.title))
                    .collect::<Vec<_>>()
            } else {
                u.catalog.rows.iter().map(|e| e.title.clone()).collect()
            },
            u.panel.as_ref().map_or(u.catalog.page, |p| p.list.page),
            u.panel.as_ref().map_or(u.catalog.total, |p| p.list.total),
        )
    });
    let px = |n: i32| n * d / 96;
    let (x, c) = margins(w);
    let place = |id, x, y, a, l, visible| {
        let ctrl = GetDlgItem(h, id);
        if visible {
            SetWindowPos(
                ctrl,
                null_mut(),
                px(x),
                px(y),
                px(a),
                px(l),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(ctrl, null(), 1);
        } else {
            ShowWindow(ctrl, SW_HIDE);
        }
    };
    let panel = UI.with_borrow(|u| u.panel.is_some());
    place(CLEAR, 16, 76, 190, 41, !panel);
    place(TASKS, 16, 128, 190, 38, !panel);

    let loaded = UI.with_borrow(|u| u.book.is_some());
    place(LOAD, 16, 168, 190, 38, !loaded);
    place(BACKUP, 16, 208, 190, 38, !loaded);
    let (agent, body, pinned, older, newer, has_chat) = UI.with_borrow(|u| {
        let f = &u.catalog.filter;
        let name = if f.agent == 0 {
            "主智能体".to_string()
        } else {
            u.agents.get(f.agent).cloned().unwrap_or_default()
        };
        (
            name,
            f.body,
            f.pinned,
            u.older,
            !u.offsets.is_empty(),
            !u.history.is_empty(),
        )
    });
    let (older, newer) = UI.with_borrow(|u| {
        u.panel
            .as_ref()
            .map_or((older, newer), |p| (p.text.more, !p.offsets.is_empty()))
    });
    if panel {
        label(h, RUNS, "返回对话");
        label(
            h,
            PIN,
            if UI.with_borrow(|u| u.panel.as_ref().is_some_and(|p| p.list.failed_only)) {
                "显示全部"
            } else {
                "只看失败"
            },
        );
    } else {
        label(h, RUNS, "子任务")
    }
    place(
        RUNS,
        if !panel && has_chat { 128 } else { 16 },
        if panel { 168 } else { 423 },
        if panel {
            155
        } else if has_chat {
            78
        } else {
            190
        },
        38,
        active,
    );
    place(DETAIL, x + 20, b - 153, c - 40, 98, panel);
    place(
        SAVE,
        16,
        if loaded { 423 } else { 305 },
        if loaded && active { 110 } else { 190 },
        38,
        !panel && (!loaded || has_chat),
    );
    place(RESTORE, 16, 345, 190, 38, !loaded);
    place(ERASE, 16, 385, 190, 38, !loaded);
    if loaded && !panel {
        label(h, AGENT, &format!("{agent} ▾"));
        label(h, BODY, if body { "正文" } else { "标题" });
        label(h, PIN, if pinned { "仅置顶" } else { "全部" });
    }
    place(AGENT, 16, 168, 99, 34, loaded && !panel);
    place(
        PIN,
        if panel { 16 } else { 116 },
        if panel { 208 } else { 168 },
        if panel { 190 } else { 59 },
        34,
        loaded,
    );
    place(CLOSE, 175, 168, 32, 34, loaded);
    place(SEARCH, 26, 216, 84, 21, loaded && !panel);
    place(BODY, 114, 209, 45, 34, loaded && !panel);
    place(FIND, 160, 209, 46, 34, loaded && !panel);
    place(OLDER, x + c - 265, 75, 58, 32, older);
    place(NEWER, x + c - 205, 75, 58, 32, newer);
    for n in 0..COUNT {
        let id = FIRST + n as i32;
        label(h, id, rows.get(n).map_or("", String::as_str));
        place(id, 16, 246 + 36 * n as i32, 190, 34, n < rows.len());
    }
    place(PREV, 16, 392, 72, 29, page > 0);
    place(NEXT, 134, 392, 72, 29, (page + 1) * COUNT < total);
    place(LOGIN, 12, b - 59, 111, 40, !panel);
    place(FORGET, 123, b - 59, 90, 40, !panel);
    place(MODELS, RAIL + 24, 17, 204, 35, !panel);
    place(CONTEXT, RAIL + 240, 17, 133, 35, active && !panel);
    place(REFRESH, w - 127, 17, 103, 35, !panel);
    place(HISTORY, x, 119, c, b - 308, !empty);
    place(QUOTE, x + c - 145, 75, 145, 32, active && !panel);
    place(INPUT, x + 20, b - 151, c - 40, 54, !panel);
    place(LOCAL, x + 14, b - 88, 110, 34, !panel);
    place(PAUSE, x + 132, b - 88, 73, 34, sending);
    place(TAKE, x + 208, b - 88, 108, 34, sending);
    place(SEND, x + c - 112, b - 91, 98, 40, !panel);
    place(STATUS, x + 8, b - 32, c - 16, 22, true);
    InvalidateRect(h, null(), 0);
}
pub(super) unsafe fn button(h: HWND, event: &DRAWITEMSTRUCT) {
    let id = event.CtlID as i32;
    let mut title = [0u16; 256];
    let len = GetWindowTextW(event.hwndItem, title.as_mut_ptr(), 256);
    let s = String::from_utf16_lossy(&title[..len as usize]);
    UI.with_borrow(|u| {
        let p = |n: i32| n * u.scale / 96;
        let dc = event.hDC;
        let r = event.rcItem;
        let side = matches!(
            id,
            LOGIN
                | FORGET
                | CLEAR
                | TASKS
                | LOAD
                | AGENT
                | PIN
                | BODY
                | FIND
                | RUNS
                | SAVE
                | RESTORE
                | ERASE
                | BACKUP
                | PREV
                | NEXT
                | CLOSE
                | FIRST..=LAST
        );
        let is_row = (FIRST..=LAST).contains(&id);
        let chosen = is_row
            && if let Some(p) = &u.panel {
                p.index == (id - FIRST) as usize
            } else {
                u.active.is_some() && u.active.as_ref() == u.catalog.rows.get((id - FIRST) as usize)
            };
        let pinned = u
            .panel
            .as_ref()
            .map_or(u.catalog.filter.pinned, |p| p.list.failed_only);
        let primary = id == CLEAR || id == SEND;
        let disabled = event.itemState & ODS_DISABLED != 0;
        let focused = event.itemState & ODS_FOCUS != 0;
        let pressed = event.itemState & ODS_SELECTED != 0;
        let base = if side { SIDE } else { BG };
        fill(dc, r, base);
        let color = if pressed {
            if primary {
                0xb3374b
            } else {
                0xf7dfd9
            }
        } else if primary {
            if disabled {
                0xe7c3c0
            } else {
                PURPLE
            }
        } else if chosen
            || focused
            || matches!(id, BACKUP | FIND | RUNS)
            || (id == PIN && pinned)
            || (id == BODY && u.catalog.filter.body)
        {
            TINT
        } else if matches!(id, MODELS | LOCAL | PAUSE | TAKE | QUOTE | CONTEXT) {
            SIDE
        } else {
            base
        };
        round(dc, r, p(18), color);
        let fg = if primary {
            BG
        } else if disabled {
            0xb3a8a5
        } else if chosen
            || id == QUOTE
            || matches!(id, BACKUP | FIND | RUNS)
            || (id == PIN && pinned)
            || (id == BODY && u.catalog.filter.body)
        {
            PURPLE
        } else if matches!(id, FORGET | CLOSE | PREV | NEXT | REFRESH) {
            MUTED
        } else {
            INK
        };
        let icon = match id {
            CLEAR => "\u{e710}",
            LOAD => "\u{e8e5}",
            SAVE => "\u{e74e}",
            RESTORE => "\u{e81c}",
            ERASE => "\u{e74d}",
            BACKUP => "\u{e896}",
            TASKS => "\u{e7f4}",
            LOGIN => "\u{e77b}",
            LOCAL => "\u{e8ef}",
            REFRESH => "\u{e72c}",
            SEND => "\u{e74a}",
            MODELS => "\u{e70d}",
            CLOSE => "\u{e711}",
            FIRST..=LAST => "\u{e8bd}",
            _ => "",
        };
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        let ix = if id == MODELS {
            width - p(32)
        } else if id == CLOSE {
            p(8)
        } else if id == SEND {
            p(17)
        } else {
            p(10)
        };
        if !icon.is_empty() {
            text(
                dc,
                rect(ix, 0, p(24), height),
                icon,
                u.fonts[6],
                if is_row && !chosen { MUTED } else { fg },
                DT_CENTER,
            )
        }
        if id != CLOSE {
            let start = if icon.is_empty() {
                0
            } else if id == MODELS {
                p(14)
            } else if id == SEND {
                p(49)
            } else {
                p(40)
            };
            let end = if id == MODELS { p(35) } else { p(5) };
            let idx = if primary || chosen {
                1
            } else if matches!(id, PREV | NEXT | FORGET | REFRESH) {
                3
            } else {
                0
            };
            text(
                dc,
                rect(start, 0, width - start - end, height),
                &s,
                u.fonts[idx],
                fg,
                if icon.is_empty() { DT_CENTER } else { DT_LEFT },
            );
        }
        if focused && GetFocus() == GetDlgItem(h, id) {
            let f = rect(p(3), p(3), width - p(6), height - p(6));
            DrawFocusRect(dc, &f);
        }
    })
}
pub(in crate::desktop) unsafe fn task_button(
    event: &DRAWITEMSTRUCT,
    scale: i32,
    main: bool,
    stop: bool,
) {
    let p = |n: i32| n * scale / 96;
    let dc = event.hDC;
    let r = event.rcItem;
    let mut title = [0u16; 128];
    let len = GetWindowTextW(event.hwndItem, title.as_mut_ptr(), 128);
    let font = SendMessageW(event.hwndItem, WM_GETFONT, 0, 0) as HFONT;
    let disabled = event.itemState & ODS_DISABLED != 0;
    let down = event.itemState & ODS_SELECTED != 0;
    fill(dc, r, BG);
    let (surface, fg) = if disabled {
        (SIDE, 0xb2a6a0)
    } else if main {
        (if down { 0xaa3946 } else { PURPLE }, BG)
    } else if stop {
        (0xf4f2ff, 0x5348b9)
    } else {
        (if down { TINT } else { SIDE }, INK)
    };
    round(dc, r, p(21), surface);
    text(
        dc,
        r,
        &String::from_utf16_lossy(&title[..len as usize]),
        font,
        fg,
        DT_CENTER,
    );
    if event.itemState & ODS_FOCUS != 0 {
        DrawFocusRect(dc, &rect(p(4), p(4), r.right - p(8), r.bottom - p(8)));
    }
}
pub(super) unsafe fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    UI.with_borrow(|u| {
        if u.fonts.len() < 8 {
            return;
        }
        let p = |n: i32| n * u.scale / 96;
        let r = |x, y, w, l| rect(p(x), p(y), p(w), p(l));
        let w = u.width;
        let b = u.height;
        let (x, c) = margins(w);
        fill(dc, ps.rcPaint, BG);
        fill(dc, r(0, 0, RAIL, b), SIDE);
        fill(dc, r(RAIL, 0, 1, b), LINE);
        fill(dc, r(RAIL, 66, w - RAIL, 1), LINE);
        fill(dc, r(18, b - 73, 186, 1), 0xeee5e3);
        round(dc, r(22, 23, 32, 32), p(20), PURPLE);
        text(dc, r(22, 22, 32, 32), "W", u.fonts[5], BG, DT_CENTER);
        text(dc, r(64, 21, 140, 35), "WULU", u.fonts[5], INK, DT_LEFT);
        if let Some(panel) = &u.panel {
            let item = &panel.list.rows[panel.index];
            let title = u
                .active
                .as_ref()
                .map_or("原对话", |e| e.title.trim_start_matches("•  "));
            text(dc, r(24, 81, 174, 22), "原对话", u.fonts[3], MUTED, DT_LEFT);
            text(dc, r(24, 108, 174, 35), title, u.fonts[1], INK, DT_LEFT);
            text(
                dc,
                r(24, b - 60, 182, 30),
                "历史快照  ·  只读",
                u.fonts[3],
                MUTED,
                DT_LEFT,
            );
            text(
                dc,
                r(x, 15, 112, 34),
                "子任务记录",
                u.fonts[1],
                INK,
                DT_LEFT,
            );
            text(
                dc,
                r(x + 118, 15, c - 238, 34),
                &item.agent,
                u.fonts[0],
                MUTED,
                DT_LEFT,
            );
            let (bg, fg) = match item.status {
                "完成" => (0xf1f8e5, 0x546e19),
                "失败" => (0xf1edff, 0x4337ad),
                _ => (TINT, PURPLE),
            };
            round(dc, r(x + c - 106, 17, 106, 32), p(28), bg);
            text(
                dc,
                r(x + c - 106, 17, 106, 32),
                item.status,
                u.fonts[1],
                fg,
                DT_CENTER,
            );
        }
        if u.book.is_none() {
            text(
                dc,
                r(26, 270, 152, 24),
                "本机对话  ·  加密",
                u.fonts[3],
                MUTED,
                DT_LEFT,
            );
        }
        if u.book.is_some() && u.panel.is_none() {
            round(dc, r(16, 209, 96, 34), p(16), BG);
            if u.catalog.rows.is_empty() {
                text(
                    dc,
                    r(26, 252, 176, 26),
                    "没有匹配的对话",
                    u.fonts[3],
                    MUTED,
                    DT_LEFT,
                );
            }
        }
        let (page, total) = u
            .panel
            .as_ref()
            .map_or((u.catalog.page, u.catalog.total), |p| {
                (p.list.page, p.list.total)
            });
        if u.book.is_some() && total > COUNT {
            text(
                dc,
                r(79, 391, 64, 30),
                &format!("{} / {}", page + 1, total.div_ceil(COUNT)),
                u.fonts[3],
                MUTED,
                DT_CENTER,
            );
        }
        if u.active.is_none() && u.history.is_empty() {
            let cy = (b - 110) / 2;
            let aw = c.min(530);
            let ah = aw * ART_H / ART_W;
            draw_ribbon(
                dc,
                p(x + (c - aw) / 2),
                p(cy - ah + 20),
                p(aw),
                p(ah),
                &u.art,
            );
            text(
                dc,
                r(x, cy + 22, c, 46),
                "今天，想做点什么？",
                u.fonts[4],
                INK,
                DT_CENTER,
            );
            text(
                dc,
                r(x, cy + 75, c, 24),
                "从一个想法开始，或打开一段旧对话。",
                u.fonts[0],
                MUTED,
                DT_CENTER,
            );
        } else {
            let title = if let Some(p) = &u.panel {
                p.title()
            } else {
                u.active
                    .as_ref()
                    .map(|item| &item.title)
                    .or_else(|| u.history.first().map(|t| &t.0))
                    .map(String::as_str)
                    .unwrap_or("对话")
            };
            text(
                dc,
                r(
                    x,
                    74,
                    c - if u
                        .panel
                        .as_ref()
                        .map_or(u.older || !u.offsets.is_empty(), |v| {
                            v.text.more || !v.offsets.is_empty()
                        }) {
                        270
                    } else {
                        150
                    },
                    36,
                ),
                title.trim_start_matches("•  "),
                u.fonts[7],
                INK,
                DT_LEFT,
            );
        }
        for (offset, color) in [(6, 0xfffafa), (4, 0xfdf6f6), (2, 0xf9f0f0), (0, 0xeedddc)] {
            round(
                dc,
                r(
                    x - offset,
                    b - 170 - offset / 2,
                    c + offset * 2,
                    132 + offset * 2,
                ),
                p(36 + offset * 2),
                color,
            );
        }
        round(dc, r(x + 1, b - 169, c - 2, 130), p(34), BG);
    });
    EndPaint(h, &ps);
}

pub(in crate::desktop) unsafe fn draw_ribbon(
    dc: HDC,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    pixels: &[u32],
) {
    assert_eq!(pixels.len(), (ART_W * ART_H) as usize);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: ART_W,
            biHeight: -ART_H,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    SetStretchBltMode(dc, HALFTONE);
    StretchDIBits(
        dc,
        x,
        y,
        width,
        height,
        0,
        0,
        ART_W,
        ART_H,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
