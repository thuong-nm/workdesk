// The JSONPath Tester's worker: runs one query at a time off the UI thread, so a match() or search() pattern that
// backtracks for ever, or a huge document, can be stopped by terminating the worker (runner.ts). Vite bundles it as
// its own file, served from 'self' like the app's scripts (the CSP allows no blob: or eval).
import { serveWork } from '../lib/workerHost';
import { runJsonPath } from './logic';

serveWork(runJsonPath);
