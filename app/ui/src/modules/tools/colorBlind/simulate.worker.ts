// The Color Blind Simulator's worker: transforms an image's pixels off the UI thread (a large photo is millions of
// them). The result's buffer is handed over, not copied. Vite bundles it as its own file, served from 'self'.
import { serveWork } from '../lib/workerHost';
import { simulate } from './logic';

serveWork(simulate, (result) => [result.buffer]);
