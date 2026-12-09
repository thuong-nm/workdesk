// The XML / XSD tool's worker. xmllint-wasm runs each check in a worker of its own, started from here, so stopping
// this one (a new input, or the time limit in runner.ts) stops xmllint with it. Vite bundles both workers and the
// .wasm file as files served from 'self'; compiling the WebAssembly is what the CSP's 'wasm-unsafe-eval' allows (D134).
import { validateXML } from 'xmllint-wasm';
import { serveWork } from '../lib/workerHost';
import { validateWith, type ValidateXml, type XsdInput } from './logic';

serveWork((input: XsdInput) => validateWith(validateXML as ValidateXml, input));
