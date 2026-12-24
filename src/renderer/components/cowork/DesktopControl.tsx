import { useEffect, useState } from 'react';

import { type ControlIntent, type ControlView, finished } from '../../../shared/computerUse/control';
import { i18nService } from '../../services/i18n';

const labels = {
  observe: 'desktopObserve', confirm: 'desktopConfirm', verify: 'desktopVerify',
  paused: 'desktopPaused', manual: 'desktopManual', done: 'desktopDone',
  stopped: 'desktopStopped', unverified: 'desktopUnverified',
};
const button = 'rounded-lg px-2 py-1 text-xs font-medium hover:bg-surface-hover focus-visible:ring-2 focus-visible:ring-primary';

export function useDesktopControl(enabled: boolean, closeMenu: () => void) {
  const [available, setAvailable] = useState(false);
  const [view, setView] = useState<ControlView | null>(null);
  const [error, setError] = useState(false);
  const api = window.electron.desktop;
  const t = (key: string) => i18nService.t(key);
  useEffect(() => {
    if (!enabled || !api || window.electron.platform !== 'win32') return;
    let changed = false;
    const unsubscribe = api.onView(next => {
      changed = true;
      setAvailable(true);
      setError(false);
      setView(next);
    });
    void api.snapshot().then(snapshot => {
      if (snapshot && !changed) {
        setAvailable(true);
        setView(snapshot.view);
      }
    }).catch(() => {});
    return () => { changed = true; unsubscribe(); };
  }, [api, enabled]);

  if (!available || !enabled) return { menuItem: null, panel: null };
  const act = (intent: ControlIntent) => {
    if (view) void api.control(view.id, view.seq, intent).catch(() => setError(true));
  };
  const menuItem = (
      <button type="button" role="menuitem" disabled={!!view && !finished(view.phase)}
        className="flex w-full items-center gap-2.5 px-3 py-2 text-left text-sm text-foreground hover:bg-surface-raised disabled:opacity-50"
        onClick={() => {
        closeMenu();
        void api.start().then(ok => setError(!ok)).catch(() => setError(true));
      }}>
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" className="h-5 w-5 shrink-0 text-secondary">
          <rect x="2" y="4" width="20" height="14" rx="2" /><path d="M12 18v3m-5 0h10" />
        </svg>
        {t('desktopStart')}
      </button>
  );
  if (!view) return { menuItem, panel: error ? <span role="alert">{t('desktopFailure')}</span> : null };
  const { phase } = view;
  const held = phase === 'paused' || phase === 'manual';
  const step = phase === 'observe' ? 1 : phase === 'confirm' ? 2 : 3;
  const panel = (
    <section className="mb-2 flex flex-wrap items-center gap-2 rounded-xl border border-border bg-surface-raised p-3 text-xs text-foreground">
      <div className="min-w-0 flex-1 basis-44" role="status" aria-live="polite">
        <div className="font-semibold">{t('desktopTitle')}
          {!held && !finished(phase) && <span className="ml-2 text-secondary">{step}/3</span>}
        </div>
        <div className="mt-1 text-secondary">{t(error ? 'desktopFailure' : labels[phase])}</div>
      </div>
      {finished(phase) ? (
        <button type="button" className={button} onClick={() => setView(null)}>{t('desktopClose')}</button>
      ) : (
        <div className="flex flex-wrap gap-1">
          {phase === 'confirm' && <button type="button" className="rounded-lg bg-foreground px-3 py-1.5 font-medium text-background" onClick={() => act('approve')}>{t('desktopApprove')}</button>}
          <button type="button" className={button} onClick={() => act(held ? 'resume' : 'pause')}>{t(held ? 'desktopResume' : 'desktopPause')}</button>
          {phase !== 'manual' && <button type="button" className={button} onClick={() => act('takeover')}>{t('computerTakeover')}</button>}
          <button type="button" className={button + ' text-red-600 dark:text-red-400'} onClick={() => act('stop')}>{t('desktopStop')}</button>
        </div>
      )}
    </section>
  );
  return { menuItem, panel };
}
