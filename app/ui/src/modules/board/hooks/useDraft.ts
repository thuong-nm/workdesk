import { useState } from 'react';

/**
 * Local draft of one text field. While the field is focused, fresh data (data-changed reloads, other saves) does
 * not overwrite what the user is typing; once it loses focus it follows the stored value again.
 */
export function useDraft(value: string) {
  const [draft, setDraft] = useState(value);
  const [focused, setFocused] = useState(false);
  const [base, setBase] = useState(value);
  if (!focused && base !== value) {
    setBase(value);
    setDraft(value);
  }
  return { draft, setDraft, focused, setFocused };
}
