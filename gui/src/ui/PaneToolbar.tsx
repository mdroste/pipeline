import type { HTMLAttributes, Ref } from "react";

/**
 * The control row at the top of a pane: a file name, a branch, view choices
 * and small actions, wrapping onto a second line when the pane is narrow. It
 * has no title; a pane that needs a heading uses PaneHeader. It replaces the
 * hand-built .file-pane-header, .manuscript-bar and .vc-bar rows, which draw
 * the same thing. Pass role="toolbar" only with arrow-key movement between
 * its controls; otherwise leave the role off.
 */
export default function PaneToolbar({
  className = "",
  ref,
  ...rest
}: HTMLAttributes<HTMLDivElement> & { ref?: Ref<HTMLDivElement> }) {
  return <div ref={ref} className={`ui-pane-toolbar ${className}`} {...rest} />;
}
