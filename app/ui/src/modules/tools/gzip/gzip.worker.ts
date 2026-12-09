// The GZIP tool's worker: reads a file and compresses or decompresses it with fflate's synchronous streams, off the UI
// thread, reporting progress. Cancelling terminates it (runner.ts). Vite bundles it as its own file, served from 'self'
// (the CSP allows no blob:, which is also why fflate's own async workers can't be used).
import { serveWork } from '../lib/workerHost';
import { runFileJob } from './logic';

// The result's bytes are handed over, not copied: the worker is done with them.
serveWork(runFileJob, (result) => (result.ok ? [result.bytes.buffer as ArrayBuffer] : []));
