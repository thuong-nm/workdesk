// The worker side of WorkerRunner (workerRunner.ts): a tool's worker script is `serveWork(work)`. Each run is answered
// with its progress (a message per percent at most), then its result, or that it failed.
import type { Work, WorkContext, WorkMessage, WorkRequest } from './workerRunner';

/**
 * Answers the runner's runs with `work`. `transfer` names buffers of a result to hand over rather than copy (a big
 * `Uint8Array`'s `.buffer`): the worker no longer needs them.
 */
export function serveWork<I, R>(work: Work<I, R>, transfer?: (result: R) => Transferable[]): void {
  // The app's TypeScript setup knows the DOM, not a worker's global scope: these are the two members used here.
  const scope = self as unknown as {
    onmessage: ((event: MessageEvent<WorkRequest<I>>) => void) | null;
    postMessage: (message: WorkMessage<R>, transfer?: Transferable[]) => void;
  };
  scope.onmessage = async (event) => {
    const { id, input } = event.data;
    let reported = 0;
    const context: WorkContext = {
      progress: (fraction) => {
        if (fraction - reported < 0.01 && fraction < 1) return;
        reported = fraction;
        scope.postMessage({ id, kind: 'progress', fraction });
      },
      // Cancelling terminates the worker, so a run here is never asked to stop.
      cancelled: () => false,
    };
    try {
      const result = await work(input, context);
      scope.postMessage({ id, kind: 'done', result }, transfer?.(result) ?? []);
    } catch (e) {
      scope.postMessage({ id, kind: 'failed', message: e instanceof Error ? e.message : String(e) });
    }
  };
}
