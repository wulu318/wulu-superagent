//! Archive navigation. Database work stays on the worker thread; only a
//! successful response replaces the current list or transcript.
use super::*;

unsafe fn choose(h: HWND, current: usize) -> Option<usize> {
    let names = UI.with_borrow(|u| u.agents.clone());
    if names.len() < 2 {
        status(h, "此备份仅有主智能体");
        return None;
    }
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return None;
    }
    for (i, name) in names.iter().enumerate() {
        let flags = if i == current {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        let name = if i == 0 {
            "主智能体 · main".to_owned()
        } else {
            format!("{} · {}", i, name.replace('&', "&&"))
        };
        if AppendMenuW(menu, MF_STRING | flags, i + 1, wide(&name).as_ptr()) == 0 {
            DestroyMenu(menu);
            return None;
        }
    }
    let mut r = RECT::default();
    GetWindowRect(GetDlgItem(h, AGENT), &mut r);
    let picked = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY,
        r.left,
        r.bottom,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    let index = (picked as usize).checked_sub(1)?;
    (index < names.len() && index != current).then_some(index)
}
pub(super) unsafe fn catalog(h: HWND, id: i32) {
    let Some((book, mut f, current, total)) = UI.with_borrow(|u| {
        Some((
            u.book.clone()?,
            u.catalog.filter.clone(),
            u.catalog.page,
            u.catalog.total,
        ))
    }) else {
        return;
    };
    let mut page = 0;
    match id {
        AGENT => {
            let Some(index) = choose(h, f.agent) else {
                return;
            };
            if !replace_ok(h) {
                return;
            }
            f = crate::archive::Filter {
                agent: index,
                ..Default::default()
            };
        }
        PREV if current > 0 => page = current - 1,
        NEXT if (current + 1) * COUNT < total => page = current + 1,
        BODY | PIN | FIND => {
            let mut buf = [0u16; 97];
            let n = GetWindowTextW(GetDlgItem(h, SEARCH), buf.as_mut_ptr(), 97);
            f.query = String::from_utf16_lossy(&buf[..n as usize])
                .trim()
                .to_string();
            if id == BODY {
                f.body = !f.body
            }
            if id == PIN {
                f.pinned = !f.pinned
            }
        }
        _ => return,
    }
    run(h, false, move |_, _| {
        let db = book.lock().map_err(|_| "备份已关闭")?;
        let list = db
            .search(f, page)
            .map_err(|_| "历史查询失败 · 已保留原结果")?;
        Ok(Update::Catalog(list))
    });
}
pub(super) unsafe fn messages(h: HWND, id: i32) {
    let Some((book, item, offsets, replace)) = UI.with_borrow(|u| {
        let book = u.book.clone()?;
        if (FIRST..=LAST).contains(&id) {
            let item = u.catalog.rows.get((id - FIRST) as usize)?;
            return Some((book, item.clone(), vec![], u.active.as_ref() != Some(item)));
        }
        let item = u.active.clone()?;
        let mut offsets = u.offsets.clone();
        match id {
            OLDER if u.older => {
                offsets.push(offsets.last().copied().unwrap_or(0) + u.original.len())
            }
            NEWER => {
                offsets.pop()?;
            }
            _ => return None,
        }
        Some((book, item, offsets, false))
    }) else {
        return;
    };
    if replace && !replace_ok(h) {
        return;
    }
    run(h, false, move |_, _| {
        let db = book.lock().map_err(|_| "备份已关闭")?;
        let text = db
            .messages(&item, offsets.last().copied().unwrap_or(0))
            .map_err(|_| "该对话无法读取")?;
        Ok(Update::Page(item, offsets, text))
    });
}
