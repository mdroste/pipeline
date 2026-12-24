/** Setup for automations built from steps, in the shared builder shell:
 * Where, What (template fields and the step outline), When, Limits, and an
 * Advanced disclosure for templates and the definition. "Review automation"
 * prepares a draft; the review screen starts it. */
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
import LimitFields from "./LimitFields";
import { NumberField } from "./NumberField";
import OutlineEditor from "./OutlineEditor";
import { namedInputs } from "./language";
import { discardDraft } from "../../lib/automationClient";
import { Timing } from "./Timing";
import PaperInput from "./PaperInput";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import ScopePreview from "./ScopePreview";
import SelectField from "./SelectField";
import {
  BuilderError,
  BuilderFooter,
  BuilderHeading,
  BuilderSection,
  DraftStatus,
  PICKER_LABEL,
  ReviewScreen,
} from "./BuilderShell";
import "./Builder.css";
import { workbenchErrorMessage } from "../../lib/workbenchError";

const LIMITS = { maxActions: 64, deadlineHours: 168, actionTimeoutSecs: 7200 };

export type TemplateKind = "review" | "prompt" | "input" | "blank";
/** The chooser's names for each starting point. */
export const TEMPLATE_TITLES: Record<TemplateKind, string> = {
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

/** Named inputs are a JSON object of values the steps refer to by name. */
function namedInputsValid(text: string) {
  try {
    const parsed: unknown = JSON.parse(text);
    return !!parsed && typeof parsed === "object" && !Array.isArray(parsed);
  } catch {
    return false;
  }
}

/** A draft an earlier version saved on open, before any edit. */
function untouchedDraft(value: Draft & { selectedTemplate: string }) {
  return (
    value.kind === value.selectedTemplate &&
    value.prompt === "" &&
    value.rounds === 3 &&
    value.path === "" &&
    value.pristine &&
    value.editedChain === null &&
    value.inputs.trim() === "{}" &&
    value.trigger.kind === "now" &&
    value.name ===
      (value.kind === "blank"
        ? "New automation"
        : template(value.kind, "", "").name)
  );
}

export default function Builder({
  initialSessionId,
  initialKind = "review",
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
  onChooseType?: () => void;
  /** Prefill the review-and-revise template with this input file. */
  initialPath?: string | null;
  onStarted: (run: TaskRun) => void;
  onDirtyChange?: (dirty: boolean) => void;
  onClose: () => void;
  /** Whether Pipeline keeps running with its window closed, for review. */
  background?: boolean | null;
  onBackgroundSetup?: () => void;
}) {
  const draftKey = automationDraftKey(initialKind);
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
  const [kind, setKind] = useState<TemplateKind>(
    recovered?.kind ?? initialKind,
  );
  const [prompt, setPrompt] = useState(recovered?.prompt ?? "");
  const [profile, setProfile] = useState(recovered?.profile ?? "");
  const [rounds, setRounds] = useState(recovered?.rounds ?? 3);
  const [path, setPath] = useState(initialPath ?? recovered?.path ?? "");
  // While pristine, the outline regenerates from the quick fields above it;
  // the first structural edit takes ownership of the chain.
  const [pristine, setPristine] = useState(recovered?.pristine ?? true);
  const [editedChain, setEditedChain] = useState<Chain | null>(
    recovered?.editedChain ?? null,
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
  const [saved, setSaved] = useState<{ id: string; chain: Chain }[]>([]);
  const [inputs, setInputs] = useState(recovered?.inputs ?? "{}");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [importProblem, setImportProblem] = useState("");
  const [notice, setNotice] = useState("");
  const [name, setName] = useState(
    recovered?.name ??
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
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const target = reviewing ? reviewHeading : heading;
    target.current?.focus({ preventScroll: true });
    target.current?.scrollIntoView?.({ block: "nearest" });
  }, [reviewing]);
  const [selectedTemplate, setSelectedTemplate] = useState<string>(
    recovered?.selectedTemplate ?? initialKind,
  );
  const drafts = useRef(new Map<string, Draft>());
  const [pathValid, setPathValid] = useState(!initialPath);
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
  const dirty = Boolean(draftError) || busy || starting;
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
  // imported file, or when values were already entered.
  const inputNames = namedInputs(
    chain.steps,
    trigger.kind === "event" ? ["event"] : [],
  );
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
    ? inputNames.find((name) => {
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
  function selectTemplate(key: string, savedChain?: Chain) {
    operation.current = crypto.randomUUID();
    if (key === selectedTemplate) return;
    drafts.current.set(
      selectedTemplate,
      structuredClone({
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
      }),
    );
    const nextKind = savedChain ? "blank" : (key as TemplateKind);
    const draft = drafts.current.get(key) ?? {
      kind: nextKind,
      prompt: "",
      profile,
      rounds: 3,
      path: "",
      pristine: !savedChain,
      editedChain: savedChain ? structuredClone(savedChain) : null,
      name:
        savedChain?.name ??
        (nextKind === "blank"
          ? "New automation"
          : template(nextKind, "", profile).name),
      inputs: "{}",
      trigger: { kind: "now" } as Trigger,
    };
    setKind(draft.kind);
    setPrompt(draft.prompt);
    setProfile(draft.profile);
    setRounds(draft.rounds);
    setPath(draft.path);
    setPristine(draft.pristine);
    setEditedChain(draft.editedChain);
    setName(draft.name);
    setInputs(draft.inputs);
    setTrigger(draft.trigger);
    setAfterFailure(draft.afterFailure ?? "wait");
    setSelectedTemplate(key);
    setError("");
    setNotice("Your edits stay with each template while this builder is open.");
    setEdited(true);
  }
  useEffect(() => {
    let alive = true;
    void Promise.all([
      workflowProfileClient.profiles(),
      taskClient.sessions(),
      taskClient.chains(),
    ])
      .then(([p, s, c]) => {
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
        setSaved(c);
      })
      .catch((e) => {
        if (alive) setError(workbenchErrorMessage(e));
      });
    return () => {
      alive = false;
    };
  }, []);
  const blocked = !name.trim()
    ? {
        message: "Name the automation.",
        field: "automation-name",
      }
    : pristine && kind !== "blank" && !session
      ? {
          message: "Choose a conversation.",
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
  /** Reveals a field that may sit inside a closed disclosure, then focuses it. */
  function reveal(field: HTMLElement | null) {
    for (let open = field; open; open = open.parentElement)
      if (open instanceof HTMLDetailsElement) open.open = true;
    (
      field?.querySelector<HTMLElement>("input, button, select, textarea") ??
      field
    )?.focus();
  }
  async function review() {
    setAttempted(true);
    if (blocked) {
      requestAnimationFrame(() =>
        reveal(document.getElementById(blocked.field)),
      );
      return;
    }
    const invalid = surface.current?.querySelector<HTMLElement>(
      "input:invalid, select:invalid, textarea:invalid",
    );
    if (invalid) {
      requestAnimationFrame(() => reveal(invalid));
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
    setBusy(true);
    setError("");
    try {
      const validated = await taskClient.validate(JSON.stringify(chain));
      const parsed: unknown = JSON.parse(inputs);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
        throw new Error("Inputs must be a JSON object");
      const preparedFor = operation.current;
      const run = await taskClient.prepare(
        validated,
        session || null,
        parsed as Record<string, Json>,
        trigger,
        preparedFor,
        repeats(trigger) ? afterFailure : "wait",
      );
      // The prepared draft now holds the setup, as Ready to start.
      clearAutomationDraft(draftKey);
      if (prepared && prepared.run.id !== run.id)
        void discardDraft("task", prepared.run.id);
      setPrepared({ operation: preparedFor, setup, run });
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
      const run = await taskClient.control(prepared.run, "start");
      onDirtyChange?.(false);
      onStarted(run);
    } catch (e) {
      setStartError(workbenchErrorMessage(e));
    } finally {
      setStarting(false);
    }
  }
  async function saveAsTemplate() {
    if (busy || !name.trim()) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const validated = await taskClient.validate(JSON.stringify(chain));
      await taskClient.saveChain(validated);
      setSaved(await taskClient.chains());
      setNotice(`Saved “${chain.name}” to My templates.`);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  const title = selectedTemplate.startsWith("saved:")
    ? TEMPLATE_TITLES.blank
    : TEMPLATE_TITLES[selectedTemplate as TemplateKind];
  const customSteps = !pristine || kind === "blank";
  const place = sessions.find((s) => s.id === session) ?? null;
  if (reviewing && prepared)
    return (
      <ReviewScreen
        type={title}
        headingRef={reviewHeading}
        error={startError}
        busy={starting}
        note="Starting may begin model calls. Results stay in the project."
        onEdit={() => setReviewing(false)}
        onStart={() => void start()}
      >
        <ScopePreview
          run={prepared.run}
          heading={false}
          background={background}
          onBackgroundSetup={onBackgroundSetup}
        />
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
        onChangeType={onChooseType}
      />
      {!onChooseType && (
        <details className="task-disclosure">
          <summary>Change type</summary>{" "}
          <div
            className="task-template-picker"
            aria-label="Automation template"
          >
            {(["review", "prompt", "input", "blank"] as const).map((id) => (
              <button
                key={id}
                type="button"
                className="ui-button ui-button--sm"
                aria-pressed={selectedTemplate === id}
                onClick={() => selectTemplate(id)}
              >
                {TEMPLATE_TITLES[id]}
              </button>
            ))}
          </div>
        </details>
      )}
      <DraftStatus
        shown={edited}
        recovered={Boolean(recovered)}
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
            placeholder="Select a conversation"
            describedBy={
              attempted && blocked?.field === "automation-session"
                ? "automation-blocked"
                : undefined
            }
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
            <p className="task-muted">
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
          <label className="task-field">
            Automation name
            <input
              id="automation-name"
              className="ui-input"
              aria-invalid={attempted && !name.trim()}
              aria-describedby={
                attempted && !name.trim() ? "automation-blocked" : undefined
              }
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          {!customSteps && (
            <>
              <label className="task-field">
                {kind === "review"
                  ? "Idea or instructions"
                  : "What should happen next?"}
                <textarea
                  id="automation-prompt"
                  className="ui-input"
                  aria-invalid={
                    attempted && blocked?.field === "automation-prompt"
                  }
                  value={prompt}
                  onChange={(e) => setPrompt(e.target.value)}
                  rows={4}
                  placeholder={
                    kind === "review"
                      ? "Develop a paper about…"
                      : "Review the new results and explain what changed…"
                  }
                />
              </label>
              {kind === "review" && (
                <>
                  <div className="automation-step-row">
                    <SelectField
                      id="automation-profile"
                      label="Workflow"
                      describedBy={
                        attempted && blocked?.field === "automation-profile"
                          ? "automation-blocked"
                          : undefined
                      }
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
                    <label className="task-field">
                      Maximum reviews
                      <NumberField
                        min={1}
                        max={32}
                        value={rounds}
                        onChange={setRounds}
                      />
                    </label>
                  </div>
                  <details
                    id="automation-paper"
                    className="task-disclosure"
                    tabIndex={-1}
                  >
                    <summary>Start from an existing paper</summary>
                    <PaperInput
                      sessionId={session}
                      value={path}
                      onChange={(next) => {
                        setEdited(true);
                        setPath(next);
                      }}
                      onValidChange={setPathValid}
                    />
                    <p className="task-muted">
                      {isLatex(path)
                        ? "The assistant edits the paper's files where the conversation works. You accept its changes in Assistant edits."
                        : "Revisions are saved as Markdown, except that a LaTeX paper stays in LaTeX."}
                    </p>
                  </details>
                </>
              )}
            </>
          )}
          <details
            id="automation-steps"
            className="task-disclosure"
            open={customSteps}
          >
            <summary>
              Steps ({chain.steps.length})
              {!customSteps && (
                <span className="task-muted">
                  {" "}
                  · Built from the fields above. Editing a step replaces them.
                </span>
              )}
            </summary>
            <OutlineEditor
              chain={chain}
              onChange={setChain}
              profiles={profiles}
              place={place}
            />
          </details>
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
        <details className="automation-advanced task-advanced">
          <summary>
            {showInputs
              ? "Advanced: templates, definition, and named inputs"
              : "Advanced: templates and definition"}
          </summary>
          <div className="automation-step-row">
            <SelectField
              label="My templates"
              placeholder={
                saved.length ? "Choose a template" : "No saved templates yet"
              }
              disabled={!saved.length}
              value={
                selectedTemplate.startsWith("saved:")
                  ? selectedTemplate.slice(6)
                  : ""
              }
              onChange={(id) => {
                const item = saved.find((v) => v.id === id);
                if (item) selectTemplate(`saved:${item.id}`, item.chain);
              }}
              options={saved.map((item) => ({
                value: item.id,
                label: item.chain.name,
              }))}
            />
            <div className="self-end">
              <Button
                size="sm"
                disabled={busy || !name.trim() || !chain.steps.length}
                onClick={() => void saveAsTemplate()}
              >
                Save as template
              </Button>
            </div>
          </div>
          <pre className="task-code" aria-label="Automation definition">
            {JSON.stringify(chain, null, 2)}
          </pre>
          <div className="task-actions">
            <Button
              size="sm"
              onClick={() =>
                void navigator.clipboard
                  ?.writeText(JSON.stringify(chain, null, 2))
                  .then(() => setNotice("Definition copied."))
                  .catch(() => setError("Couldn't copy the definition."))
              }
            >
              Copy definition
            </Button>
            <label className="ui-button ui-button--sm task-import">
              Import automation…
              <input
                type="file"
                accept=".json,application/json"
                onChange={(e) => {
                  const file = e.target.files?.[0];
                  if (!file) return;
                  setImportProblem("");
                  if (file.size > 262144) {
                    setImportProblem(
                      "This automation file is larger than 256 KB.",
                    );
                    e.target.value = "";
                    return;
                  }
                  void file
                    .text()
                    .then(taskClient.validate)
                    .then((c) => setChain(c))
                    .catch((err) => setError(workbenchErrorMessage(err)));
                  e.target.value = "";
                }}
              />
            </label>
          </div>
          {showInputs && (
            <label className="task-field">
              Named inputs
              <textarea
                id="automation-inputs"
                className="ui-input task-code"
                spellCheck={false}
                rows={3}
                aria-invalid={attempted && (!inputsValid || !!missing)}
                aria-describedby={
                  blocked?.field === "automation-inputs"
                    ? "automation-blocked"
                    : undefined
                }
                value={inputText}
                onChange={(e) => setInputs(e.target.value)}
              />
            </label>
          )}
        </details>
      </fieldset>
      <BuilderFooter
        busy={busy}
        describedBy={blocked ? "automation-blocked" : undefined}
        onReview={() => void review()}
      >
        {blocked && (
          <p
            id="automation-blocked"
            role={attempted ? "alert" : "status"}
            className="task-muted"
          >
            {blocked.message}
          </p>
        )}
        {importProblem && (
          <Notice tone="error" role="alert">
            {importProblem}
          </Notice>
        )}
        <BuilderError title="Couldn't prepare the automation." error={error} />
        {notice && (
          <p className="task-muted" role="status">
            {notice}
          </p>
        )}
      </BuilderFooter>
    </section>
  );
}
