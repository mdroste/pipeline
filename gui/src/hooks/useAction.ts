import { useState } from "react";
import { workbenchErrorMessage } from "../lib/workbenchError";

/**
 * Does what the researcher asked, is busy until it ends, and says why it
 * failed: in `error`, which the next action clears, or through `onError` where
 * another part of the screen shows it.
 */
export default function useAction(onError?: (message: string) => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (cause) {
      (onError ?? setError)(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };
  return { busy, error, setError, run };
}
