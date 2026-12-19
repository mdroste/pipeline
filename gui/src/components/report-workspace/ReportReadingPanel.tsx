// The Report tab: the reader, or a plain statement of why there is no report
// to read. Hidden preamble and a partly loaded report are one thin notice at
// the top of the reading column rather than another band above it.
import type { ReactNode } from "react";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import ReportIssueLink from "../ReportIssueLink";
import type { OutputView } from "./types";

export function ReadingNotice({
  outputView,
  setOutputView,
  preamble,
  truncated,
  fullLoading,
  fullError,
  loadRemaining,
}: {
  outputView: OutputView;
  setOutputView: (view: OutputView) => void;
  preamble: boolean;
  truncated: boolean;
  fullLoading: boolean;
  fullError: string | null;
  loadRemaining: () => void;
}) {
  if (!preamble && !truncated && !fullError) return null;
  const raw = outputView === "raw";
  return (
    <Notice
      role="note"
      aria-label="Report reading options"
      tone={fullError ? "error" : "info"}
      // It sits inside the report's text, so it sets the interface's own
      // typeface and stays out of print.
      style={{ fontFamily: "var(--ui-font-sans)", lineHeight: 1.45 }}
      className="mb-6 text-ui-label print:hidden"
      action={
        <>
          {truncated && (
            <Button
              size="sm"
              disabled={fullLoading}
              onClick={() => void loadRemaining()}
            >
              {fullLoading ? "Loading full report…" : "Load full report"}
            </Button>
          )}
          {preamble && (
            <Button
              size="sm"
              variant="quiet"
              onClick={() => setOutputView(raw ? "clean" : "raw")}
            >
              {raw ? "Clean view" : "Raw output"}
            </Button>
          )}
        </>
      }
    >
      {fullError ? (
        <div>
          Couldn't load the full report. {fullError} Use Load full report to
          retry.
        </div>
      ) : truncated ? (
        <div>The first part of this report is loaded.</div>
      ) : null}
      {preamble && (
        <div>
          {raw
            ? "Showing the raw output, including text before the report."
            : "Text before the report that is not part of the review is hidden."}
        </div>
      )}
    </Notice>
  );
}

/** No report to read: the final step failed, declined, or left nothing. */
export function MissingReport({
  title,
  description,
  onSources,
  alert = false,
}: {
  title: string;
  description: string;
  onSources?: () => void;
  alert?: boolean;
}) {
  const content: ReactNode = (
    <EmptyState
      title={title}
      description={description}
      action={
        onSources && (
          <Button size="sm" onClick={onSources}>
            Open saved outputs
          </Button>
        )
      }
    />
  );
  return (
    <div
      role={alert ? "alert" : undefined}
      className="flex h-full flex-col items-center justify-center p-8"
    >
      {content}
      {alert && <ReportIssueLink />}
    </div>
  );
}
