// The right-click menu of a conversation message: the saved messages of a
// transcript, the reply as it streams, a message still sending, and the note
// left by a turn that failed. Tables, math, code, links and images inside a
// message keep their own menus, which open first.
import { copyText } from "../lib/clipboard";
import { markdownPlainText } from "../lib/markdownPlainText";
import { MenuGroups, MenuItem } from "../ui";

export type MessageMenuTarget =
  | {
      kind: "message";
      text: string;
      /** Opens the message's Remember this decision form. */
      remember?: () => void;
      /** Asks the second model for its opinion on this answer. */
      secondOpinion?: () => void;
    }
  | { kind: "streaming"; text: string }
  | { kind: "pending"; text: string }
  | { kind: "failure"; text: string };

/** Markdown quoted for a reply, with a blank line after it. */
export function quotedReply(text: string) {
  const quote = text
    .trim()
    .split("\n")
    .map((line) => (line.trim() ? `> ${line}` : ">"))
    .join("\n");
  return `${quote}\n\n`;
}

export default function MessageMenuItems({
  target,
  quote,
  stop,
}: {
  target: MessageMenuTarget;
  /** Put the message into the composer as a quote. */
  quote?: (text: string) => void;
  /** Stop the response that is streaming. */
  stop?: { run: () => void; stopping: boolean };
}) {
  if (target.kind === "failure")
    return (
      <MenuItem onSelect={() => void copyText(target.text, "error details")}>
        Copy error details
      </MenuItem>
    );
  const { text } = target;
  return (
    <MenuGroups
      groups={[
        [
          target.kind === "message" && quote && (
            <MenuItem key="quote" onSelect={() => quote(text)}>
              Quote in reply
            </MenuItem>
          ),
          target.kind === "message" && target.secondOpinion && (
            <MenuItem key="second-opinion" onSelect={target.secondOpinion}>
              Second opinion on this answer
            </MenuItem>
          ),
          target.kind === "message" && target.remember && (
            <MenuItem key="remember" onSelect={target.remember}>
              Remember this decision…
            </MenuItem>
          ),
          target.kind === "streaming" && stop && (
            <MenuItem
              key="stop"
              onSelect={stop.run}
              disabled={stop.stopping}
              description={stop.stopping ? "Stopping…" : undefined}
            >
              Stop response
            </MenuItem>
          ),
        ],
        [
          <MenuItem
            key="markdown"
            onSelect={() => void copyText(text, "message as Markdown")}
          >
            Copy as Markdown
          </MenuItem>,
          <MenuItem
            key="plain"
            onSelect={() =>
              void copyText(markdownPlainText(text), "message as plain text")
            }
          >
            Copy as plain text
          </MenuItem>,
        ],
      ]}
    />
  );
}
