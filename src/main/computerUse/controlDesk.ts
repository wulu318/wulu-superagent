import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { createInterface } from 'node:readline';

import { type ControlIntent, type ControlView, finished, phases } from '../../shared/computerUse/control';

export function startDesktop(binary: string, publish: (view: ControlView) => void, dryRun = false) {
  const id = randomUUID();
  const child = spawn(binary, [dryRun ? '--dry-run' : '--desktop'], {
    windowsHide: true,
    env: { SystemRoot: process.env.SystemRoot, WINDIR: process.env.WINDIR, PATH: process.env.PATH },
    stdio: ['pipe', 'pipe', 'ignore'],
  });
  const lines = createInterface({ input: child.stdout });
  let timer: ReturnType<typeof setTimeout>;
  let watchdog: ReturnType<typeof setTimeout>;
  let current: ControlView | null = null;
  let waiting = true;
  let closed = false;

  function end(phase: ControlView['phase'] = 'stopped') {
    if (closed) return;
    closed = true;
    clearTimeout(timer);
    clearTimeout(watchdog);
    lines.close();
    child.kill();
    publish({ id, seq: current?.seq ?? 0, phase });
  }
  function send(seq: number, command: ControlIntent | 'check') {
    if (closed || !current || current.seq !== seq) return false;
    if (command === 'stop') { end(); return true; }
    if (waiting || !['check','pause','resume','takeover','approve'].includes(command)) return false;
    clearTimeout(timer);
    clearTimeout(watchdog);
    waiting = true;
    watchdog = setTimeout(() => end(), 5000);
    child.stdin.write(JSON.stringify({ seq, command }) + '\n');
    return true;
  }

  watchdog = setTimeout(() => end(), 5000);
  child.on('error', () => end());
  child.stdin.on('error', () => end());
  child.on('close', () => end());
  lines.on('line', line => {
    if (closed) return;
    try {
      const { seq, phase, app } = JSON.parse(line);
      if (!waiting || app !== 'notepad.exe' || !Number.isInteger(seq)
          || seq <= (current?.seq ?? 0) || !phases.includes(phase)) return end();
      current = { id, seq, phase };
      if (finished(phase)) return end(phase);
      waiting = false;
      clearTimeout(watchdog);
      watchdog = setTimeout(() => end(), 120000);
      if (phase === 'observe' || phase === 'verify') {
        timer = setTimeout(() => send(seq, 'check'), phase === 'verify' ? 1800 : 100);
      }
      publish(current);
    } catch { end(); }
  });
  return {
    id,
    stop: () => end(),
    snapshot: () => current,
    request: (seq: number, intent: ControlIntent) => {
      if (!['pause','resume','takeover','approve','stop'].includes(intent)) return false;
      return send(seq, intent);
    },
  };
}
