// The QR Code tool's state: the text to make a code of (in memory only, D130), the image being read and what was
// found in it, and the options, which are remembered.
import type { ImageProblem } from '../lib/imageProblem';
import type { ToolChoices } from '../store';
import { LEVELS, MARGIN, SIZE, type Level } from './logic';
import type { ScanOutcome } from './runner';

export type Mode = 'make' | 'read';

/** How reading an image ended: a scan, or an image that would not open (`sniffed`: what its bytes say it is). */
export type ReadOutcome = ScanOutcome | ({ kind: 'badImage' } & ImageProblem);

/** The outcome for the file it was read from: coming back to the tool shows it without a rescan. */
export interface Scan {
  file: File;
  outcome: ReadOutcome;
}

export const DEFAULTS = {
  mode: 'make' as Mode,
  text: '',
  level: 'M' as Level,
  size: SIZE.default as number,
  margin: MARGIN.default as number,
  file: null as File | null,
  scan: null as Scan | null,
};
export type State = typeof DEFAULTS;
export type Patch = (patch: Partial<State>) => void;

export const PERSIST = ['mode', 'level', 'size', 'margin'] as const;
export const CHOICES: ToolChoices<State> = { mode: ['make', 'read'], level: LEVELS };
