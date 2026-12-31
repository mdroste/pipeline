// The same grid column holds the requested run while its data or lazy view
// loads. Only the matching detail may mount controls for the run.
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { discoveryTitle } from "../../lib/discoveryClient";
import type {
  AutomationDetail,
  AutomationRef,
} from "../../lib/automationClient";
import Skeleton from "../../ui/Skeleton";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import { RunHeader } from "./RunParts";

export type RunRequest = AutomationRef & {
  name?: string;
  workspaceId?: string | null;
};

export type RunSelection =
  | AutomationDetail
  | {
      kind: "opening";
      request: RunRequest;
      error?: string;
    };

export function runTitle(detail: AutomationDetail) {
  switch (detail.kind) {
    case "task":
      return detail.run.name;
    case "research":
      return detail.run.definition.name;
    case "discovery":
      return discoveryTitle(detail.run.definition.prompt);
  }
}

// An answer or refresh can finish after a newer revision is already shown.
export function newestRun(
  previous: RunSelection | null,
  detail: AutomationDetail,
) {
  return previous?.kind === detail.kind &&
    previous.run.id === detail.run.id &&
    previous.run.revision > detail.run.revision
    ? previous
    : detail;
}

export function RunPane({
  children,
  keyboard,
}: {
  children: ReactNode;
  keyboard: boolean;
}) {
  const pane = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const header = pane.current?.querySelector("header");
    // A slow read must not take focus back from a user who has moved on.
    if (
      keyboard &&
      (document.activeElement === document.body ||
        document.activeElement?.matches(".ui-list-row[data-selected]"))
    ) {
      header?.querySelector("h2")?.focus({ preventScroll: true });
    }
    header?.scrollIntoView?.({ block: "nearest" });
  }, [keyboard]);
  return (
    <div ref={pane} className="task-run-pane">
      {children}
    </div>
  );
}

export function LoadingRun({
  title,
  onClose,
  error,
  onRetry,
}: {
  title: string;
  onClose: () => void;
  error?: string;
  onRetry?: () => void;
}) {
  return (
    <section className="task-detail" aria-label="Opening automation">
      <RunHeader title={title} onClose={onClose} />
      {error ? (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={onRetry}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      ) : (
        <Skeleton label="Loading automation details…" lines={5} />
      )}
    </section>
  );
}
