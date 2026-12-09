// The SQL Formatter's worker: formats off the UI thread, so a long dump never freezes typing (runner.ts). Vite bundles
// it as its own file, with sql-formatter, served from 'self' like the app's scripts (the CSP allows no blob: or eval).
import { serveWork } from '../lib/workerHost';
import { formatInput } from './logic';

serveWork(formatInput);
