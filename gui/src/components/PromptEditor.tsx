// Textarea wrapper that adds placeholder chips (click to insert at cursor)
// and live lint warnings for unknown placeholders.

import { useMemo, useRef } from "react";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import Tooltip from "../ui/Tooltip";
import { findUnknownPlaceholders } from "../lib/workflowLint";
import {
  placeholdersFor,
  type PromptContext,
} from "../lib/workflowPlaceholders";

interface Props {
  value: string;
  onChange: (next: string) => void;
  context: PromptContext;
  /** Concise accessible name for the prompt textarea. */
  ariaLabel: string;
  /** Optional rows hint when the textarea isn't height-bound by its parent. */
  rows?: number;
  /** Override the default fill-parent layout when the editor sits in a fixed-height area. */
  fillHeight?: boolean;
}

export default function PromptEditor({
  value,
  onChange,
  context,
  ariaLabel,
  rows,
  fillHeight = true,
}: Props) {
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);

  const placeholders = useMemo(() => placeholdersFor(context), [context]);
  const lintHits = useMemo(
    () => findUnknownPlaceholders(value, context),
    [value, context],
  );

  const insertAtCursor = (token: string) => {
    const ta = textareaRef.current;
    if (!ta) return;
    const start = ta.selectionStart ?? value.length;
    const end = ta.selectionEnd ?? value.length;
    const next = value.slice(0, start) + token + value.slice(end);
    onChange(next);
    // Restore focus + cursor right after the inserted token in the next tick,
    // otherwise React's controlled re-render snaps the selection to 0.
    requestAnimationFrame(() => {
      const node = textareaRef.current;
      if (!node) return;
      node.focus();
      const pos = start + token.length;
      node.setSelectionRange(pos, pos);
    });
  };

  return (
    <div
      className={fillHeight ? "flex flex-col h-full min-h-0" : "flex flex-col"}
    >
      {placeholders.length > 0 && (
        <div className="flex items-center gap-1.5 flex-wrap mb-2 text-ui-meta">
          <span className="text-ink-muted mr-1">Insert:</span>
          {placeholders.map((p) => (
            <Tooltip key={p.token} label={p.description}>
              <Button
                size="sm"
                onClick={() => insertAtCursor(p.token)}
                className="font-mono text-ui-meta"
              >
                {p.token}
              </Button>
            </Tooltip>
          ))}
        </div>
      )}
      <textarea
        ref={textareaRef}
        aria-label={ariaLabel}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        spellCheck={false}
        rows={rows}
        className={`ui-input ${fillHeight ? "flex-1 min-h-0" : ""} w-full resize-none p-4 font-mono leading-relaxed`}
      />
      {lintHits.length > 0 && (
        <Notice tone="warning" className="mt-2 text-ui-meta">
          <span className="font-medium">
            {lintHits.length === 1
              ? "1 unknown placeholder"
              : `${lintHits.length} unknown placeholders`}
            :
          </span>{" "}
          <span className="font-mono">
            {lintHits
              .slice(0, 5)
              .map((h) => `${h.match} (line ${h.line})`)
              .join(", ")}
            {lintHits.length > 5 ? ", …" : ""}
          </span>
          <span className="ml-1">
            — these placeholders will reach the model unchanged.
          </span>
        </Notice>
      )}
    </div>
  );
}
