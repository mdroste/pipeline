// Runs one action at a time for a studio view: a second press while the first
// is still working does nothing. hooks/useAction is the one without that gate.
import { useCallback, useRef, useState } from "react";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export function useStudioAction() {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const gate = useRef(false);
  const run = useCallback(async (work: () => Promise<unknown>) => {
    if (gate.current) return;
    gate.current = true;
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      gate.current = false;
      setBusy(false);
    }
  }, []);
  return { error, busy, run, setError };
}
