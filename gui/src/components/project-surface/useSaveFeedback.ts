// How one control's save in Project settings went, for components/SaveFeedback
// to draw beside it. What is saved, and when, stays with the project's stores.
import { useRef, useState } from "react";
import { couldnt } from "../../lib/workbenchError";
import type { SaveState } from "../SaveFeedback";

export default function useSaveFeedback() {
  const [state, setState] = useState<SaveState>({});
  const last = useRef<(() => Promise<unknown>) | null>(null);
  const run = async (save: () => Promise<unknown>) => {
    last.current = save;
    setState({ pending: true });
    try {
      await save();
      setState({ saved: true });
    } catch (cause) {
      setState({ error: couldnt("save", cause) });
    }
  };
  const retry = () => {
    if (last.current) void run(last.current);
  };
  return { feedback: { ...state, retry }, run };
}
