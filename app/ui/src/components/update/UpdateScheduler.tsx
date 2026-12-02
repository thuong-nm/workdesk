import { useEffect } from 'react';
import { useApp, useAutoUpdate } from '@/stores/app';
import { CHECK_INTERVAL_MS, FIRST_CHECK_DELAY_MS, useUpdater } from '@/stores/updater';
import { SETTING_AUTO_UPDATE } from '@/lib/api';

/** Background checks: ~10 s after start, then every 6 h, while "Update automatically" is on and supported. */
export function UpdateScheduler() {
  const loaded = useApp((s) => s.settings[SETTING_AUTO_UPDATE] !== undefined);
  const auto = useAutoUpdate();
  useEffect(() => {
    if (!loaded) return;
    let cancelled = false;
    let first: ReturnType<typeof setTimeout> | undefined;
    let every: ReturnType<typeof setInterval> | undefined;
    void useUpdater
      .getState()
      .loadSupport()
      .then((s) => {
        if (cancelled || !s?.supported || !auto) return;
        first = setTimeout(() => void useUpdater.getState().check(), FIRST_CHECK_DELAY_MS);
        every = setInterval(() => void useUpdater.getState().check(), CHECK_INTERVAL_MS);
      });
    return () => {
      cancelled = true;
      clearTimeout(first);
      clearInterval(every);
    };
  }, [auto, loaded]);
  return null;
}
