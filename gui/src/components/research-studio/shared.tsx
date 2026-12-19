import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { studioClient } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { confirmDialog } from "../DialogService";
import type { ProjectHome } from "../../lib/projectClient";
import type { ContextItem } from "../../lib/deskClient";
import type { ReviewHandoff } from "../../lib/workbench/releaseTypes";
import { button, input } from "../../ui/classes";
import "../project-surface/ProjectPage.css";
import ReportIssueLink from "../ReportIssueLink";
import Notice from "../../ui/Notice";
import ChoiceList from "../../ui/Select";
import TextField from "../../ui/TextField";
export { button, input };
export const panel = "project-section";
export interface StudioProps {
  onAsk?: (prompt: string, context: ContextItem[]) => Promise<void>;
  onRelatedTarget?: (
    tab: "tasks" | "edits" | "execution",
    targetId: string,
  ) => void;
  responseTargetId?: string;
  responseTargetRequest?: number;
  onResponseOpen?: (id: string, title: string) => void;
  onAskSource?: (passage: {
    path: string;
    hash: string;
    quote: string;
    start: number;
    end: number;
    line: number;
    draft: boolean;
    checkpointId: string | null;
  }) => void;
  documentId?: string | null;
  documentPath?: string | null;
  workspaceId: string;
  data: ProjectHome;
  onRefresh: () => Promise<void>;
  /** Open a document, at a byte range when the caller has one. */
  onDocument: (
    revision: string,
    passage?: { start: number; end: number },
  ) => void;
  onReviewHandoff?: (handoff: ReviewHandoff) => void;
  /** False while this retained view is hidden. */
  active?: boolean;
  /** Open one saved selection in the reader and optionally pin a second beside it. */
  onAnchors?: (
    primaryAnchorId: string,
    secondaryAnchorId: string | null,
  ) => void;
}
export function Field({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <label className="block space-y-1 text-ui-label text-ink-muted">
      <span>{label}</span>
      {children}
    </label>
  );
}
export function Text({
  label,
  value,
  onChange,
  multiline = false,
}: {
  label: string;
  value: string;
  onChange: (s: string) => void;
  multiline?: boolean;
}) {
  return multiline ? (
    <TextField
      multiline
      label={label}
      rows={3}
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  ) : (
    <TextField
      label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
    />
  );
}
/** A labeled single choice on ui/Select. The first option is the
 * placeholder, which clears the choice as the native select did. */
export function Select({
  label,
  value,
  onChange,
  options,
  placeholder = "Select…",
}: {
  label: string;
  value: string;
  onChange: (s: string) => void;
  options: { value: string; label: string }[];
  placeholder?: string;
}) {
  const id = useId();
  return (
    <div className="space-y-1 text-ui-label text-ink-muted">
      <span id={id} className="block">
        {label}
      </span>
      <ChoiceList
        labelledBy={id}
        value={value}
        onChange={onChange}
        options={[{ value: "", label: placeholder }, ...options]}
        className="w-full"
      />
    </div>
  );
}
export function useAction() {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const gate = useRef(false);
  const run = useCallback(async (work: () => Promise<unknown>) => {
    if (gate.current) return;
    gate.current = true;
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      gate.current = false;
      setBusy(false);
    }
  }, []);
  return { error, busy, run, setError };
}
/**
 * Remembers what a form was loaded from, so choosing another record can ask
 * before it replaces text the researcher has not saved.
 */
export function useDraftGuard(draft: unknown) {
  const saved = useRef(JSON.stringify(draft));
  const latest = useRef(draft);
  latest.current = draft;
  const markSaved = useCallback((value: unknown) => {
    saved.current = JSON.stringify(value);
  }, []);
  const replace = useCallback((what: string, load: () => void) => {
    if (JSON.stringify(latest.current) === saved.current) {
      load();
      return;
    }
    void confirmDialog(
      `Your changes to this ${what} haven't been saved and will be lost.`,
      {
        title: "Discard unsaved changes?",
        confirmLabel: "Discard changes",
        cancelLabel: "Keep editing",
        destructive: true,
      },
    ).then((confirmed) => {
      if (confirmed) load();
    });
  }, []);
  const isDirty = useCallback(
    () => JSON.stringify(latest.current) !== saved.current,
    [],
  );
  return { markSaved, replace, isDirty };
}
/**
 * A ref for an error notice that scrolls it into view when the error appears:
 * these views scroll, and the button that failed can be far below the notice.
 */
export function useRevealOnError(error: string | null) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (error) ref.current?.scrollIntoView?.({ block: "nearest" });
  }, [error]);
  return ref;
}
/** A failed action's message with the report link. New code renders
 * ui/Notice with useRevealOnError directly; this wrapper remains for the
 * project pages that still import it. */
export function ErrorNotice({ error }: { error: string | null }) {
  const ref = useRevealOnError(error);
  return error ? (
    <Notice ref={ref} tone="error" role="alert">
      {error}
      <ReportIssueLink />
    </Notice>
  ) : null;
}
export const lines = (s: string) =>
  s
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);
export async function exportText(text: string, filename: string) {
  await studioClient.exportFile({ suggestedName: filename, content: text });
}
export function Inspect({
  value,
  label = "Inspect details",
}: {
  value: unknown;
  label?: string;
}) {
  return (
    <details className="text-xs">
      <summary className="cursor-pointer">{label}</summary>
      <pre className="mt-2 max-h-72 overflow-auto whitespace-pre-wrap break-words">
        {JSON.stringify(value, null, 2)}
      </pre>
    </details>
  );
}
