// Views sharing the exact same capability can share one timer and one
// metadata request. Settlement reads deliberately bypass this batch.
import type { FileAdapter, FileStamp } from "../../lib/fileWorkspaceClient";

type Stat = NonNullable<FileAdapter["stat"]>;
type Check = (stat: Stat) => Promise<void>;
type Poll = { checks: Set<Check>; timer: ReturnType<typeof setInterval> };
const polling = new WeakMap<FileAdapter, Poll>();

function tick(stat: Stat, checks: Set<Check>) {
  const requests: {
    paths: string[];
    resolve: (stamps: FileStamp[]) => void;
    reject: (error: unknown) => void;
  }[] = [];
  const collect: Stat = (paths) =>
    new Promise((resolve, reject) => requests.push({ paths, resolve, reject }));
  // Each check decides synchronously whether its own pane is visible and idle.
  for (const check of checks) void check(collect);
  if (!requests.length) return;
  const paths = [...new Set(requests.flatMap((r) => r.paths))];
  const run = (paths: string[]) => Promise.resolve().then(() => stat(paths));
  if (paths.length > 64) {
    for (const request of requests)
      void run(request.paths).then(request.resolve, request.reject);
    return;
  }
  void run(paths).then(
    (stamps) => {
      const found = new Map(stamps.map((s) => [s.path, s]));
      for (const request of requests)
        request.resolve(request.paths.flatMap((path) => found.get(path) ?? []));
    },
    (error) => {
      for (const request of requests) request.reject(error);
    },
  );
}

export function pollFiles(adapter: FileAdapter, check: Check) {
  const stat = adapter.stat;
  if (!stat) return () => {};
  let poll = polling.get(adapter);
  if (!poll) {
    const checks = new Set<Check>();
    poll = { checks, timer: setInterval(() => tick(stat, checks), 2000) };
    polling.set(adapter, poll);
  }
  poll.checks.add(check);
  return () => {
    poll.checks.delete(check);
    if (!poll.checks.size) {
      clearInterval(poll.timer);
      polling.delete(adapter);
    }
  };
}
