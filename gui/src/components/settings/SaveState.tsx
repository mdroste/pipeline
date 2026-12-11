import {
  createContext,
  useContext,
  useEffect,
  useId,
  type ReactNode,
} from "react";
import ReportIssueLink from "../ReportIssueLink";

export interface SaveState {
  dirty?: boolean;
  pending?: boolean;
  error?: string | null;
  saved?: boolean;
}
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

export function SaveFeedback({
  dirty,
  pending,
  error,
  saved,
  retry,
}: SaveState & { retry?: () => void }) {
  if (error)
    return (
      <p role="alert" className="settings-error">
        {error}
        {retry && (
          <>
            {" "}
            <button
              type="button"
              className="ui-button ui-button--sm"
              onClick={retry}
            >
              Retry
            </button>
          </>
        )}
        <ReportIssueLink />
      </p>
    );
  if (!dirty && !pending && !saved) return null;
  return (
    <p role="status" className="settings-inline-status">
      {pending ? "Saving changes…" : dirty ? "Unsaved changes" : "Saved"}
    </p>
  );
}

/** Put Review save feedback at the section where the edit originated. */
export function ReviewSaveFeedback() {
  const state = useContext(ReviewSaveState);
  const card = useContext(SettingsCardId);
  if (state.scope && card !== state.scope) return null;
  return <SaveFeedback {...state} />;
}

export function SettingRow({
  id,
  label,
  description,
  children,
  controlId,
}: {
  id?: string;
  label: string;
  description?: ReactNode;
  children: ReactNode;
  /** Use for a single native field. Groups keep their own accessible name. */
  controlId?: string;
}) {
  return (
    <div
      id={id}
      tabIndex={id ? -1 : undefined}
      className="settings-row settings-anchor"
    >
      <div className="settings-row-copy">
        {controlId ? (
          <label htmlFor={controlId} className="settings-row-label">
            {label}
          </label>
        ) : (
          <div className="settings-row-label">{label}</div>
        )}
        {description && (
          <p
            id={controlId ? `${controlId}-help` : undefined}
            className="settings-row-description"
          >
            {description}
          </p>
        )}
      </div>
      <div className="settings-row-control">{children}</div>
    </div>
  );
}
