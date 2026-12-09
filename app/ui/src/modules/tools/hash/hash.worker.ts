// The Hash tool's worker: reads a file a chunk at a time and feeds every hasher, off the UI thread, reporting progress.
// Cancelling terminates it (runner.ts). Vite bundles it as its own file, served from 'self' (the CSP allows no blob:).
import { serveWork } from '../lib/workerHost';
import { hashFile } from './logic';

serveWork(hashFile);
