import { SETTING_AUTO_TRASH_DAYS } from '@/lib/api';
import { S } from '@/lib/strings';
import { useApp } from '@/stores/app';
import { Select } from '@/components/ui/Field';
import { SettingsRow } from '@/settings/Row';

const CHOICES = [1, 3, 7, 14, 30];
const DEFAULT_DAYS = 3;

/** The stored days as core reads them: unset = the default, 0 or unreadable = never. */
function daysOf(value: string | null | undefined): number {
  if (value == null) return DEFAULT_DAYS;
  return /^\d+$/.test(value) ? Number(value) : 0;
}

/** Settings → Board → Finished tasks: after how many days without a change they move to the trash. */
export function AutoTrashSettings() {
  const value = useApp((s) => s.settings[SETTING_AUTO_TRASH_DAYS]);
  const setSetting = useApp((s) => s.setSetting);
  const days = daysOf(value);
  const choices = days === 0 || CHOICES.includes(days) ? CHOICES : [...CHOICES, days].sort((a, b) => a - b);
  return (
    <SettingsRow title={S.settings.autoTrash} detail={S.settings.autoTrashDetail}>
      <Select
        aria-label={S.settings.autoTrash}
        className="w-40 shrink-0"
        value={days}
        disabled={value === undefined}
        onChange={(e) => void setSetting(SETTING_AUTO_TRASH_DAYS, e.target.value)}
      >
        <option value={0}>{S.settings.autoTrashNever}</option>
        {choices.map((d) => (
          <option key={d} value={d}>
            {S.settings.autoTrashAfter(d)}
          </option>
        ))}
      </Select>
    </SettingsRow>
  );
}
