/** Investigation setup in the shared builder shell: Where, What with tools
 * and review inside it, and Limits. "Check setup" prepares a draft and shows
 * its plan and permissions; the check's own screen starts it. */
import useAction from "../../hooks/useAction";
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
import Fold from "../../ui/Fold";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import Well from "../../ui/Well";
import {
  BuilderBlocked,
  BuilderError,
  BuilderFooter,
  BuilderHeading,
  BuilderSection,
  DraftStatus,
  PICKER_LABEL,
  revealField,
  ReviewScreen,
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
      if (
        !saved.edited &&
        JSON.stringify(saved.definition) === JSON.stringify(newMission())
      )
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
  background = null,
  onBackgroundSetup,
}: {
  initialSessionId?: string | null;
  onChooseType?: (edited: boolean) => void;
  onDirtyChange?: (dirty: boolean) => void;
  onStarted: (m: Mission) => void;
  onClose: () => void;
  /** Whether Pipeline keeps running with its window closed, for the check. */
  background?: boolean | null;
  onBackgroundSetup?: () => void;
}) {
  const form = useRef<HTMLFormElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  // The draft prepared for review, reused while the setup is unchanged.
  const [prepared, setPrepared] = useState<{
    operation: string;
    mission: Mission;
  } | null>(null);
  const [reviewing, setReviewing] = useState(false);
  const starting = useAction();
  const [initial] = useState(() => recover(initialSessionId));
  const [draft, setDraft] = useState(initial.draft);
  // Nothing is saved until the first edit; a reopened draft keeps saving.
  const [edited, setEdited] = useState(initial.recovered);
  const [sessions, setSessions] = useState<SessionChoice[]>([]);
  const [choices, setChoices] = useState<MissionChoices | null>(null);
  const [methods, setMethods] = useState<MissionMethod[]>([]);
  const [profiles, setProfiles] = useState<{ id: string; name: string }[]>([]);
  const { busy, error, setError, run } = useAction();
  const choiceVersion = useRef(0);
  const blockedId = useId();
  /** Whether "Check setup" was pressed, after which setup says what it needs. */
  const [attempted, setAttempted] = useState(false);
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
  }, [setError]);
  const draftError = useAutomationDraft(draftKey, { ...draft, edited }, edited);
  // A saved draft survives leaving. Only an unsaved draft or a preparation in
  // flight would be lost.
  const dirty = Boolean(draftError) || busy || starting.busy;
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
  }, [draft.sessionId, setError]);
  function patch(update: Partial<MissionDefinition>) {
    setEdited(true);
    setDraft((d) => ({
      ...d,
      definition: { ...d.definition, ...update },
      operationId: crypto.randomUUID(),
    }));
  }
  const d = draft.definition;
  const example = newMission(d.mode);
  const written =
    Boolean(d.background.trim()) ||
    (Boolean(d.objective.trim()) && d.objective !== example.objective) ||
    (d.criteria.some((c) => c.trim()) &&
      d.criteria.join("\n") !== example.criteria.join("\n"));
  // Criteria keep their raw lines while typing; blank lines are not criteria.
  const criteria = d.criteria.map((c) => c.trim()).filter(Boolean);
  const loading = Boolean(draft.sessionId) && !choices && !error;
  const blocked = !draft.sessionId
    ? {
        field: "automation-session",
        message: "Choose a project conversation.",
      }
    : !choices
      ? {
          field: "automation-session",
          message: "The conversation’s project settings could not be loaded.",
        }
      : !d.name.trim()
        ? { field: "automation-name", message: "Name the automation." }
        : !d.objective.trim()
          ? {
              field: "automation-question",
              message: "Describe the research question and scope.",
            }
          : !criteria.length
            ? {
                field: "automation-criteria",
                message: "Add at least one completion criterion.",
              }
            : null;
  const needed = attempted && !loading ? blocked : null;
  const describedBy = (field: string) =>
    needed?.field === field ? blockedId : undefined;
  /** What a text field takes while setup waits for it. */
  const field = (id: string) => ({
    id,
    "aria-invalid": needed?.field === id || undefined,
    "aria-describedby": describedBy(id),
  });
  async function prepare() {
    if (busy || loading) return;
    setAttempted(true);
    if (blocked) {
      requestAnimationFrame(() =>
        revealField(document.getElementById(blocked.field)),
      );
      return;
    }
    // A limit outside its range. The browser says what the range is.
    const invalid = form.current?.querySelector<HTMLInputElement>(
      "input:invalid, select:invalid, textarea:invalid",
    );
    if (invalid) {
      requestAnimationFrame(() => {
        revealField(invalid);
        invalid.reportValidity();
      });
      return;
    }
    if (prepared?.operation === draft.operationId) {
      setReviewing(true);
      return;
    }
    await run(async () => {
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
      starting.setError("");
      setReviewing(true);
    });
  }
  async function start() {
    if (!prepared) return;
    await starting.run(async () => {
      const m = await missionClient.control(prepared.mission, "start");
      onDirtyChange?.(false);
      onStarted(m);
    });
  }
  if (reviewing && prepared)
    return (
      <ReviewScreen
        type="Investigation"
        name={prepared.mission.definition.name}
        headingRef={reviewHeading}
        error={starting.error}
        busy={starting.busy}
        background={background}
        onBackgroundSetup={onBackgroundSetup}
        onEdit={() => setReviewing(false)}
        onStart={() => void start()}
      >
        <p className="whitespace-pre-wrap break-words">
          {prepared.mission.definition.objective}
        </p>
        <Well>
          <MissionPlan mission={prepared.mission} />
        </Well>
      </ReviewScreen>
    );
  return (
    <form
      ref={form}
      className="mission-builder automation-shell"
      noValidate
      aria-label="New investigation"
      onChangeCapture={() => setEdited(true)}
      onSubmit={(e) => {
        e.preventDefault();
        void prepare();
      }}
    >
      <BuilderHeading
        title="Investigate a question"
        headingRef={heading}
        dirty={dirty}
        edited={edited}
        onChangeType={onChooseType}
      />
      <DraftStatus
        shown={edited}
        recovered={initial.recovered}
        written={written}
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
            id="automation-session"
            label={PICKER_LABEL}
            placeholder="Choose a project conversation"
            describedBy={describedBy("automation-session")}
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
            <TextField
              {...field("automation-name")}
              label="Automation name"
              maxLength={160}
              value={d.name}
              onChange={(e) => patch({ name: e.target.value })}
            />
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
                { value: "discovery", label: "Generate ideas within a topic" },
                { value: "maintenance", label: "Project maintenance" },
              ]}
            />
          </div>
          <TextField
            multiline
            {...field("automation-question")}
            label="Research question and scope"
            rows={4}
            value={d.objective}
            onChange={(e) => patch({ objective: e.target.value })}
            maxLength={8000}
          />
          <TextField
            multiline
            label="Current understanding"
            rows={2}
            value={d.background}
            onChange={(e) => patch({ background: e.target.value })}
            placeholder="What is known, what has failed, and any important constraints"
            maxLength={16000}
          />
          <TextField
            multiline
            {...field("automation-criteria")}
            label="Completion criteria"
            rows={5}
            placeholder="One per line"
            value={d.criteria.join("\n")}
            onChange={(e) => patch({ criteria: e.target.value.split("\n") })}
          />
          <Fold title="Tools and review" data-builder-section="tools">
            <ToolFields
              definition={d}
              onChange={patch}
              chosen={Boolean(draft.sessionId)}
              choices={choices}
              methods={methods}
              profiles={profiles}
            />
          </Fold>
        </BuilderSection>
        <BuilderSection title="Limits">
          <div className="mission-limits" data-builder-section="limits">
            <BudgetFields definition={d} onChange={patch} />
          </div>
        </BuilderSection>
      </fieldset>
      <BuilderFooter
        busy={busy}
        disabled={loading}
        describedBy={needed ? blockedId : undefined}
      >
        <BuilderError
          title="Couldn’t prepare the investigation."
          error={error}
        />
        {loading && (
          <Spinner
            inline
            label="Loading the conversation’s project settings…"
          />
        )}
        {needed && (
          <BuilderBlocked id={blockedId}>{needed.message}</BuilderBlocked>
        )}
      </BuilderFooter>
    </form>
  );
}
