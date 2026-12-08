// What the Tools module keeps: the open tool, the search, and each tool's state. A tool's state (its input, its
// output, its options) lives only in memory while the app runs, so leaving a tool or the module and coming back
// finds it as it was, and closing the app forgets it: what is pasted here may be a token, a password or a key
// (DECISIONS D130). Only the open tool and the options a tool names in `persist` are remembered, on this computer
// (localStorage), like the board's sort.
import { useCallback, useMemo } from 'react';
import { create } from 'zustand';
import { DEFAULT_TOOL, isToolId, type ToolId } from './registry';

const PREFIX = 'workdesk.tools';

function read(key: string): string | null {
  try {
    return window.localStorage.getItem(`${PREFIX}.${key}`);
  } catch {
    return null;
  }
}

function write(key: string, value: string) {
  try {
    window.localStorage.setItem(`${PREFIX}.${key}`, value);
  } catch {
    // Storage full or refused: the choice is simply not remembered.
  }
}

interface ToolsState {
  current: ToolId;
  query: string;
  states: Partial<Record<ToolId, object>>;
  open: (id: ToolId) => void;
  setQuery: (query: string) => void;
}

const remembered = read('last');

export const useTools = create<ToolsState>((set) => ({
  current: remembered && isToolId(remembered) ? remembered : DEFAULT_TOOL,
  query: '',
  states: {},
  open: (current) => {
    set({ current });
    write('last', current);
  },
  setQuery: (query) => set({ query }),
}));

const NONE: readonly never[] = [];
const NO_CHOICES = {};

/**
 * For an option that takes one of a few values, the values it may take. A remembered value outside them (an option
 * a later version renamed or dropped) is forgotten, so the tool starts from its default instead of breaking.
 */
export type ToolChoices<T> = { [K in keyof T]?: readonly T[K][] };

/**
 * The options of `id` this computer remembers: the `persist` keys of `defaults` whose saved value has their type, is
 * a finite number when it is a number, and is one of its `choices` when it has some.
 */
function savedOptions<T extends object>(id: ToolId, defaults: T, persist: readonly (keyof T)[], choices: ToolChoices<T>): Partial<T> {
  if (persist.length === 0) return {};
  try {
    const saved = JSON.parse(read(`options.${id}`) ?? '{}') as Record<string, unknown>;
    const out: Partial<T> = {};
    for (const key of persist) {
      const value = saved[key as string] as T[keyof T];
      if (value === undefined || typeof value !== typeof defaults[key]) continue;
      if (typeof value === 'number' && !Number.isFinite(value)) continue;
      if (choices[key] && !choices[key].includes(value)) continue;
      out[key] = value;
    }
    return out;
  } catch {
    return {};
  }
}

/**
 * A tool's state and a function that changes part of it. It starts as `defaults` with the remembered `persist`
 * options over them (checked against `choices`), and is kept (in memory) for as long as the app runs. Keep
 * `defaults`, `persist` and `choices` the same from one render to the next (module-level constants).
 */
export function useToolState<T extends object>(
  id: ToolId,
  defaults: T,
  persist: readonly (keyof T)[] = NONE,
  choices: ToolChoices<T> = NO_CHOICES,
): [T, (patch: Partial<T>) => void] {
  const stored = useTools((s) => s.states[id]) as T | undefined;
  const initial = useMemo(() => ({ ...defaults, ...savedOptions(id, defaults, persist, choices) }), [id, defaults, persist, choices]);
  const patch = useCallback(
    (change: Partial<T>) => {
      const now = (useTools.getState().states[id] as T | undefined) ?? initial;
      const next = { ...now, ...change };
      useTools.setState((s) => ({ states: { ...s.states, [id]: next } }));
      if (persist.some((key) => key in change)) {
        const options: Partial<T> = {};
        for (const key of persist) options[key] = next[key];
        write(`options.${id}`, JSON.stringify(options));
      }
    },
    [id, initial, persist],
  );
  return [stored ?? initial, patch];
}
