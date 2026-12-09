// The Regular Expression tool's worker: runs one expression at a time off the UI thread, so a run that never ends
// (catastrophic backtracking) can be stopped by terminating the worker (runner.ts). Vite bundles it as its own file,
// served from 'self' like the app's scripts (the CSP allows no blob: or eval).
import { serveWork } from '../lib/workerHost';
import { runRegex } from './logic';

serveWork(runRegex);
