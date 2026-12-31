/** Setup for automations built from steps, in the shared builder shell:
 * Where, What (template fields and the step outline), When, Limits, and a
 * last fold for the template and definition. "Check setup" prepares a
 * draft; the check's own screen starts it. */
import useAction from "../../hooks/useAction";
import { router } from "../../lib/router";
import {
  automationDraftKey,
  readAutomationDraft,
  clearAutomationDraft,
  useAutomationDraft,
} from "../../lib/automationDraft";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
import { useEffect, useRef, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import { isLatex, template } from "../../lib/taskTemplates";
import {
  type AfterFailure,
  type Chain,
  type Json,
  type SessionChoice,
  type TaskRun,
  type Trigger,
} from "../../lib/taskTypes";
import AfterFailureField from "./AfterFailure";
import CountField from "./CountField";
import LimitFields from "./LimitFields";
import OutlineEditor from "./OutlineEditor";
import {
  flattenSteps,
  namedInputs,
  namedInputsValid,
  requiredInputs,
} from "./language";
import { discardDraft } from "../../lib/automationClient";
import { Timing } from "./Timing";
import PaperInput from "./PaperInput";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import TextField from "../../ui/TextField";
import ScopePreview from "./ScopePreview";
import SelectField from "./SelectField";
import TemplateTools, { type SavedTemplate } from "./TemplateTools";
import {
  BuilderBlocked,
  BuilderError,
  BuilderFooter,
  BuilderHeading,
  BuilderSection,
  DraftStatus,
  PICKER_LABEL,
  ReviewScreen,
  revealField,
} from "./BuilderShell";
import "./Builder.css";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** What earlier versions called these starting points' automations. */
const FORMER_NAMES: Partial<Record<TemplateKind, string>> = {
  prompt: "Follow-up",
  input: "Wait and continue",
};
/** The instructions and questions written into a chain's steps. */
const prompts = (chain: Chain) =>
  flattenSteps(chain.steps).flatMap((step) =>
    "prompt" in step ? [step.prompt.trim()] : [],
  );

const LIMITS = { maxActions: 64, deadlineHours: 168, actionTimeoutSecs: 7200 };

export type TemplateKind = "review" | "prompt" | "input" | "blank";
/** The chooser's names for each starting point. */
const TEMPLATE_TITLES: Record<TemplateKind, string> = {
  review: "Review and revise",
  prompt: "Follow up",
  input: "Wait for input",
  blank: "Custom steps",
};
type Draft = {
  kind: TemplateKind;
  prompt: string;
  profile: string;
  rounds: number;
  path: string;
  pristine: boolean;
  editedChain: Chain | null;
  name: string;
  inputs: string;
  trigger: Trigger;
  /** Absent in drafts saved before the choice existed. */
  afterFailure?: AfterFailure;
};
const repeats = (trigger: Trigger) =>
  trigger.kind !== "now" && trigger.kind !== "once";

/** A draft an earlier version saved on open, before any edit. */
function untouchedDraft(
  value: Draft & { selectedTemplate: string; edited?: boolean },
) {
  return (
    !value.edited &&
    value.kind === value.selectedTemplate &&
    value.prompt === "" &&
    value.rounds === 3 &&
    value.path === "" &&
    value.pristine &&
    value.editedChain === null &&
    value.inputs.trim() === "{}" &&
    value.trigger.kind === "now" &&
    (value.name === FORMER_NAMES[value.kind] ||
      value.name ===
        (value.kind === "blank"
          ? "New automation"
          : template(value.kind, "", "").name))
  );
}

export default function Builder({
  initialSessionId,
  initialKind = "review",
  initialTemplate,
  onChooseType,
  initialPath,
  onStarted,
  onDirtyChange,
  onClose,
  background = null,
  onBackgroundSetup,
}: {
  initialSessionId?: string | null;
  initialKind?: TemplateKind;
  initialTemplate?: SavedTemplate;
  onChooseType: (edited: boolean) => void;
  /** Prefill the review-and-revise template with this input file. */
  initialPath?: string | null;
  onStarted: (run: TaskRun) => void;
  onDirtyChange?: (dirty: boolean) => void;
  onClose: () => void;
  /** Whether Pipeline keeps running with its window closed, for review. */
  background?: boolean | null;
  onBackgroundSetup?: () => void;
}) {
  // Each saved template gets its own draft, separate from Custom steps.
  const startingPoint = initialTemplate
    ? `saved:${initialTemplate.id}`
    : initialKind;
  const draftKey = automationDraftKey(startingPoint);
  const [recovered] = useState(() =>
    readAutomationDraft<
      Draft & { session: string; operation: string; selectedTemplate: string }
    >(
      draftKey,
      (value) =>
        typeof value.prompt === "string" &&
        typeof value.name === "string" &&
        typeof value.operation === "string" &&
        typeof value.session === "string" &&
        typeof value.inputs === "string" &&
        !!value.trigger &&
        ["review", "prompt", "input", "blank"].includes(value.kind),
      untouchedDraft,
    ),
  );
  // Nothing is saved until the first edit; a reopened draft keeps saving.
  const [edited, setEdited] = useState(Boolean(recovered));
  const [attempted, setAttempted] = useState(false);
  const surface = useRef<HTMLElement>(null);
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange]);
  const kind = recovered?.kind ?? initialKind;
  const [prompt, setPrompt] = useState(recovered?.prompt ?? "");
  const [profile, setProfile] = useState(recovered?.profile ?? "");
  const [rounds, setRounds] = useState(recovered?.rounds ?? 3);
  const [path, setPath] = useState(initialPath ?? recovered?.path ?? "");
  // While pristine, the outline regenerates from the quick fields above it;
  // the first structural edit takes ownership of the chain.
  const [pristine, setPristine] = useState(
    recovered?.pristine ?? !initialTemplate,
  );
  const [editedChain, setEditedChain] = useState<Chain | null>(
    () =>
      recovered?.editedChain ??
      (initialTemplate ? structuredClone(initialTemplate.chain) : null),
  );
  const [profiles, setProfiles] = useState<{ id: string; name: string }[]>([]);
  const [sessions, setSessions] = useState<SessionChoice[]>([]);
  const [session, setSession] = useState(
    initialSessionId ?? recovered?.session ?? "",
  );
  const [trigger, setTrigger] = useState<Trigger>(
    recovered?.trigger ?? { kind: "now" },
  );
  const [afterFailure, setAfterFailure] = useState<AfterFailure>(
    recovered?.afterFailure ?? "wait",
  );
  const [inputs, setInputs] = useState(recovered?.inputs ?? "{}");
  const { busy, error, setError, run } = useAction();
  const [importProblem, setImportProblem] = useState("");
  const [notice, setNotice] = useState("");
  const [name, setName] = useState(
    recovered?.name ??
      initialTemplate?.chain.name ??
      (initialKind === "blank"
        ? "New automation"
        : template(initialKind, "", "").name),
  );
  // The draft prepared for review, kept while its operation is unchanged so
  // Edit setup and Review again reuse it instead of preparing a second one.
  const [prepared, setPrepared] = useState<{
    operation: string;
    setup: string;
    run: TaskRun;
  } | null>(null);
  const [reviewing, setReviewing] = useState(false);
  const starting = useAction();
  const heading = useRef<HTMLHeadingElement>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const target = reviewing ? reviewHeading : heading;
    target.current?.focus({ preventScroll: true });
    target.current?.scrollIntoView?.({ block: "nearest" });
  }, [reviewing]);
  const selectedTemplate = recovered?.selectedTemplate ?? startingPoint;
  const [pathValid, setPathValid] = useState(!initialPath);
  const [pathTooLong, setPathTooLong] = useState(false);
  const operation = useRef(
    recovered &&
      (!initialSessionId || initialSessionId === recovered.session) &&
      !initialPath
      ? recovered.operation
      : crypto.randomUUID(),
  );
  const draftError = useAutomationDraft(
    draftKey,
    {
      edited,
      kind,
      prompt,
      profile,
      rounds,
      path,
      pristine,
      editedChain,
      name,
      inputs,
      trigger,
      afterFailure,
      session,
      operation: operation.current,
      selectedTemplate,
    },
    edited,
  );
  // A saved draft survives leaving. Only an unsaved draft or a preparation in
  // flight would be lost.
  const dirty = Boolean(draftError) || busy || starting.busy;
  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);
  const blank: Chain = {
    schemaVersion: 1,
    name: "New automation",
    description: "",
    steps: [],
    limits: LIMITS,
  };
  const source =
    editedChain ??
    (kind === "blank" ? blank : template(kind, prompt, profile, rounds, path));
  const chain = { ...source, name };
  // Named inputs matter only to a definition whose steps read one, such as an
  // imported file, or when values were already entered. Every name the steps
  // mention can be given a value; only those a step can't run without must be.
  const givenInputs = trigger.kind === "event" ? ["event"] : [];
  const inputNames = namedInputs(chain.steps, givenInputs);
  const neededInputs = requiredInputs(chain.steps, givenInputs);
  const inputText =
    inputs.trim() === "{}" && inputNames.length
      ? JSON.stringify(
          Object.fromEntries(inputNames.map((name) => [name, ""])),
          null,
          2,
        )
      : inputs;
  const showInputs = inputText.trim() !== "{}";
  const inputsValid = namedInputsValid(inputText);
  const missing = inputsValid
    ? neededInputs.find((name) => {
        const value = (JSON.parse(inputText) as Record<string, unknown>)[name];
        return value == null || value === "";
      })
    : undefined;
  const setChain = (next: Chain) => {
    operation.current = crypto.randomUUID();
    setEdited(true);
    setEditedChain(next);
    setPristine(false);
    setName(next.name);
  };
  useEffect(() => {
    let alive = true;
    void Promise.all([workflowProfileClient.profiles(), taskClient.sessions()])
      .then(([p, s]) => {
        if (!alive) return;
        setProfiles(p);
        setProfile(
          (old) =>
            old ||
            (p.find((v) => /automatic.*paper|auto.*review/i.test(v.name))?.id ??
              p[0]?.id ??
              ""),
        );
        setSessions(s);
      })
      .catch((e) => {
        if (alive) setError(workbenchErrorMessage(e));
      });
    return () => {
      alive = false;
    };
  }, [setError]);
  const blocked = !name.trim()
    ? {
        message: "Name the automation.",
        field: "automation-name",
      }
    : pristine && kind !== "blank" && !session
      ? {
          message: "Choose a project conversation.",
          field: "automation-session",
        }
      : pristine && kind === "review" && !profile
        ? {
            message: "Choose a workflow.",
            field: "automation-profile",
          }
        : pristine && kind !== "blank" && !prompt.trim() && !path
          ? {
              message: "Add instructions or choose an existing paper.",
              field: "automation-prompt",
            }
          : pristine && kind === "review" && !!path && !pathValid
            ? {
                message:
                  "Choose an available paper in this conversation’s project.",
                field: "automation-paper",
              }
            : // A single review never revises.
              pristine &&
                kind === "review" &&
                !!path &&
                pathTooLong &&
                rounds > 1
              ? {
                  message:
                    "This paper is longer than the 20,000 words or so that a revision can include. Under Steps, have “Address the review” revise the file in the conversation’s folder, and under “Capture the revised paper” choose that file for Save this.",
                  field: "automation-steps",
                }
              : !chain.steps.length
                ? {
                    message: "Add at least one step.",
                    field: "automation-steps",
                  }
                : !inputsValid
                  ? {
                      message:
                        'Named inputs must be a JSON object, for example {"paper": "draft.pdf"}.',
                      field: "automation-inputs",
                    }
                  : missing
                    ? {
                        message: `Add a value for “${missing}” under Named inputs.`,
                        field: "automation-inputs",
                      }
                    : null;
  async function review() {
    setAttempted(true);
    if (blocked) {
      requestAnimationFrame(() =>
        revealField(document.getElementById(blocked.field)),
      );
      return;
    }
    const invalid = surface.current?.querySelector<HTMLElement>(
      "input:invalid, select:invalid, textarea:invalid",
    );
    if (invalid) {
      requestAnimationFrame(() => revealField(invalid));
      return;
    }
    // Everything preparation reads; a change needs a new draft.
    const setup = JSON.stringify({
      chain,
      session,
      inputs,
      trigger,
      afterFailure,
    });
    if (prepared?.operation === operation.current) {
      if (prepared.setup === setup) {
        setReviewing(true);
        return;
      }
      operation.current = crypto.randomUUID();
    }
    await run(async () => {
      const validated = await taskClient.validate(JSON.stringify(chain));
      const parsed: unknown = JSON.parse(inputs);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
        throw new Error("Inputs must be a JSON object");
      // A name left blank here is one the steps can do without. Sent as "", it
      // would count as given.
      const values = Object.fromEntries(
        Object.entries(parsed as Record<string, Json>).filter(
          ([name, value]) => value !== "" || !inputNames.includes(name),
        ),
      );
      const preparedFor = operation.current;
      const next = await taskClient.prepare(
        validated,
        session || null,
        values,
        trigger,
        preparedFor,
        repeats(trigger) ? afterFailure : "wait",
      );
      // The prepared draft now holds the setup, as Ready to start.
      clearAutomationDraft(draftKey);
      if (prepared && prepared.run.id !== next.id)
        void discardDraft("task", prepared.run.id);
      setPrepared({ operation: preparedFor, setup, run: next });
      starting.setError("");
      setReviewing(true);
    });
  }
  async function start() {
    if (!prepared) return;
    await starting.run(async () => {
      const started = await taskClient.control(prepared.run, "start");
      onDirtyChange?.(false);
      onStarted(started);
    });
  }
  async function saveAsTemplate() {
    if (busy || !name.trim()) return;
    setNotice("");
    await run(async () => {
      const validated = await taskClient.validate(JSON.stringify(chain));
      await taskClient.saveChain(validated);
      setNotice(`Saved “${chain.name}” as a template.`);
    });
  }
  const title = selectedTemplate.startsWith("saved:")
    ? TEMPLATE_TITLES.blank
    : TEMPLATE_TITLES[selectedTemplate as TemplateKind];
  // Shown in the footer from the first attempt on.
  const problem = attempted ? blocked : null;
  const describes = (field: string) =>
    problem?.field === field ? "automation-blocked" : undefined;
  const customSteps = !pristine || kind === "blank";
  // What the starting point filled in is no loss.
  const given = prompts(
    initialTemplate?.chain ??
      (kind === "blank" ? blank : template(kind, "", profile, rounds, path)),
  );
  const written =
    Boolean(prompt.trim()) ||
    prompts(chain).some((text) => text && !given.includes(text));
  const place = sessions.find((s) => s.id === session) ?? null;
  if (reviewing && prepared)
    return (
      <ReviewScreen
        type={title}
        name={prepared.run.name}
        headingRef={reviewHeading}
        error={starting.error}
        busy={starting.busy}
        background={background}
        onBackgroundSetup={onBackgroundSetup}
        onEdit={() => setReviewing(false)}
        onStart={() => void start()}
      >
        <ScopePreview run={prepared.run} />
      </ReviewScreen>
    );
  return (
    <section
      ref={surface}
      className="task-builder automation-shell"
      aria-label="New automation"
      onChangeCapture={() => {
        operation.current = crypto.randomUUID();
        setEdited(true);
      }}
    >
      <BuilderHeading
        title={title}
        headingRef={heading}
        dirty={dirty}
        edited={edited}
        onChangeType={onChooseType}
      />
      <DraftStatus
        shown={edited}
        recovered={Boolean(recovered)}
        written={written}
        error={draftError}
        disabled={busy}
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
            describedBy={describes("automation-session")}
            value={session}
            onChange={(id) => {
              setEdited(true);
              operation.current = crypto.randomUUID();
              setSession(id);
            }}
            options={sessions.map((s) => ({
              value: s.id,
              label: s.workspaceName
                ? `${s.title} · ${s.workspaceName}`
                : s.title,
            }))}
          />
          {!sessions.length && (
            <p className="ui-muted">
              Create a conversation to give this automation a project and model
              connection.{" "}
              <Button
                size="sm"
                onClick={() =>
                  void router.navigate({ page: "workspace", surface: "chat" })
                }
              >
                Create conversation
              </Button>
            </p>
          )}
        </BuilderSection>
        <BuilderSection title="What">
          <TextField
            id="automation-name"
            label="Automation name"
            aria-invalid={attempted && !name.trim()}
            aria-describedby={describes("automation-name")}
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          {!customSteps && (
            <>
              <TextField
                multiline
                id="automation-prompt"
                label={
                  kind === "review"
                    ? "Idea or instructions"
                    : "What should happen next?"
                }
                aria-invalid={problem?.field === "automation-prompt"}
                aria-describedby={describes("automation-prompt")}
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                rows={4}
                placeholder={
                  kind === "review"
                    ? "Develop a paper about…"
                    : "Review the new results and explain what changed…"
                }
              />
              {kind === "review" && (
                <>
                  <div className="automation-step-row">
                    <SelectField
                      id="automation-profile"
                      label="Workflow"
                      describedBy={describes("automation-profile")}
                      value={profile}
                      onChange={(id) => {
                        setEdited(true);
                        operation.current = crypto.randomUUID();
                        setProfile(id);
                      }}
                      options={profiles.map((p) => ({
                        value: p.id,
                        label: p.name,
                      }))}
                    />
                    <CountField
                      label="Maximum reviews"
                      min={1}
                      max={32}
                      value={rounds}
                      onChange={setRounds}
                    />
                  </div>
                  <Fold
                    id="automation-paper"
                    title="Start from an existing paper"
                  >
                    <PaperInput
                      sessionId={session}
                      value={path}
                      onChange={(next) => {
                        setEdited(true);
                        setPath(next);
                      }}
                      onValidChange={setPathValid}
                      onTooLongChange={setPathTooLong}
                    />
                    {path && (
                      <p className="ui-muted">
                        {isLatex(path)
                          ? "The assistant edits the paper’s files where the conversation works. You accept its changes in Assistant edits."
                          : "Revisions are saved as Markdown."}
                      </p>
                    )}
                  </Fold>
                </>
              )}
            </>
          )}
          <Fold
            id="automation-steps"
            title={`Steps (${chain.steps.length})`}
            open={customSteps}
          >
            {!customSteps && (
              <p className="ui-muted">
                Built from the fields above. Editing a step replaces them.
              </p>
            )}
            <OutlineEditor
              chain={chain}
              onChange={setChain}
              profiles={profiles}
              place={place}
            />
          </Fold>
        </BuilderSection>
        <BuilderSection title="When">
          <Timing
            legendHidden
            value={trigger}
            onChange={(next) => {
              setEdited(true);
              setTrigger(next);
            }}
            workspaceId={place?.workspaceId}
          />
          {repeats(trigger) && (
            <AfterFailureField
              value={afterFailure}
              onChange={(next) => {
                setEdited(true);
                setAfterFailure(next);
              }}
            />
          )}
        </BuilderSection>
        <BuilderSection title="Limits">
          <LimitFields
            limits={chain.limits}
            onChange={(limits) => setChain({ ...chain, limits })}
          />
        </BuilderSection>
        <Fold title="Template and definition">
          <TemplateTools
            chain={chain}
            saveDisabled={busy || !name.trim() || !chain.steps.length}
            onSave={() => void saveAsTemplate()}
            onImport={setChain}
            onImportProblem={setImportProblem}
            onNotice={setNotice}
            onError={setError}
          />
          {showInputs && (
            <TextField
              multiline
              id="automation-inputs"
              label="Named inputs"
              inputClassName="font-mono"
              spellCheck={false}
              rows={3}
              aria-invalid={attempted && (!inputsValid || !!missing)}
              aria-describedby={describes("automation-inputs")}
              value={inputText}
              onChange={(e) => setInputs(e.target.value)}
            />
          )}
        </Fold>
      </fieldset>
      <BuilderFooter
        busy={busy}
        describedBy={problem ? "automation-blocked" : undefined}
        onReview={() => void review()}
      >
        {problem && (
          <BuilderBlocked id="automation-blocked">
            {problem.message}
          </BuilderBlocked>
        )}
        {importProblem && (
          <Notice tone="error" role="alert">
            {importProblem}
          </Notice>
        )}
        <BuilderError title="Couldn’t prepare the automation." error={error} />
        {notice && (
          <Notice variant="inline" role="status">
            {notice}
          </Notice>
        )}
      </BuilderFooter>
    </section>
  );
}
