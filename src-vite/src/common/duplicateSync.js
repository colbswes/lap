// Both scans replace library-wide tables. Serialize them and fold changes
// arriving mid-scan into one follow-up pass using the latest library inputs.
export function duplicateSync(run, onError) {
  let running = false;
  let pending = false;
  let stopped = false;

  async function refresh() {
    if (stopped) return;
    pending = true;
    if (running) return;
    running = true;
    try {
      while (pending && !stopped) {
        pending = false;
        try {
          await run(() => !pending && !stopped);
        } catch (error) {
          if (!pending && !stopped) onError(error);
        }
      }
    } finally {
      running = false;
    }
  }

  return { refresh, stop() { stopped = true; } };
}
