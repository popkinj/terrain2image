// web/js/worker.js under Node's worker_threads, for cmp.mjs: the same worker code the
// browser runs, given Node's port.
import { parentPort } from "node:worker_threads";
import { serve } from "../../web/js/worker.js";

serve({
  postMessage: (m, transfer) => parentPort.postMessage(m, transfer),
  addEventListener: (type, f) => parentPort.on(type, (data) => f({ data })),
});
