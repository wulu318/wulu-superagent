import fs from 'node:fs';
import path from 'node:path';

import { app, type BrowserWindow, dialog, ipcMain, type IpcMainInvokeEvent } from 'electron';

import { type ControlIntent, finished } from '../../shared/computerUse/control';
import { startDesktop } from './controlDesk';

export function registerDesktopControl(getWindow: () => BrowserWindow | null) {
  let active: ReturnType<typeof startDesktop> | undefined;
  let prompting = false;
  const binary = app.isPackaged
    ? path.join(process.resourcesPath, 'wulu-control.exe')
    : path.join(app.getAppPath(), 'rust/control/target/release/wulu-control.exe');
  const available = () => process.platform === 'win32' && process.arch === 'x64' && fs.existsSync(binary);
  function trusted(e: IpcMainInvokeEvent) {
    const win = getWindow();
    return win && !win.isDestroyed() && win.webContents === e.sender && e.senderFrame === e.sender.mainFrame ? win : null;
  }

  ipcMain.handle('desktop:snapshot', e => trusted(e) && available() ? { view: active?.snapshot() ?? null } : null);
  ipcMain.handle('desktop:start', e => {
    const win = trusted(e);
    if (!win || !available() || active || prompting) return false;
    const owner = win.webContents;
    const stop = () => active?.stop();
    active = startDesktop(binary, view => {
      if (finished(view.phase)) {
        active = undefined;
        owner.removeListener('destroyed', stop);
        owner.removeListener('did-start-navigation', stop);
        owner.removeListener('render-process-gone', stop);
      }
      if (!owner.isDestroyed()) owner.send('desktop:view', view);
    });
    owner.once('destroyed', stop);
    owner.once('did-start-navigation', stop);
    owner.once('render-process-gone', stop);
    return true;
  });
  ipcMain.handle('desktop:control', async (e, id: string, seq: number, intent: ControlIntent) => {
    const win = trusted(e);
    const task = active;
    if (!win || !task || task.id !== id || task.snapshot()?.seq !== seq) return false;
    if (intent === 'approve') {
      if (prompting || task.snapshot()?.phase !== 'confirm') return false;
      prompting = true;
      try {
        const zh = app.getLocale().startsWith('zh');
        const { response } = await dialog.showMessageBox(win, {
          type: 'question', defaultId: 0, cancelId: 0, noLink: true,
          buttons: zh ? ['取消', '启动一次'] : ['Cancel', 'Launch once'],
          message: zh ? '启动 Windows 记事本？' : 'Launch Windows Notepad?',
          detail: zh ? '仅在仍未检测到窗口时启动系统目录中的 notepad.exe，不输入文字或保存文件。'
            : 'Run system notepad.exe only if the window is still absent. No typing or saving.',
        });
        if (response !== 1 || active !== task || !trusted(e)) return false;
      } finally { prompting = false; }
    }
    return task.request(seq, intent);
  });
  app.on('before-quit', () => active?.stop());
}
