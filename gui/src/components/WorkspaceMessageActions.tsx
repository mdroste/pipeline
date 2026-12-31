import WorkspaceIcon from "./WorkspaceIcon";
import IconButton from "../ui/IconButton";
import { Menu, MenuItem } from "../ui/Menu";
import Notice from "../ui/Notice";
import { Icon } from "../ui/icons";
import { copyText } from "../lib/clipboard";
import { markdownPlainText } from "../lib/markdownPlainText";
import { MessageIcon } from "./workspace/MessageIcons";
import {
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

/**
 * A message's actions, small icon buttons in one order: Copy, Quote, the
 * message's own actions (Edit, Second opinion, Reply), then More. Copy keeps
 * Markdown verbatim, including equations and fenced code. More copies plain
 * text and, under an answer, opens Remember this decision.
 */
export default function WorkspaceMessageActions({
  text,
  kind,
  onQuote,
  onRemember,
  moreRef,
  form,
  children,
}: {
  text: string;
  /** The researcher's message, or the assistant's answer. */
  kind: "message" | "answer";
  /** Puts the message into the message box as a quote. */
  onQuote?: (text: string) => void;
  /** Opens Remember this decision, for answers. */
  onRemember?: () => void;
  /** The More button, which takes the focus back when `form` closes. */
  moreRef?: RefObject<HTMLButtonElement | null>;
  /** What an action opens under the row. */
  form?: ReactNode;
  /** The message's own actions, after Quote. */
  children?: ReactNode;
}) {
  const [status, setStatus] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const ownMore = useRef<HTMLButtonElement>(null);
  const more = moreRef ?? ownMore;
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
  return (
    <div
      className="workspace-copy-actions"
      role="group"
      aria-label={kind === "message" ? "Message actions" : "Answer actions"}
    >
      <IconButton
        label={`Copy ${kind}`}
        tooltip={status === "copied" ? "Copied" : `Copy ${kind}`}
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
      <IconButton
        ref={more}
        label={`More ${kind} actions`}
        tooltip="More"
        size="sm"
        aria-haspopup="menu"
        aria-expanded={moreOpen}
        onClick={() => setMoreOpen((open) => !open)}
      >
        <Icon name="more" />
      </IconButton>
      <Menu
        open={moreOpen}
        onClose={() => setMoreOpen(false)}
        anchorRef={more}
        label={`More ${kind} actions`}
        side="top"
        align="start"
      >
        <MenuItem
          onSelect={() =>
            void copyText(markdownPlainText(text), "message as plain text")
          }
        >
          Copy as plain text
        </MenuItem>
        {onRemember && (
          <MenuItem onSelect={onRemember}>Remember this decision…</MenuItem>
        )}
      </Menu>
      {form}
      <Notice
        role="status"
        tone={status === "failed" ? "error" : "info"}
        variant="inline"
        className={status === "failed" ? "" : "sr-only"}
      >
        {status === "failed"
          ? "Couldn’t copy. Select the text and copy it manually."
          : status === "copied"
            ? "Copied to clipboard"
            : ""}
      </Notice>
    </div>
  );
}
