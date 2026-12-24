import { EventEmitter } from 'node:events';

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { registerDesktopControl } from './desktopIpc';

const mock = vi.hoisted(() => ({
  handlers: new Map<string, (...args: unknown[]) => unknown>(),
  show: vi.fn(),
  launch: vi.fn(),
}));
vi.mock('electron', () => ({
  app: { isPackaged: false, getAppPath: () => '/fixture', getLocale: () => 'zh', on: vi.fn() },
  dialog: { showMessageBox: mock.show },
  ipcMain: { handle: (name: string, fn: (...args: unknown[]) => unknown) => mock.handlers.set(name, fn) },
}));
vi.mock('node:fs', async original => {
  const real = await original<typeof import('node:fs')>();
  return { ...real, default: { ...real, existsSync: () => true } };
});
vi.mock('./controlDesk', () => ({ startDesktop: mock.launch }));

const original = process.platform;
const arch = process.arch;
const wc = Object.assign(new EventEmitter(), { isDestroyed: () => false, mainFrame: {}, send: vi.fn() });
const event = { sender: wc, senderFrame: wc.mainFrame };
const request = vi.fn(() => true);
const stop = vi.fn();
const view = { id: 'local', seq: 2, phase: 'confirm' };
const call = (channel: string, ...args: unknown[]) => mock.handlers.get('desktop:' + channel)!(...args);

beforeEach(() => {
  vi.clearAllMocks();
  wc.removeAllListeners();
  Object.defineProperty(process, 'platform', { value: 'win32' });
  Object.defineProperty(process, 'arch', { value: 'x64' });
  mock.launch.mockReturnValue({ id: view.id, snapshot: () => view, request, stop });
  registerDesktopControl(() => ({ webContents: wc, isDestroyed: () => false } as never));
});
afterEach(() => {
  Object.defineProperty(process, 'platform', { value: original });
  Object.defineProperty(process, 'arch', { value: arch });
});

describe('built-in desktop control', () => {
  it('runs without a kit and limits the local task to one main frame', () => {
    expect(call('start', { ...event, senderFrame: {} })).toBe(false);
    expect(call('start', event)).toBe(true);
    expect(call('start', event)).toBe(false);
    expect(mock.launch).toHaveBeenCalledOnce();
    expect(call('snapshot', event)).toEqual({ view });
    wc.emit('did-start-navigation');
    expect(stop).toHaveBeenCalledOnce();
  });
  it('denies stale replies, wrong task and cancellation', async () => {
    call('start', event);
    expect(await call('control', event, 'other', 2, 'approve')).toBe(false);
    expect(await call('control', event, 'local', 1, 'approve')).toBe(false);
    expect(mock.show).not.toHaveBeenCalled();
    mock.show.mockResolvedValueOnce({response:0});
    expect(await call('control', event, 'local', 2, 'approve')).toBe(false);
    expect(request).not.toHaveBeenCalled();
  });
  it('never reuses a prompt after the owner task ends', async () => {
    call('start', event);
    mock.show.mockResolvedValueOnce({response:1});
    const pending = call('control', event, 'local', 2, 'approve');
    mock.launch.mock.calls[0][1]({...view,phase:'stopped'});
    expect(await pending).toBe(false);
    expect(request).not.toHaveBeenCalled();
  });
  it('forwards only after affirmative native confirmation', async () => {
    call('start', event);
    mock.show.mockResolvedValueOnce({response:1});
    expect(await call('control', event, 'local', 2, 'approve')).toBe(true);
    expect(request).toHaveBeenCalledWith(2, 'approve');
  });
});
