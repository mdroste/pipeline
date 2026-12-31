import { appClient } from "../../lib/appClient";
import type { QueuedRun } from "../../lib/reviewTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { notify } from "../DialogService";

/** The queue snapshot determines which action is available, even after reload. */
export function paddleAction(run: QueuedRun) {
  if (run.status !== "running" || run.paddlePaused == null) return;
  const paused = run.paddlePaused;
  return {
    label: paused ? "Resume parsing" : "Pause parsing",
    run: () => {
      void appClient
        .setPaddlePaused(run.key, !paused)
        .catch((error: unknown) =>
          notify(workbenchErrorMessage(error), "error"),
        );
    },
  };
}
