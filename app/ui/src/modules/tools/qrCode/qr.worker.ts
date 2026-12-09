// The QR Code tool's worker: looks for a code in an image's pixels with jsQR, off the UI thread (a large photo takes a
// moment). Vite bundles it as its own file, served from 'self' (the CSP allows no blob: workers).
import { serveWork } from '../lib/workerHost';
import { readQr } from './read';

serveWork(readQr);
