// The Text Comparer's worker: compares off the UI thread, so a long comparison never freezes typing (runner.ts).
// Vite bundles it as its own file, served from 'self' like the app's scripts (the CSP allows no blob: or eval).
import { serveWork } from '../lib/workerHost';
import { compareInput, WORKER_LIMIT_MS, type DiffInput } from './logic';

serveWork((input: DiffInput) => compareInput(input, WORKER_LIMIT_MS));
