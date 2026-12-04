import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { api, errorMessage, type BackgroundChanges, type BackgroundSettings } from '@/lib/api';
import { S } from '@/lib/strings';
import { toastError } from '@/stores/toasts';
import { Switch } from '@/components/ui/Switch';
import { ErrorState, LoadingState } from '@/components/states/States';
import { SettingsRow as Row } from './Row';

type Toggle = keyof BackgroundChanges;

/**
 * Settings → Background & notifications: keep running in the system tray when the window closes, start with the
 * computer, and which system notifications Rust shows. They belong to this computer, not to an account.
 */
export function BackgroundSection() {
  const [settings, setSettings] = useState<BackgroundSettings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const groupId = useId();
  // An answer that arrives after a newer change is dropped.
  const request = useRef(0);

  const load = useCallback(() => {
    const req = ++request.current;
    api.backgroundGet().then(
      (loaded) => {
        if (req === request.current) setSettings(loaded);
      },
      (e) => {
        if (req === request.current) setError(errorMessage(e));
      },
    );
  }, []);
  useEffect(load, [load]);

  const retry = () => {
    setError(null);
    load();
  };
  if (error) return <ErrorState title={S.settings.backgroundLoadFailed} error={error} onRetry={retry} className="py-4" />;
  if (!settings) return <LoadingState className="py-4" />;

  const change = async (key: Toggle, value: boolean) => {
    const req = ++request.current;
    const before = settings;
    setSettings({ ...settings, [key]: value });
    try {
      const saved = await api.backgroundSet({ [key]: value });
      if (req === request.current) setSettings(saved);
    } catch (e) {
      if (req === request.current) setSettings(before);
      toastError(S.common.settingFailed, e);
    }
  };
  const toggle = (key: Toggle, title: string, detail: string) => (
    <Row title={title} detail={detail}>
      <Switch label={title} checked={settings[key]} onChange={(v) => void change(key, v)} />
    </Row>
  );

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col">
        {toggle('runInBackground', S.settings.runInBackground, S.settings.runInBackgroundDetail)}
        {settings.autostartAvailable && toggle('autostart', S.settings.autostart, S.settings.autostartDetail)}
      </div>
      <div role="group" aria-labelledby={groupId}>
        <h3 id={groupId} className="field-label">
          {S.settings.systemNotifications}
        </h3>
        <p className="wd-text-body text-ink-muted">{S.settings.systemNotificationsDetail}</p>
        <div className="mt-2 flex flex-col">
          {toggle('notifyGeneral', S.settings.notifyGeneral, S.settings.notifyGeneralDetail)}
          {toggle('notifyInvitations', S.settings.notifyInvitations, S.settings.notifyInvitationsDetail)}
          {toggle('notifyDue', S.settings.notifyDue, S.settings.notifyDueDetail)}
        </div>
      </div>
    </div>
  );
}
