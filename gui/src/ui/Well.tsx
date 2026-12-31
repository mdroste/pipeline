import type { HTMLAttributes, Ref } from "react";

/** A sunken area without a border, to set something apart inside a card: a
 * chosen file, a drop target, a sample of text. */
export default function Well({
  className = "",
  ref,
  ...rest
}: HTMLAttributes<HTMLDivElement> & { ref?: Ref<HTMLDivElement> }) {
  return <div ref={ref} className={`ui-well ${className}`} {...rest} />;
}
