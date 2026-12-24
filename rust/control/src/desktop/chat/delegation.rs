//! A read-only view with its own cursor. Parent chat, selection and draft
//! never enter the worker or the child transcript.
use super::*;
use crate::archive::runs::{RunList, Source};

pub(super) struct Panel {
    pub list: RunList,
    pub index: usize,
    pub offsets: Vec<usize>,
    pub text: Transcript,
    source: Source,
}
impl Panel {
    pub fn title(&self) -> &str {
        &self.list.rows[self.index].title
    }
    pub fn details(&self) -> String {
        let item = &self.list.rows[self.index];
        let source = match self.source {
            Source::Persisted => "运行记录",
            Source::Child => "关联子会话",
            Source::Unavailable => "无可核验的消息",
        };
        format!(
            "任务说明    /    {}  ·  {}  ·  {}\r\n\r\n{}",
            item.agent,
            item.status,
            source,
            item.task.replace('\n', "\r\n")
        )
    }
}
pub(super) unsafe fn navigate(h: HWND, id: i32) {
    if id == RUNS && UI.with_borrow(|u| u.panel.is_some()) {
        UI.with_borrow_mut(|u| u.panel = None);
        label(h, DETAIL, "");
        transcript::render(h, false);
        enable(h);
        SetFocus(GetDlgItem(h, INPUT));
        status(h, "已返回原对话 · 草稿已保留");
        return;
    }
    let Some((book, parent, page, index, failed, offsets)) = UI.with_borrow(|u| {
        let book = u.book.clone()?;
        let parent = u.active.clone()?;
        let Some(p) = &u.panel else {
            return (id == RUNS).then_some((book, parent, 0, 0, false, vec![]));
        };
        let mut page = p.list.page;
        let mut index = 0;
        let mut failed = p.list.failed_only;
        let mut offsets = vec![];
        match id {
            PIN => {
                failed = !failed;
                page = 0;
            }
            PREV if page > 0 => page -= 1,
            NEXT if (page + 1) * COUNT < p.list.total => page += 1,
            FIRST..=LAST => index = (id - FIRST) as usize,
            OLDER if p.text.more => {
                index = p.index;
                offsets = p.offsets.clone();
                offsets.push(offsets.last().copied().unwrap_or(0) + p.text.lines.len())
            }
            NEWER => {
                index = p.index;
                offsets = p.offsets.clone();
                offsets.pop()?;
            }
            _ => return None,
        }
        Some((book, parent, page, index, failed, offsets))
    }) else {
        return;
    };
    run(h, false, move |_, _| {
        let db = book.lock().map_err(|_| "备份已关闭")?;
        let list = db
            .runs(&parent, page, failed)
            .map_err(|_| "子任务表不兼容 · 保留当前页面")?;
        let item = list.rows.get(index).ok_or(if failed {
            "没有失败记录 · 保留当前列表"
        } else {
            "未找到可读取的子任务"
        })?;
        let (source, text) = db
            .run_messages(item, offsets.last().copied().unwrap_or(0))
            .map_err(|_| "子任务消息无法核验 · 保留当前页面")?;
        Ok(Update::Runs(Panel {
            list,
            index,
            offsets,
            text,
            source,
        }))
    });
}
pub(super) unsafe fn show(h: HWND, p: Panel) {
    let note = if p.text.shortened {
        "超长消息已省略"
    } else {
        "仅查看，不执行"
    };
    let info = format!(
        "子任务 · 共 {} 项 · 消息第 {} 页 · {note}",
        p.list.total,
        p.offsets.len() + 1
    );
    label(h, DETAIL, &p.details());
    UI.with_borrow_mut(|u| u.panel = Some(p));
    transcript::render(h, false);
    status(h, &info);
}
