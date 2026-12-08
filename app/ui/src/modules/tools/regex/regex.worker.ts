// The Regular Expression tool's worker: runs one expression at a time off the UI thread, so a run that never ends
// (catastrophic backtracking) can be stopped by terminating the worker (runner.ts). Vite bundles it as its own file,
// served from 'self' like the app's scripts (the CSP allows no blob: or eval).
import { runRegex, type RegexRequest, type RegexResponse } from './logic';

// The app's TypeScript setup knows the DOM, not a worker's global scope: these are the two members used here.
const scope = self as unknown as {
  onmessage: ((event: MessageEvent<RegexRequest>) => void) | null;
  postMessage: (message: RegexResponse) => void;
};

scope.onmessage = (event) => scope.postMessage({ id: event.data.id, result: runRegex(event.data.input) });
