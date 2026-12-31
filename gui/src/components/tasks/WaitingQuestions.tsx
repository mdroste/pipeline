/** One answer form per run. Parallel waits have independent drafts and
 * idempotency keys, even when the prompts are identical or the order changes. */
import {
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type Ref,
} from "react";
import { taskClient } from "../../lib/taskClient";
import { taskTime } from "../../lib/taskPresentation";
import type { Receipt, TaskRun } from "../../lib/taskTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import Notice from "../../ui/Notice";
import TextField from "../../ui/TextField";
import "./WaitingQuestions.css";

/** A late answer renews the run deadline, never an elapsed group deadline. */
export function inputTiming(run: TaskRun) {
  const now = Date.now() / 1000;
  const groupDeadline = Math.min(
    ...Object.values(run.progress.groupDeadlines ?? {}),
  );
  const late =
    run.state === "attention" &&
    run.deadlineAt <= now &&
    !Object.values(run.progress.receipts).some((r) =>
      ["unknown", "failed"].includes(r.state),
    );
  return {
    allowed:
      groupDeadline > now &&
      (late || ["waiting", "paused", "running", "queued"].includes(run.state)),
    late,
    groupDeadline,
  };
}

export interface QuestionControl {
  open: (operation: string) => void;
}
interface Draft {
  value: string;
  operationId: string;
  error?: string;
}

export default function WaitingQuestions({
  ref,
  run,
  pending,
  timing,
  busy,
  onBusy,
  onUpdated,
}: {
  ref: Ref<QuestionControl>;
  run: TaskRun;
  pending: Receipt[];
  timing: ReturnType<typeof inputTiming>;
  busy: boolean;
  onBusy: (busy: boolean) => void;
  onUpdated: (run: TaskRun) => void;
}) {
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [target, setTarget] = useState({
    operation: pending[0].operation,
    focus: false,
  });
  const index = Math.max(
    0,
    pending.findIndex((r) => r.operation === target.operation),
  );
  const receipt = pending[index];
  const key = receipt.operation;
  const draft = drafts[key];
  const sending = useRef(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const detailsId = useId();
  const open = (operation: string) => setTarget({ operation, focus: true });
  useImperativeHandle(ref, () => ({ open }));
  // Only explicit jumps move focus. Live updates can finish any branch.
  useLayoutEffect(() => {
    if (!target.focus) return;
    field.current?.focus();
    field.current?.form?.scrollIntoView?.({ block: "nearest" });
  }, [target]);
  useLayoutEffect(() => {
    if (target.operation !== key) setTarget({ operation: key, focus: false });
  }, [key, target.operation]);

  function save(next: Draft) {
    setDrafts((previous) => ({ ...previous, [key]: next }));
  }
  async function submit() {
    if (busy || sending.current || !draft?.value.trim()) return;
    sending.current = true;
    onBusy(true);
    save({ ...draft, error: undefined });
    try {
      onUpdated(
        await taskClient.input(
          run.id,
          receipt.address,
          draft.value,
          draft.operationId,
        ),
      );
    } catch (error) {
      save({ ...draft, error: workbenchErrorMessage(error) });
    } finally {
      sending.current = false;
      onBusy(false);
    }
  }
  // Whichever comes first: the question's own timeout, the run's deadline
  // (unless a late answer renews it), or a group's.
  const answerBy = Math.min(
    receipt.wakeAt ?? Infinity,
    timing.late ? Infinity : run.deadlineAt,
    timing.groupDeadline,
  );
  // A sibling can temporarily block the entire run. Keep drafts mounted
  // through recovery, but do not display an action the store will reject.
  if (!timing.allowed) return null;
  return (
    <form
      className="task-questions"
      aria-label="Question from the automation"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <div className="task-question-heading">
        <span aria-live="polite" aria-atomic="true">
          {pending.length === 1
            ? "1 question"
            : `Question ${index + 1} of ${pending.length}`}
        </span>
        {pending.length > 1 && (
          <>
            <IconButton
              label="Previous question"
              size="sm"
              disabled={busy || !index}
              onClick={() => open(pending[index - 1].operation)}
            >
              <Icon name="chevron-left" />
            </IconButton>
            <IconButton
              label="Next question"
              size="sm"
              disabled={busy || index === pending.length - 1}
              onClick={() => open(pending[index + 1].operation)}
            >
              <Icon name="chevron-right" />
            </IconButton>
          </>
        )}
      </div>
      <TextField
        key={key}
        multiline
        ref={field}
        label={receipt.label}
        aria-describedby={detailsId}
        value={draft?.value ?? ""}
        disabled={busy}
        onChange={(e) =>
          save({ value: e.target.value, operationId: crypto.randomUUID() })
        }
        rows={3}
      />
      <div className="ui-muted" id={detailsId}>
        {timing.late && (
          <>
            The deadline has passed. Answering continues this automation with a
            new {run.chain.limits.deadlineHours}-hour deadline.{" "}
          </>
        )}
        {Number.isFinite(answerBy) && <>Answer by {taskTime(answerBy)}.</>}
        {run.state === "paused" && (
          <> The automation stays paused until you resume it.</>
        )}
      </div>
      {draft?.error && (
        <Notice variant="inline" tone="error" role="alert">
          {draft.error}
        </Notice>
      )}
      <Button
        type="submit"
        variant="primary"
        className="justify-self-start"
        disabled={busy || !draft?.value.trim()}
      >
        Send answer
      </Button>
    </form>
  );
}
