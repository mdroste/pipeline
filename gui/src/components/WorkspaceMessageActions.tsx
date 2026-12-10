import WorkspaceIcon from "./WorkspaceIcon";
import IconButton from "../ui/IconButton";
import { useEffect, useRef, useState, type ReactNode } from "react";

/** Copy Markdown verbatim, including equations and fenced code. */
export default function WorkspaceMessageActions({
  text,
  label,
  children,
}: {
  text: string;
  label: string;
  /** More actions for this message, after Copy. */
  children?: ReactNode;
}) {
  const [status, setStatus] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const copy = async () => {
    let copied = false;
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
    } catch {
      const focused = document.activeElement as HTMLElement | null;
      const selection = window.getSelection();
      const ranges = selection
        ? Array.from({ length: selection.rangeCount }, (_, index) =>
            selection.getRangeAt(index).cloneRange(),
          )
        : [];
      const field = document.createElement("textarea");
      field.value = text;
      field.style.cssText = "position:fixed;opacity:0;pointer-events:none";
      document.body.appendChild(field);
      field.select();
      try {
        copied = document.execCommand("copy");
      } catch {
        /* Show failure below. */
      }
      field.remove();
      focused?.focus({ preventScroll: true });
      if (selection) {
        selection.removeAllRanges();
        ranges.forEach((range) => selection.addRange(range));
      }
    }
    setStatus(copied ? "copied" : "failed");
    if (timer.current) clearTimeout(timer.current);
    if (copied) timer.current = setTimeout(() => setStatus("idle"), 2000);
  };
  return (
    <div
      className="workspace-copy-actions"
      role="group"
      aria-label={`${label === "prompt" ? "Prompt" : "Response"} actions`}
    >
      <IconButton
        label={`Copy ${label}`}
        tooltip={
          status === "copied" ? "Copied to clipboard" : "Copy as Markdown"
        }
        size="sm"
        onClick={() => void copy()}
      >
        <WorkspaceIcon name={status === "copied" ? "check" : "copy"} />
      </IconButton>
      {children}
      <span
        role="status"
        className={status === "failed" ? "text-xs text-danger" : "sr-only"}
      >
        {status === "failed"
          ? "Could not copy. Select the text and copy manually."
          : status === "copied"
            ? "Copied to clipboard"
            : ""}
      </span>
    </div>
  );
}
