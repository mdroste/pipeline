import WorkspaceIcon from "./WorkspaceIcon";
import IconButton from "../ui/IconButton";
import { Menu, MenuItem } from "../ui/Menu";
import { Icon } from "../ui/icons";
import { copyText } from "../lib/clipboard";
import { markdownPlainText } from "../lib/markdownPlainText";
import { MessageIcon } from "./workspace/MessageIcons";
import { useEffect, useRef, useState, type ReactNode } from "react";

/**
 * A message's actions, small icon buttons in one order: Copy, Quote, the
 * message's own actions (Edit, Second opinion, Reply), Remember, then More
 * with the other copy formats. Copy keeps Markdown verbatim, including
 * equations and fenced code.
 */
export default function WorkspaceMessageActions({
  text,
  label,
  onQuote,
  remember,
  children,
}: {
  text: string;
  label: string;
  /** Puts the message into the message box as a quote. */
  onQuote?: (text: string) => void;
  /** Remember this decision, for answers. */
  remember?: ReactNode;
  /** The message's own actions, after Quote. */
  children?: ReactNode;
}) {
  const [status, setStatus] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const more = useRef<HTMLButtonElement>(null);
  const [moreOpen, setMoreOpen] = useState(false);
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
  const noun = label === "prompt" ? "Prompt" : "Response";
  return (
    <div
      className="workspace-copy-actions"
      role="group"
      aria-label={`${noun} actions`}
    >
      <IconButton
        label={`Copy ${label}`}
        tooltip={status === "copied" ? "Copied" : `Copy ${label}`}
        size="sm"
        onClick={() => void copy()}
      >
        <WorkspaceIcon name={status === "copied" ? "check" : "copy"} />
      </IconButton>
      {onQuote && (
        <IconButton
          label="Quote in reply"
          size="sm"
          onClick={() => onQuote(text)}
        >
          <MessageIcon name="quote" />
        </IconButton>
      )}
      {children}
      {remember}
      <IconButton
        ref={more}
        label={`More ${label} actions`}
        tooltip="More"
        size="sm"
        aria-haspopup="menu"
        aria-expanded={moreOpen}
        onClick={() => setMoreOpen((open) => !open)}
      >
        <Icon name="more" className="h-4 w-4" />
      </IconButton>
      <Menu
        open={moreOpen}
        onClose={() => setMoreOpen(false)}
        anchorRef={more}
        label={`More ${label} actions`}
        side="top"
        align="start"
      >
        <MenuItem onSelect={() => void copyText(text, "message as Markdown")}>
          Copy as Markdown
        </MenuItem>
        <MenuItem
          onSelect={() =>
            void copyText(markdownPlainText(text), "message as plain text")
          }
        >
          Copy as plain text
        </MenuItem>
      </Menu>
      <span
        role="status"
        className={status === "failed" ? "text-xs text-danger" : "sr-only"}
      >
        {status === "failed"
          ? "Couldn't copy. Select the text and copy it manually."
          : status === "copied"
            ? "Copied to clipboard"
            : ""}
      </span>
    </div>
  );
}
