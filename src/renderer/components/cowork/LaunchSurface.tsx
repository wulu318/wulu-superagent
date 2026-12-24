import './launch.css';

import { type ReactNode, useState } from 'react';

import { i18nService } from '../../services/i18n';
import type { CoworkSessionSummary } from '../../types/cowork';

type LaunchProps = {
  greeting: string;
  skin: boolean;
  emblem: ReactNode;
  children: ReactNode;
  shortcuts: ReactNode;
  recent: CoworkSessionSummary[];
  open: (id: string) => Promise<unknown>;
};

export default function LaunchSurface({ greeting, skin, emblem, children, shortcuts, recent, open }: LaunchProps) {
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const t = (key: string) => i18nService.t(key);
  async function resume(id: string) {
    if (busy) return;
    setBusy(true);
    setFailed(false);
    try { if (!await open(id)) setFailed(true); }
    catch { setFailed(true); }
    finally { setBusy(false); }
  }
  return (
    <div className="wl-launch" data-custom={skin}>
      <div className="wl-launch-inner">
        <div data-skin-home-copy="true" className="wl-welcome">
          <div className="wl-mark">
            {skin ? emblem : <svg width="48" height="39" viewBox="0 0 44 34" aria-label="WULU" role="img">
              <path d="M3 6L12 27Q13 30 15 26L24 6M21 14L27 27Q29 30 31 26L41 6" stroke="currentColor" strokeWidth="5.5" strokeLinecap="round" fill="none" />
            </svg>}
          </div>
          <h2>{greeting}<span className="wl-join">{t('launchJoin')}</span><span>{t('launchQuestion')}</span></h2>
          <p>{t('launchHint')}</p>
        </div>
        <div className="wl-composer">{children}</div>
        <div className="wl-shortcuts">{shortcuts}</div>
        {recent.length > 0 && <section className="wl-recent" aria-label={t('launchRecent')}>
          <h3>{t('launchRecent')}</h3>
          <div>
            {recent.map(item => (
              <button key={item.id} type="button" title={item.title} disabled={busy} onClick={() => void resume(item.id)}>
                <svg width="16" height="16" viewBox="0 0 24 24" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" fill="none" aria-hidden="true">
                  <path d="M3 4v6h6M3 10a9 9 0 1 1 1 7M12 7v5l3 2" />
                </svg>
                <span dir="auto">{item.title}</span>
                {item.status === 'running' ? <i aria-label={t('coworkStatusRunning')} role="img"/> : <b aria-hidden="true">↗</b>}
              </button>
            ))}
          </div>
          {failed && <p role="alert">{t('launchRetry')}</p>}
        </section>}
      </div>
    </div>
  );
}
