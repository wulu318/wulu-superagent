use super::*;
use crate::archive::context::Context;

pub(super) unsafe fn load(h: HWND, page: usize) {
    let Some((book, item)) = UI.with_borrow(|u| Some((u.book.clone()?, u.active.clone()?))) else {
        return;
    };
    run(h, false, move |_, _| {
        let db = book.lock().map_err(|_| "备份已关闭")?;
        let info = db.context(&item, page).map_err(|_| "无法读取目标与分叉")?;
        Ok(Update::Context(info))
    })
}
pub(super) unsafe fn show(h: HWND, mut info: Context) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        status(h, "无法打开会话菜单");
        return;
    }
    let add = |id: usize, name: &str| {
        AppendMenuW(menu, MF_STRING, id, wide(&name.replace('&', "&&")).as_ptr()) != 0
    };
    let mut ok = add(1, "查看目标与用量");
    if let Some(parent) = &info.parent {
        ok &= add(2, &format!("返回来源  ·  {}", parent.title))
    }
    for (i, branch) in info.branches.iter().enumerate() {
        ok &= add(i + 10, &format!("分叉  ·  {}", branch.title));
    }
    if info.page > 0 {
        ok &= add(3, "上一页分叉")
    }
    if info.more {
        ok &= add(4, "下一页分叉")
    }
    let mut r = RECT::default();
    GetWindowRect(GetDlgItem(h, CONTEXT), &mut r);
    let choice = if ok {
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            r.left,
            r.bottom,
            0,
            h,
            null(),
        )
    } else {
        0
    };
    DestroyMenu(menu);
    status(h, "只读快照 · 不执行目标或切换工作树");
    match choice {
        1 => {
            MessageBoxW(
                h,
                wide(&info.summary()).as_ptr(),
                wide("伍陆 · 目标快照").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        3 if info.page > 0 => load(h, info.page - 1),
        4 if info.more => load(h, info.page + 1),
        n => {
            let target = match n {
                2 => info.parent.take(),
                i if i >= 10 => info.branches.into_iter().nth(i as usize - 10),
                _ => None,
            };
            let Some(item) = target else { return };
            if !replace_ok(h) {
                return;
            }
            let Some(book) = UI.with_borrow(|u| u.book.clone()) else {
                return;
            };
            run(h, false, move |_, _| {
                let db = book.lock().map_err(|_| "备份已关闭")?;
                let text = db.messages(&item, 0).map_err(|_| "无法打开关联会话")?;
                Ok(Update::Page(item, vec![], text))
            });
        }
    }
}
