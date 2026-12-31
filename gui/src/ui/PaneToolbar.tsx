import type { HTMLAttributes, Ref } from "react";

/**
 * The control row at the top of a pane: a file name, a branch, view choices
 * and small actions, wrapping onto a second line when the pane is narrow. It
 * has no title; a pane that needs a heading uses PaneHeader. It replaces the
 * hand-built .file-pane-header, .manuscript-bar and .vc-bar rows, which draw
 * the same thing. Pass role="toolbar" only with arrow-key movement between
 * its controls; otherwise leave the role off.
 *
 * `plain` is the bar of a file viewer: muted 12px text, and the plain
 * <button>s and checkboxes in it drawn as part of that text. A Button, Select
 * or IconButton keeps its own look there. In a pane where people read or edit,
 * the controls may take size="xs".
 */
export default function PaneToolbar({
  plain = false,
  className = "",
  ref,
  ...rest
}: HTMLAttributes<HTMLDivElement> & {
  plain?: boolean;
  ref?: Ref<HTMLDivElement>;
}) {
  return (
    <div
      ref={ref}
      className={`ui-pane-toolbar ${plain ? "ui-pane-toolbar--plain" : ""} ${className}`}
      {...rest}
    />
  );
}
