/** Investigation setup in the shared builder shell: Where, What, When,
 * Limits, then tools and review under What. "Review automation" prepares a
 * draft and shows its plan and permissions; the review screen starts it. */
import {
  clearAutomationDraft,
  useAutomationDraft,
} from "../../lib/automationDraft";
import { useEffect, useId, useRef, useState } from "react";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
import { taskClient } from "../../lib/taskClient";
import { discardDraft } from "../../lib/automationClient";
import { type SessionChoice } from "../../lib/taskTypes";
import {
  missionClient,
  newMission,
  switchMissionMode,
  type Mission,
  type MissionChoices,
  type MissionDefinition,
  type MissionMethod,
  type MissionMode,
} from "../../lib/missionClient";
import { BudgetFields, ToolFields } from "./BuilderOptions";
import MissionPlan from "./MissionPlan";
import SelectField from "../tasks/SelectField";
import {
  BuilderError,
  BuilderFooter,
  BuilderHeading,
  BuilderSection,
  DraftStatus,
  PICKER_LABEL,
  ReviewScreen,
  STARTS_ON_START,
} from "../tasks/BuilderShell";
import "./Builder.css";
import { workbenchErrorMessage } from "../../lib/workbenchError";

const draftKey = "pipeline.researchMission.draft.v1";
interface MissionDraft {
  definition: MissionDefinition;
  sessionId: string;
  operationId: string;
}
/** Checks, experiments and methods belong to the conversation's project. */
function forSession(draft: MissionDraft, sessionId: string): MissionDraft {
  return {
    ...draft,
    sessionId,
    operationId: crypto.randomUUID(),
    definition: {
      ...draft.definition,
      policy: newMission().policy,
      methodIds: [],
    },
  };
}
/** The saved draft, if any. `recovered` is false for a new form. */
function recover(sessionId?: string | null): {
  draft: MissionDraft;
  recovered: boolean;
} {
  try {
    const saved = JSON.parse(localStorage.getItem(draftKey) ?? "null");
    if (
      saved?.definition?.schemaVersion === 1 &&
      typeof saved.sessionId === "string" &&
      typeof saved.operationId === "string"
    ) {
      // An earlier version saved the defaults on open: that is no draft.
      if (JSON.stringify(saved.definition) === JSON.stringify(newMission()))
        clearAutomationDraft(draftKey);
      // The conversation it was opened from outranks an earlier draft's.
      else
        return {
          draft:
            sessionId && sessionId !== saved.sessionId
              ? forSession(saved, sessionId)
              : saved,
          recovered: true,
        };
    }
  } catch {
    /* An unavailable local draft does not prevent preparation. */
  }
  return {
    draft: {
      definition: newMission(),
      sessionId: sessionId ?? "",
      operationId: crypto.randomUUID(),
    },
    recovered: false,
  };
}
export default function MissionBuilder({
  initialSessionId,
  onChooseType,
  onDirtyChange,
  onStarted,
  onClose,
}: {
  initialSessionId?: string | null;
  onChooseType?: () => void;
  onDirtyChange?: (dirty: boolean) => void;
  onStarted: (m: Mission) => void;
  onClose: () => void;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  // The draft prepared for review, reused while the setup is unchanged.
  const [prepared, setPrepared] = useState<{
    operation: string;
    mission: Mission;
  } | null>(null);
  const [reviewing, setReviewing] = useState(false);
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState("");
  const [initial] = useState(() => recover(initialSessionId));
  const [draft, setDraft] = useState(initial.draft);
  // Nothing is saved until the first edit; a reopened draft keeps saving.
  const [edited, setEdited] = useState(initial.recovered);
  const [sessions, setSessions] = useState<SessionChoice[]>([]);
  const [choices, setChoices] = useState<MissionChoices | null>(null);
  const [methods, setMethods] = useState<MissionMethod[]>([]);
  const [profiles, setProfiles] = useState<{ id: string; name: string }[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const choiceVersion = useRef(0);
  const blockedId = useId();
  useEffect(() => {
    const target = reviewing ? reviewHeading : heading;
    target.current?.focus({ preventScroll: true });
    target.current?.scrollIntoView?.({ block: "nearest" });
  }, [reviewing]);
  useEffect(() => {
    let live = true;
    void Promise.all([taskClient.sessions(), workflowProfileClient.profiles()])
      .then(([s, p]) => {
        if (live) {
          setSessions(s.filter((v) => v.workspaceName !== null));
          setProfiles(p);
        }
      })
      .catch((e) => {
        if (live) setError(workbenchErrorMessage(e));
      });
    return () => {
      live = false;
    };
  }, []);
  const draftError = useAutomationDraft(draftKey, draft, edited);
  // A saved draft survives leaving. Only an unsaved draft or a preparation in
  // flight would be lost.
  const dirty = Boolean(draftError) || busy || starting;
  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange]);
  useEffect(() => {
    const version = ++choiceVersion.current;
    setChoices(null);
    setMethods([]);
    if (draft.sessionId)
      void missionClient
        .choices(draft.sessionId)
        .then(async (c) => {
          if (version !== choiceVersion.current) return;
          setChoices(c);
          const available = await missionClient.methods(c.workspaceId);
          if (version === choiceVersion.current) setMethods(available);
        })
        .catch((e) => {
          if (version === choiceVersion.current)
            setError(workbenchErrorMessage(e));
        });
    return () => {
      choiceVersion.current++;
    };
  }, [draft.sessionId]);
  function patch(update: Partial<MissionDefinition>) {
    setEdited(true);
    setDraft((d) => ({
      ...d,
      definition: { ...d.definition, ...update },
      operationId: crypto.randomUUID(),
    }));
  }
  const d = draft.definition;
  // Criteria keep their raw lines while typing; blank lines are not criteria.
  const criteria = d.criteria.map((c) => c.trim()).filter(Boolean);
  const blocked = !draft.sessionId
    ? "Choose a project conversation."
    : !choices
      ? error
        ? "The conversation’s project settings could not be loaded."
        : "Loading the conversation’s project settings…"
      : !d.name.trim()
        ? "Name the automation."
        : !d.objective.trim()
          ? "Describe the research question and scope."
          : !criteria.length
            ? "Add at least one completion criterion."
            : "";
  async function prepare() {
    if (blocked || busy) return;
    if (prepared?.operation === draft.operationId) {
      setReviewing(true);
      return;
    }
    setBusy(true);
    setError("");
    try {
      const m = await missionClient.prepare(
        { ...d, criteria },
        draft.sessionId,
        draft.operationId,
      );
      // The prepared draft now holds the setup, as Ready to start.
      clearAutomationDraft(draftKey);
      if (prepared && prepared.mission.id !== m.id)
        void discardDraft("research", prepared.mission.id);
      setPrepared({ operation: draft.operationId, mission: m });
      setStartError("");
      setReviewing(true);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  async function start() {
    if (!prepared) return;
    setStarting(true);
    setStartError("");
    try {
      const m = await missionClient.control(prepared.mission, "start");
      onDirtyChange?.(false);
      onStarted(m);
    } catch (e) {
      setStartError(workbenchErrorMessage(e));
    } finally {
      setStarting(false);
    }
  }
  if (reviewing && prepared)
    return (
      <ReviewScreen
        type="Investigation"
        headingRef={reviewHeading}
        error={startError}
        busy={starting}
        note="Keep Pipeline running and this computer awake while it works."
        onEdit={() => setReviewing(false)}
        onStart={() => void start()}
      >
        <p className="whitespace-pre-wrap break-words">
          {prepared.mission.definition.objective}
        </p>
        <MissionPlan mission={prepared.mission} heading={false} />
      </ReviewScreen>
    );
  return (
    <form
      className="mission-builder automation-shell"
      noValidate
      aria-label="New investigation"
      onChangeCapture={() => setEdited(true)}
      onSubmit={(e) => {
        e.preventDefault();
        // Reveal an invalid field before asking the browser to focus it.
        const invalid = e.currentTarget.querySelector<HTMLInputElement>(
          "input:invalid, select:invalid, textarea:invalid",
        );
        if (invalid) {
          for (let open: HTMLElement | null = invalid; open;) {
            if (open instanceof HTMLDetailsElement) open.open = true;
            open = open.parentElement;
          }
          requestAnimationFrame(() => {
            invalid.focus();
            invalid.reportValidity();
          });
          return;
        }
        void prepare();
      }}
    >
      <BuilderHeading
        title="Investigate a question"
        headingRef={heading}
        onChangeType={onChooseType}
      />
      <DraftStatus
        shown={edited}
        recovered={initial.recovered}
        error={draftError}
        onDiscard={() => {
          clearAutomationDraft(draftKey);
          onDirtyChange?.(false);
          onClose();
        }}
      />
      <fieldset disabled={busy} className="automation-builder-fields">
        <BuilderSection title="Where">
          <SelectField
            label={PICKER_LABEL}
            placeholder="Choose a project conversation"
            value={draft.sessionId}
            onChange={(sessionId) => {
              setError("");
              setEdited(true);
              setDraft((old) => forSession(old, sessionId));
            }}
            options={sessions.map((s) => ({
              value: s.id,
              label: `${s.title} · ${s.workspaceName}`,
            }))}
          />
        </BuilderSection>
        <BuilderSection title="What">
          <div className="automation-step-row">
            <label className="task-field">
              Automation name
              <input
                className="ui-input"
                maxLength={160}
                value={d.name}
                onChange={(e) => patch({ name: e.target.value })}
              />
            </label>
            <SelectField<MissionMode>
              label="Starting point"
              value={d.mode}
              // Only blank or template text takes the new mode's template.
              onChange={(mode) => patch(switchMissionMode(d, mode))}
              options={[
                { value: "theory", label: "Theory investigation" },
                { value: "empirical", label: "Empirical investigation" },
                { value: "quantitative", label: "Quantitative model" },
                { value: "literature", label: "Literature investigation" },
                { value: "discovery", label: "Idea generation" },
                { value: "maintenance", label: "Project maintenance" },
              ]}
            />
          </div>
          <label className="task-field">
            Research question and scope
            <textarea
              className="ui-input"
              rows={4}
              value={d.objective}
              onChange={(e) => patch({ objective: e.target.value })}
              maxLength={8000}
            />
          </label>
          <label className="task-field">
            Current understanding
            <textarea
              className="ui-input"
              rows={2}
              value={d.background}
              onChange={(e) => patch({ background: e.target.value })}
              placeholder="What is known, what has failed, and any important constraints"
              maxLength={16000}
            />
          </label>
          <label className="task-field">
            <span>
              Completion criteria{" "}
              <span className="task-muted">One per line</span>
            </span>
            <textarea
              className="ui-input"
              rows={5}
              value={d.criteria.join("\n")}
              onChange={(e) => patch({ criteria: e.target.value.split("\n") })}
            />
          </label>
          <details className="task-disclosure" data-builder-section="tools">
            <summary>Tools and review</summary>
            <ToolFields
              definition={d}
              onChange={patch}
              choices={choices}
              methods={methods}
              profiles={profiles}
            />
          </details>
        </BuilderSection>
        <BuilderSection title="When">
          <p className="task-muted">{STARTS_ON_START}</p>
        </BuilderSection>
        <BuilderSection title="Limits">
          <div data-builder-section="limits">
            <BudgetFields definition={d} onChange={patch} />
          </div>
        </BuilderSection>
      </fieldset>
      <BuilderFooter
        busy={busy}
        disabled={Boolean(blocked)}
        describedBy={blocked ? blockedId : undefined}
      >
        <BuilderError
          title="Couldn't prepare the investigation."
          error={error}
        />
        {blocked ? (
          <p id={blockedId} className="task-muted">
            {blocked}
          </p>
        ) : (
          <p className="task-muted">
            {d.budget.maxRounds} rounds · {d.budget.maxActions} actions ·{" "}
            {d.budget.activeSeconds / 3600} active hours
          </p>
        )}
      </BuilderFooter>
    </form>
  );
}
