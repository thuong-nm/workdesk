import type { ReactNode } from 'react';
import { S } from '@/lib/strings';
import { SETTING_AUTO_UPDATE } from '@/lib/api';
import { useApp, useAutoUpdate } from '@/stores/app';
import { useUpdater } from '@/stores/updater';
import { Button } from '@/components/ui/Button';
import { Switch } from '@/components/ui/Switch';

const pct = (downloaded: number, total: number | null) => (total ? Math.min(100, Math.round((downloaded / total) * 100)) : null);

function Row({ title, detail, children }: { title: string; detail?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 py-2">
      <div className="min-w-0">
        <p className="wd-text-body-strong text-ink">{title}</p>
        {detail && <div className="wd-text-body text-ink-muted">{detail}</div>}
      </div>
      {children}
    </div>
  );
}

/** About: version, data file, software update (check now, automatic updates). */
export function AboutSection() {
  const info = useApp((s) => s.info);
  const auto = useAutoUpdate();
  const setSetting = useApp((s) => s.setSetting);
  const { support, phase, info: update, progress, error } = useUpdater();
  const version = info?.version ?? support?.currentVersion ?? '…';
  const check = () => void useUpdater.getState().check({ manual: true });

  let detail: ReactNode = S.update.current(version);
  let action: ReactNode = <Button onClick={check}>{S.update.check}</Button>;
  if (support && !support.supported) {
    detail = support.reason ?? S.update.unsupported;
    action = null;
  } else if (phase === 'checking') {
    detail = S.update.checkingDetail;
    action = <Button disabled>{S.update.checking}</Button>;
  } else if (phase === 'downloading') {
    detail = S.update.downloadingDetail(update?.version ?? '', progress ? pct(progress.downloaded, progress.total) : null);
    action = <Button disabled>{S.update.downloading}</Button>;
  } else if (phase === 'ready' || phase === 'installing') {
    detail = S.update.ready(update?.version ?? '');
    action = (
      <Button disabled={phase === 'installing'} onClick={() => void useUpdater.getState().install()}>
        <span className="mark-under">{phase === 'installing' ? S.update.restarting : S.update.restartNow}</span>
      </Button>
    );
  } else if (phase === 'upToDate') {
    detail = S.update.upToDate(version);
  } else if (phase === 'error') {
    detail = <span className="text-danger">{error}</span>;
    action = <Button onClick={check}>{S.common.retry}</Button>;
  }

  return (
    <div className="flex flex-col">
      <Row title={S.settings.version} detail={`Workdesk ${version}`} />
      {info && <Row title={S.settings.database} detail={<span className="wd-text-code break-all">{info.dbPath}</span>} />}
      <Row title={S.update.title} detail={<span aria-live="polite">{detail}</span>}>
        {action}
      </Row>
      {support?.supported !== false && (
        <Row title={S.update.auto} detail={S.update.autoDetail}>
          <Switch label={S.update.auto} checked={auto} onChange={(v) => void setSetting(SETTING_AUTO_UPDATE, String(v))} />
        </Row>
      )}
    </div>
  );
}
