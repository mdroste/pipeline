import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";

export type TagTone = "neutral" | "attention" | "error" | "ok" | "running";
const tones: Record<TagTone, string> = {
  neutral: "ui-tone-idle",
  attention: "ui-tone-attention",
  error: "ui-tone-error",
  ok: "ui-tone-success",
  running: "ui-tone-running",
};

interface TagText {
  tone?: TagTone;
  children: ReactNode;
  className?: string;
  /** Full text when the tag shortens something longer. */
  title?: string;
  pressed?: undefined;
}
interface TagToggle extends Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "aria-pressed" | "type"
> {
  /** Makes the tag a button that turns one choice on or off. */
  pressed: boolean;
  tone?: undefined;
  ref?: Ref<HTMLButtonElement>;
}

/**
 * A quiet pill with a short word or two: a kind ("Draft", "Default"), a
 * count, or a state. Most tags are neutral. The other tones carry status and
 * use the same colors as Badge: attention = needs you, error = failed,
 * running = in progress, and ok, the only green, for a finished state. Never
 * use a tone for decoration. A dot beside a status word is a Badge.
 *
 * With `pressed` it is a toggle chip, for a few choices that turn on and off
 * in a row, such as the providers of a step. Choosing exactly one of a set is
 * a SegmentedControl, and a setting on its own line is a Checkbox.
 */
export default function Tag(props: TagText | TagToggle) {
  if (props.pressed === undefined) {
    const { tone = "neutral", children, className = "", title } = props;
    return (
      <span title={title} className={`ui-tag ${tones[tone]} ${className}`}>
        {children}
      </span>
    );
  }
  const { pressed, tone: _none, className = "", ...rest } = props;
  return (
    <button
      type="button"
      aria-pressed={pressed}
      className={`ui-tag ui-tag--toggle ${className}`}
      {...rest}
    />
  );
}
