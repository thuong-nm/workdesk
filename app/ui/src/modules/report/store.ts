// The Report view's state: which period it shows, whose work, how it is grouped, and the activity Rust put together for
// it (`report_activity`, DECISIONS D125). The period stays as it was while other modules are visited.
import { create } from 'zustand';
import { api, errorMessage, type Activity } from '@/lib/api';
import { dayCount, MAX_DAYS, periodDays, shiftAnchor, toRange, today, type DayRange, type Period } from './range';

export type GroupBy = 'task' | 'day';

interface ReportState {
  period: Period;
  /** A day of the period shown (day, week, month). */
  anchor: string;
  /** The days of the custom period. */
  custom: DayRange;
  /** Only what this author did (as the report names them); null = everyone. */
  author: string | null;
  /** How a period of several days is listed. */
  groupBy: GroupBy;
  status: 'idle' | 'loading' | 'ready' | 'error';
  error: string | null;
  data: Activity | null;
  /** The days `data` covers. */
  shown: DayRange | null;
  load: () => Promise<void>;
  setPeriod: (period: Period) => void;
  step: (step: -1 | 1) => void;
  goToday: () => void;
  setCustom: (custom: DayRange) => void;
  setAuthor: (author: string | null) => void;
  setGroupBy: (groupBy: GroupBy) => void;
  /** Another process wrote to the database: load again, keeping what is shown meanwhile. */
  reload: () => Promise<void>;
  /** The app switched database: drop what was shown and start again on today. */
  resetForProfile: () => void;
}

/** The days the state asks for. */
export const daysOf = (s: Pick<ReportState, 'period' | 'anchor' | 'custom'>) => periodDays(s.period, s.anchor, s.custom);

/** Why the days asked for cannot be reported, or null. */
export const rangeProblem = (days: DayRange) => (dayCount(days) > MAX_DAYS ? 'tooLong' : null);

const initial = () => {
  const day = today();
  return {
    period: 'day' as Period,
    anchor: day,
    custom: { fromDay: day, toDay: day },
    author: null,
    groupBy: 'task' as GroupBy,
    status: 'idle' as const,
    error: null,
    data: null,
    shown: null,
  };
};

/** Answers to older requests are dropped. */
let latest = 0;

export const useReport = create<ReportState>((set, get) => ({
  ...initial(),

  load: async () => {
    const days = daysOf(get());
    if (rangeProblem(days)) return;
    const request = ++latest;
    // Keep what is shown while the next period loads; a first load shows the loading state.
    if (!get().data) set({ status: 'loading', error: null });
    try {
      const { from, to } = toRange(days);
      const data = await api.reportActivity({ from, to, author: get().author });
      if (request !== latest) return;
      set({ data, shown: days, status: 'ready', error: null });
    } catch (e) {
      if (request !== latest) return;
      set({ status: 'error', error: errorMessage(e) });
    }
  },

  setPeriod: (period) => {
    const s = get();
    if (period === s.period) return;
    // Custom starts from the days shown; the others from the first day shown (a week opens on its Monday).
    const days = daysOf(s);
    set(period === 'custom' ? { period, custom: days } : { period, anchor: s.period === 'custom' ? days.toDay : s.anchor });
    void get().load();
  },
  step: (step) => {
    const s = get();
    if (s.period === 'custom') return;
    set({ anchor: shiftAnchor(s.period, s.anchor, step) });
    void get().load();
  },
  goToday: () => {
    set({ anchor: today(), period: get().period === 'custom' ? 'day' : get().period });
    void get().load();
  },
  setCustom: (custom) => {
    set({ custom });
    void get().load();
  },
  setAuthor: (author) => {
    set({ author });
    void get().load();
  },
  setGroupBy: (groupBy) => set({ groupBy }),
  reload: async () => {
    if (get().status === 'idle') return;
    await get().load();
  },
  resetForProfile: () => {
    latest++;
    set(initial());
  },
}));
