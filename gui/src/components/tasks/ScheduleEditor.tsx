/** Editing a schedule in place, with the parts setup has: its name and steps,
 * when it runs, and its limits. The conversation stays, because its
 * permissions are what the schedule was approved with. */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import type { Schedule, SessionChoice } from "../../lib/taskTypes";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import AfterFailureField from "./AfterFailure";
import { BuilderSection } from "./BuilderShell";
import LimitFields from "./LimitFields";
import OutlineEditor, { type ProfileChoice } from "./OutlineEditor";
import { Timing } from "./Timing";
import "./Builder.css";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function ScheduleEditor({
  schedule,
  onSaved,
  onClose,
  onDirtyChange,
}: {
  schedule: Schedule;
  onSaved: () => void;
  onClose: () => void;
  /** Whether leaving would lose edits. */
  onDirtyChange?: (dirty: boolean) => void;
}) {
  const [chain, setChain] = useState({
    ...schedule.chain,
    name: schedule.name,
  });
  const [trigger, setTrigger] = useState(schedule.trigger);
  const [afterFailure, setAfterFailure] = useState(
    schedule.afterFailure ?? "wait",
  );
  const [profiles, setProfiles] = useState<ProfileChoice[]>([]);
  const [session, setSession] = useState<SessionChoice | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    void Promise.all([workflowProfileClient.profiles(), taskClient.sessions()])
      .then(([workflows, sessions]) => {
        if (!live) return;
        setProfiles(workflows);
        setSession(
          sessions.find((s) => s.id === schedule.scope.sessionId) ?? null,
        );
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
  }, [schedule.scope.sessionId]);
  const stepsChanged =
    JSON.stringify(chain) !==
    JSON.stringify({ ...schedule.chain, name: schedule.name });
  const dirty =
    stepsChanged ||
    afterFailure !== (schedule.afterFailure ?? "wait") ||
    JSON.stringify(trigger) !== JSON.stringify(schedule.trigger);
  const report = useRef(onDirtyChange);
  useLayoutEffect(() => {
    report.current = onDirtyChange;
  });
  useEffect(() => report.current?.(dirty), [dirty]);
  useEffect(() => () => report.current?.(false), []);
  async function save() {
    setBusy(true);
    setError("");
    try {
      await taskClient.updateSchedule(
        schedule,
        schedule.enabled,
        trigger,
        false,
        { ...(stepsChanged ? { chain } : {}), afterFailure },
      );
      onSaved();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
      setBusy(false);
    }
  }
  return (
    <form
      className="automation-shell task-schedule-editor"
      aria-label={`Edit ${schedule.name}`}
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <fieldset disabled={busy} className="automation-builder-fields">
        <BuilderSection title="What">
          <label className="task-field">
            Automation name
            <input
              className="ui-input"
              required
              value={chain.name}
              onChange={(event) =>
                setChain({ ...chain, name: event.target.value })
              }
            />
          </label>
          <OutlineEditor
            chain={chain}
            onChange={setChain}
            profiles={profiles}
            place={session}
          />
        </BuilderSection>
        <BuilderSection title="When">
          <Timing
            recurringOnly
            legendHidden
            value={trigger}
            onChange={setTrigger}
            workspaceId={schedule.scope.workspaceId}
          />
          <AfterFailureField value={afterFailure} onChange={setAfterFailure} />
        </BuilderSection>
        <BuilderSection title="Limits">
          <LimitFields
            limits={chain.limits}
            onChange={(limits) => setChain({ ...chain, limits })}
          />
        </BuilderSection>
      </fieldset>
      {error && (
        <Notice tone="error" role="alert" title="Couldn't save the schedule.">
          {error}
        </Notice>
      )}
      <div className="task-actions">
        <Button
          type="submit"
          variant="primary"
          disabled={busy || !chain.name.trim() || !chain.steps.length}
        >
          Save schedule
        </Button>
        <Button disabled={busy} onClick={onClose}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
