import { useEffect, useRef, useState } from "react";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import useTabList from "../../hooks/useTabList";
import { appClient } from "../../lib/appClient";
import { copyToClipboard } from "../../lib/clipboard";
import { fmtTokens, sessionName } from "../../lib/consolePresentation";
import {
  fmtElapsed,
  type DisplayStage,
  type DisplaySubitem,
} from "../../lib/progressStages";
import type { RunSelection, StepActivity } from "../../lib/runInspector";
import type { PassStatus, PassTiming } from "../../lib/reviewRuntimeTypes";
import RequestDetails from "../console/RequestDetails";
import ResponseBody from "../console/ResponseBody";
import "../console/console.css";
import "./reviewRun.css";
import { StatusDot } from "../PipelineProgress";
import ActivityLog from "./ActivityLog";

type Tab = "output" | "activity" | "request";
const TAB_LABELS: Record<Tab, string> = {
  output: "Output",
  activity: "Activity",
  request: "Request",
};

function stageStatus(stage: DisplayStage): PassStatus {
  if (stage.status === "active") return "running";
  if (stage.status === "failed") return "error";
  if (stage.status === "done") return "done";
  if (stage.status === "skipped") return "skipped";
  return "pending";
}

/** The "‹ Now" button and the stage a step belongs to. */
export function BackToNow({
  onBack,
  context,
}: {
  onBack: () => void;
  context?: string;
}) {
  return (
    <div className="flex min-w-0 items-center gap-2 text-ui-meta text-ink-muted">
      <button
        type="button"
        onClick={onBack}
        title="Back to Now (Esc)"
        className="inline-flex h-6 flex-none items-center gap-0.5 rounded-ui-sm border border-line-strong bg-surface pl-1 pr-2 text-xs font-semibold text-ink transition-colors hover:bg-sunken focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--ui-selection-indicator)]"
      >
        <Icon name="chevron-left" className="h-3.5 w-3.5" />
        Now
      </button>
      {context && <span className="truncate">{context}</span>}
      <kbd className="flex-none rounded-[4px] border border-line-strong px-1 font-mono text-ui-meta text-ink-muted">
        Esc
      </kbd>
    </div>
  );
}

/**
 * One step of the review: what it wrote (rendered), what it logged, and the
 * request it sent. A running step streams here; the page never switches away
 * from it when the review moves on.
 */
export default function StepInspector({
  runKey,
  selection,
  stage,
  item,
  activity,
  now,
  passTimes,
  runActive,
  allowPassCancellation,
  onBack,
}: {
  runKey: string;
  selection: Extract<RunSelection, { kind: "pass" | "stage" }>;
  stage: DisplayStage;
  item: DisplaySubitem | null;
  activity: StepActivity;
  now: number;
  passTimes: Record<string, PassTiming>;
  /** The review is still running, so a response may still be streaming. */
  runActive: boolean;
  allowPassCancellation: boolean;
  onBack: () => void;
}) {
  const label = item?.label ?? stage.label;
  const reported = item?.status ?? stageStatus(stage);
  // A step still marked running when the review stopped did not finish.
  const stopped = !runActive && reported === "running";
  const status: PassStatus = stopped
    ? stage.cancelled
      ? "skipped"
      : "error"
    : reported;
  const passKey = selection.kind === "pass" ? selection.key : undefined;
  const times = passKey ? passTimes[passKey] : undefined;
  const elapsed = times ? fmtElapsed((times.end ?? now) - times.start) : null;
  const { calls, usage, lines } = activity;

  const tabs: Tab[] =
    selection.kind === "pass" || calls.length > 0
      ? ["output", "activity", "request"]
      : ["activity"];
  const [tab, setTab] = useState<Tab>(tabs[0]);
  const current = tabs.includes(tab) ? tab : tabs[0];
  const tabList = useTabList(tabs, current, setTab);

  // A retry or provider fallback adds calls; show the newest unless the
  // reader picked one.
  const [pickedCall, setPickedCall] = useState<number | null>(null);
  const newest =
    [...calls].reverse().find((call) => call.response) ??
    calls[calls.length - 1];
  const call = calls.find((entry) => entry.id === pickedCall) ?? newest;
  const response = call?.response;
  const streaming = runActive && response?.state === "streaming";

  const [stopping, setStopping] = useState(false);
  const [source, setSource] = useState(false);
  const [copied, setCopied] = useState(false);
  const [follow, setFollow] = useState(true);
  const reader = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (follow && streaming && reader.current)
      reader.current.scrollTop = reader.current.scrollHeight;
  }, [response, follow, streaming]);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1600);
    return () => clearTimeout(timer);
  }, [copied]);

  const statusText = stopped
    ? stage.cancelled
      ? "Stopped with the review"
      : "Did not finish"
    : status === "running"
      ? `Running${elapsed ? ` · ${elapsed}` : ""}`
      : status === "done"
        ? `Done${elapsed ? ` · ${elapsed}` : ""}`
        : status === "error"
          ? `Failed${elapsed ? ` after ${elapsed}` : ""}`
          : status === "skipped"
            ? "Skipped"
            : "Not started";
  const request = call?.request;
  const model = request
    ? [request.provider_label, request.model].filter(Boolean).join(" · ")
    : null;

  const emptyOutput =
    status === "pending"
      ? "This step hasn’t started yet."
      : status === "running"
        ? "Waiting for model output. Some providers send text only when the step finishes; Activity shows progress in the meantime."
        : "No output was captured for this step. Activity shows what it did.";

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="border-b border-line px-6 pt-4">
        <BackToNow
          onBack={onBack}
          context={item && item.label !== stage.label ? stage.label : undefined}
        />
        <div className="mt-2.5 flex items-start justify-between gap-4">
          <h2 className="min-w-0 text-lg font-semibold leading-6 text-ink">
            {label}
          </h2>
          {status === "running" && passKey && allowPassCancellation && (
            <Button
              size="sm"
              disabled={stopping}
              onClick={() => {
                setStopping(true);
                void appClient
                  .cancelPass({ passKey, runKey })
                  .catch(() => setStopping(false));
              }}
            >
              <Icon name="stop" className="h-3.5 w-3.5" />
              {stopping ? "Stopping…" : "Stop step"}
            </Button>
          )}
        </div>
        <div className="mt-1.5 flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-ink-muted">
          <span
            className={`inline-flex items-center gap-1.5 ${
              status === "running"
                ? "text-running"
                : status === "error"
                  ? "text-danger"
                  : ""
            }`}
          >
            <StatusDot status={status} />
            <span className="tabular-nums">{statusText}</span>
          </span>
          {model && <span className="truncate">{model}</span>}
          {usage && (
            <span className="tabular-nums">
              {fmtTokens(usage.input)} in · {fmtTokens(usage.output)} out
            </span>
          )}
        </div>
        <div
          role="tablist"
          aria-label="Step details"
          className="-mx-2.5 mt-2 flex gap-0.5 pb-1.5"
        >
          {tabs.map((id) => (
            <button key={id} {...tabList.tabProps(id)} className="ui-tab">
              {TAB_LABELS[id]}
              {id === "activity" && (
                <span className="ml-1.5 text-ui-meta tabular-nums">
                  {lines.length}
                </span>
              )}
            </button>
          ))}
        </div>
      </header>

      {current === "output" && (
        <div
          {...tabList.panelProps("output")}
          ref={reader}
          className="min-h-0 flex-1 overflow-auto focus-visible:outline-none"
          onScroll={() => {
            const element = reader.current;
            if (!element || !streaming) return;
            const atEnd =
              element.scrollHeight - element.scrollTop - element.clientHeight <
              24;
            if (atEnd !== follow) setFollow(atEnd);
          }}
        >
          <div className="mx-auto max-w-3xl px-6 py-5">
            <div className="flex flex-wrap items-center gap-2 text-xs text-ink-muted">
              {calls.length > 1 && (
                <select
                  aria-label="Model call"
                  className="ui-input h-7 w-auto max-w-full py-0 text-xs"
                  value={call?.id ?? ""}
                  onChange={(event) =>
                    setPickedCall(Number(event.target.value))
                  }
                >
                  {calls.map((entry, index) => (
                    <option key={entry.id} value={entry.id}>
                      Call {index + 1} ·{" "}
                      {sessionName(entry.label, entry.request)}
                    </option>
                  ))}
                </select>
              )}
              {response && (
                <span>
                  {response.state === "complete"
                    ? "Response complete"
                    : response.state === "error"
                      ? "The call failed"
                      : streaming
                        ? "Live output"
                        : "Partial output · the call ended"}
                </span>
              )}
              {response && (
                <span className="ml-auto flex items-center gap-1.5">
                  {streaming && !follow && (
                    <Button
                      size="sm"
                      variant="quiet"
                      onClick={() => setFollow(true)}
                    >
                      Follow output
                    </Button>
                  )}
                  <Button
                    size="sm"
                    variant="quiet"
                    aria-pressed={source}
                    onClick={() => setSource((value) => !value)}
                  >
                    Source
                  </Button>
                  <Button
                    size="sm"
                    disabled={!response.text}
                    onClick={async () =>
                      setCopied(await copyToClipboard(response.text))
                    }
                  >
                    <Icon name="copy" className="h-3.5 w-3.5" />
                    {copied ? "Copied" : "Copy"}
                  </Button>
                </span>
              )}
            </div>
            {response ? (
              <>
                <article className="mt-3 rounded-ui-lg border border-line bg-surface px-6 py-5">
                  <div className="console-output-reader run-output">
                    <ResponseBody
                      key={call?.id}
                      text={
                        response.text ||
                        "The provider returned an empty response."
                      }
                      source={source}
                      followTail={follow && streaming}
                      onPause={() => setFollow(false)}
                    />
                  </div>
                </article>
                {response.truncated && (
                  <p className="mt-2 text-xs text-ink-muted">
                    This preview stops at 64 KiB. The full output is saved with
                    the review.
                  </p>
                )}
              </>
            ) : (
              <p className="mt-2 max-w-prose text-sm leading-6 text-ink-muted">
                {emptyOutput}
              </p>
            )}
          </div>
        </div>
      )}

      {current === "activity" && (
        <div
          {...tabList.panelProps("activity")}
          className="flex min-h-0 flex-1 flex-col focus-visible:outline-none"
        >
          <ActivityLog
            lines={lines}
            empty={
              status === "pending"
                ? "This step hasn’t started yet."
                : "Nothing logged for this step yet."
            }
          />
        </div>
      )}

      {current === "request" && (
        <div
          {...tabList.panelProps("request")}
          className="min-h-0 flex-1 overflow-auto focus-visible:outline-none"
        >
          <div className="mx-auto max-w-3xl px-6 py-5">
            {request ? (
              <RequestDetails
                request={request}
                usage={call?.usage}
                copyText={copyToClipboard}
              />
            ) : (
              <p className="text-sm text-ink-muted">
                {status === "pending"
                  ? "This step hasn’t started yet."
                  : "No model request recorded for this step yet."}
              </p>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
