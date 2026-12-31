import { createContext, useContext, useEffect, useId } from "react";
import SaveFeedback, { type SaveState } from "../SaveFeedback";

export { SaveFeedback };

export const SettingsCardId = createContext("");
export const SettingsOperations = createContext<
  (id: string, state: SaveState | null) => void
>(() => {});
export const ReviewSaveState = createContext<
  SaveState & {
    retry?: () => void;
    scope?: string;
    pendingCredentials?: readonly string[];
  }
>({});

/** Aggregate pending operations for navigation, without sharing writable stores. */
export function useSettingsOperation(state: SaveState) {
  const report = useContext(SettingsOperations);
  const id = useId();
  useEffect(() => {
    report(id, state);
    return () => report(id, null);
  }, [report, id, state.dirty, state.pending, state.error, state.saved]);
}

/** Put Review save feedback at the section where the edit originated. */
export function ReviewSaveFeedback() {
  const state = useContext(ReviewSaveState);
  const card = useContext(SettingsCardId);
  if (state.scope && card !== state.scope) return null;
  return <SaveFeedback {...state} />;
}
