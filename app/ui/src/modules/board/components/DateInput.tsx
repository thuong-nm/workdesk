import { TextInput } from '@/components/ui/Field';
import { useDraft } from '../hooks/useDraft';

/**
 * A calendar day ("YYYY-MM-DD") in a native date field, ruled-line style. Saves on blur or Enter with the new value
 * ("" = cleared); a half-typed date is dropped (the saved day comes back), and so is a value the core refused.
 */
export function DateInput({
  value,
  onSave,
  ...rest
}: {
  id?: string;
  value: string | null;
  min?: string;
  max?: string;
  'aria-labelledby'?: string;
  /** Resolves false when it was not saved. */
  onSave: (value: string) => Promise<boolean>;
}) {
  const stored = value ?? '';
  const date = useDraft(stored);
  return (
    <TextInput
      {...rest}
      type="date"
      value={date.draft}
      min={rest.min || undefined}
      max={rest.max || undefined}
      onFocus={() => date.setFocused(true)}
      onChange={(e) => date.setDraft(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') e.currentTarget.blur();
      }}
      onBlur={(e) => {
        date.setFocused(false);
        // Half typed (e.g. no year yet): the browser reports "" — keep the saved date rather than clearing it.
        if (e.currentTarget.validity.badInput) return date.setDraft(stored);
        if (date.draft === stored) return;
        void onSave(date.draft).then((ok) => {
          if (!ok) date.setDraft(stored);
        });
      }}
    />
  );
}
