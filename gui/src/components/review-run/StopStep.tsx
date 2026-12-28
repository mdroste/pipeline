// A stop belongs to the running review and pass, even when the researcher
// switches between Now and the inspector while the request is in flight.
import { useState } from "react";
import { appClient } from "../../lib/appClient";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import Notice from "../../ui/Notice";

type StopState = "stopping" | "checking" | "unknown" | "retry" | "ended";

/** The live view decides which steps can be stopped. After a rejection,
 *  also check the queue before offering to repeat that specific request. */
export function useStepStops(runKey: string, allowed: boolean) {
  const [requests, setRequests] = useState<ReadonlyMap<string, StopState>>(
    new Map(),
  );
  const set = (key: string, state: StopState) =>
    setRequests((current) => new Map(current).set(key, state));
  const check = async (passKey: string) => {
    set(passKey, "checking");
    try {
      const queue = await appClient.runQueue();
      const run = queue.runs.find((item) => item.key === runKey);
      const running =
        run?.status === "running" &&
        run.stages?.some(
          (stage) =>
            stage.status === "active" && stage.passes[passKey] === "running",
        );
      set(
        passKey,
        running === undefined ? "unknown" : running ? "retry" : "ended",
      );
    } catch {
      set(passKey, "unknown");
    }
  };
  const stop = async (passKey: string) => {
    set(passKey, "stopping");
    try {
      await appClient.cancelPass({ runKey, passKey });
      // Let live progress confirm the outcome, including a step that finished
      // just as the request arrived.
    } catch {
      await check(passKey);
    }
  };
  return (passKey?: string) => {
    if (!allowed || !passKey) return null;
    const state = requests.get(passKey);
    return {
      state,
      onSelect: () =>
        state === "unknown" ? void check(passKey) : void stop(passKey),
    };
  };
}

export type StepStops = ReturnType<typeof useStepStops>;
type Request = ReturnType<StepStops>;

/** The button and its context-menu equivalent are replaced by the inline
 *  recovery action while a failed request needs attention. */
export function StopStepButton({
  request,
  quiet,
}: {
  request: Request;
  quiet?: boolean;
}) {
  if (!request || (request.state && request.state !== "stopping")) return null;
  return (
    <Button
      size="sm"
      variant={quiet ? "quiet" : "default"}
      disabled={request.state === "stopping"}
      onClick={request.onSelect}
    >
      <Icon name="stop" className="h-3.5 w-3.5" />
      {request.state === "stopping" ? "Stopping…" : "Stop step"}
    </Button>
  );
}

export function StopStepNotice({
  request,
  label,
}: {
  request: Request;
  label: string;
}) {
  if (!request?.state || request.state === "stopping") return null;
  const { state } = request;
  if (state === "ended")
    return (
      <Notice role="status" className="mt-2">
        {label} is no longer running.
      </Notice>
    );
  return (
    <Notice
      tone="error"
      role="alert"
      className="mt-2"
      action={
        state !== "checking" && (
          <Button size="sm" onClick={request.onSelect}>
            {state === "unknown" ? "Check status" : "Retry"}
          </Button>
        )
      }
    >
      Couldn’t stop {label}.{" "}
      {state === "checking"
        ? "Checking its status…"
        : state === "unknown"
          ? "Couldn’t check its current status."
          : "The step is still running."}
    </Notice>
  );
}
