import { useEffect, useRef } from "react";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";

/**
 * The failure of a project tool's last action, from research-studio's
 * useStudioAction, as an error Notice: "Couldn't …" as its lead, then the
 * reason. These tools scroll, and the button that failed can be far below, so
 * the notice scrolls into view when it appears. `retry` is for a load that no
 * other button repeats.
 */
export default function ActionError({
  lead,
  error,
  retry,
}: {
  /** What failed, such as "Couldn't save the snapshot." */
  lead: string;
  error: string | null;
  retry?: () => void;
}) {
  const notice = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (error) notice.current?.scrollIntoView?.({ block: "nearest" });
  }, [error]);
  if (!error) return null;
  return (
    <Notice
      ref={notice}
      tone="error"
      role="alert"
      title={lead}
      action={
        retry && (
          <Button size="sm" onClick={retry}>
            Retry
          </Button>
        )
      }
    >
      {error}
    </Notice>
  );
}
