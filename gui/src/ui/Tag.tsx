import type { ReactNode } from "react";

export type TagTone = "neutral" | "attention" | "error" | "ok" | "running";
const tones: Record<TagTone, string> = {
  neutral: "ui-tone-idle",
  attention: "ui-tone-attention",
  error: "ui-tone-error",
  ok: "ui-tone-success",
  running: "ui-tone-running",
};

/**
 * A quiet pill with a short word or two: a kind ("Draft", "Default"), a
 * count, or a state. Most tags are neutral. The other tones carry status and
 * use the same colors as Badge: attention = needs you, error = failed,
 * running = in progress, and ok, the only green, for a finished state. Never
 * use a tone for decoration. A dot beside a status word is a Badge.
 */
export default function Tag({
  tone = "neutral",
  children,
  className = "",
  title,
}: {
  tone?: TagTone;
  children: ReactNode;
  className?: string;
  /** Full text when the tag shortens something longer. */
  title?: string;
}) {
  return (
    <span title={title} className={`ui-tag ${tones[tone]} ${className}`}>
      {children}
    </span>
  );
}
