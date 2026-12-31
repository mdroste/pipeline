// The Editor's choice of document. Choosing one opens a new Editor in place of
// this one, so the new one's choice takes back the focus this one had.
import { useEffect, useRef, type RefObject } from "react";
import Select, { type SelectOption } from "../../ui/Select";

export default function EditorDocument({
  value,
  options,
  onChange,
  chosen,
}: {
  value: string;
  options: SelectOption[];
  onChange: (id: string) => void;
  /** Set by the parent when a choice opened this Editor. */
  chosen: RefObject<boolean>;
}) {
  const host = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!chosen.current) return;
    chosen.current = false;
    const focused = document.activeElement;
    if (!focused || focused === document.body)
      host.current?.querySelector("button")?.focus();
  }, [chosen]);
  return (
    <span ref={host} className="contents">
      <Select
        label="Document"
        size="xs"
        className="manuscript-file"
        value={value}
        options={options}
        onChange={onChange}
      />
    </span>
  );
}
