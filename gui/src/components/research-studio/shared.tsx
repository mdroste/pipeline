import { useCallback, useEffect, useRef, type ReactNode } from "react";
import { copyText } from "../../lib/clipboard";
import { studioClient } from "../../lib/studioClient";
import { confirmDiscard } from "../confirmDiscard";
import type { ProjectHome } from "../../lib/projectClient";
import type { ContextItem } from "../../lib/deskClient";
import type { ReviewHandoff } from "../../lib/workbench/releaseTypes";
import Button from "../../ui/Button";
import Field from "../../ui/Field";
import ChoiceList from "../../ui/Select";
/** What fills a list of saved passages. */
export const HOW_TO_SAVE_PASSAGES =
  "Select text in a document to save a passage.";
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
  /** The Editor's choice of document, first in its toolbar. */
  documentChoice?: ReactNode;
  /** Whether the project's review findings are open beside the Editor. */
  findingsOpen?: boolean;
  onFindings?: (open: boolean) => void;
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
  return (
    <Field label={label}>
      {(field) => (
        <ChoiceList
          id={field.id}
          labelledBy={field.labelId}
          value={value}
          onChange={onChange}
          options={[{ value: "", label: placeholder }, ...options]}
          className="w-full"
        />
      )}
    </Field>
  );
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
    void confirmDiscard(`this ${what}`).then((confirmed) => {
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
export const lines = (s: string) =>
  s
    .split("\n")
    .map((s) => s.trim())
    .filter(Boolean);
export async function exportText(text: string, filename: string) {
  await studioClient.exportFile({ suggestedName: filename, content: text });
}
/** Copies a saved record whole, for what the facts beside it leave out. */
export function CopyDetails({ value }: { value: unknown }) {
  return (
    <Button
      size="sm"
      onClick={() => void copyText(JSON.stringify(value, null, 2), "details")}
    >
      Copy details
    </Button>
  );
}
/** The paths in a run's saved list of files. */
export function manifestPaths(manifest: unknown): string[] {
  const files = (manifest as { files?: unknown } | null)?.files;
  if (!Array.isArray(files)) return [];
  return files.flatMap((file: { path?: unknown }) =>
    typeof file?.path === "string" ? [file.path] : [],
  );
}
