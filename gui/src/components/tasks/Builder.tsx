import { router } from "../../lib/router";
import {
  automationDraftKey,
  readAutomationDraft,
  clearAutomationDraft,
  useAutomationDraft,
} from "../../lib/automationDraft";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import { AllowanceField } from "./Budget";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
/** Compact setup separates instructions and timing from the complete step editor. */
import { useEffect, useRef, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import { template } from "../../lib/taskTemplates";
import {
  type Chain,
  type Json,
  type SessionChoice,
  type TaskRun,
  type Trigger,
} from "../../lib/taskTypes";
import { NumberField } from "./NumberField";
import OutlineEditor from "./OutlineEditor";
import { Timing } from "./Timing";
import ReportIssueLink from "../ReportIssueLink";
import PaperInput from "./PaperInput";
import useTabList from "../../hooks/useTabList";
import "./Builder.css";

const LIMITS = { maxActions: 64, deadlineHours: 168, actionTimeoutSecs: 7200 };

export type TemplateKind = "review" | "prompt" | "input" | "blank";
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
};

export default function Builder({
  initialSessionId,
  initialKind = "review",
  onChooseType,
  initialPath,
  onPrepared,
  onDirtyChange,
  onClose,
}: {
  initialSessionId?: string | null;
  initialKind?: TemplateKind;
  onChooseType?: () => void;
  /** Prefill the review-and-revise template with this input file. */
  initialPath?: string | null;
  onPrepared: (run: TaskRun) => void;
  onDirtyChange?: (dirty: boolean) => void;
  onClose: () => void;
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
    ),
  );
  useEffect(() => {
    if (recovered) onDirtyChange?.(true);
  }, [recovered, onDirtyChange]);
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
  const [saved, setSaved] = useState<{ id: string; chain: Chain }[]>([]);
  const [inputs, setInputs] = useState(recovered?.inputs ?? "{}");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [name, setName] = useState(
    recovered?.name ??
      (initialKind === "blank"
        ? "New automation"
        : template(initialKind, "", "").name),
  );
  const [section, setSection] = useState(
    initialKind === "blank" ? "steps" : "setup",
  );
  const tabs = useTabList(["setup", "steps", "advanced"], section, setSection);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
    heading.current?.scrollIntoView?.({ block: "nearest" });
  }, []);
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
  const draftError = useAutomationDraft(draftKey, {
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
    session,
    operation: operation.current,
    selectedTemplate,
  });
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
  const setChain = (next: Chain) => {
    operation.current = crypto.randomUUID();
    onDirtyChange?.(true);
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
    setSelectedTemplate(key);
    setSection(draft.kind === "blank" || !draft.pristine ? "steps" : "setup");
    setError("");
    setNotice("Your edits stay with each template while this builder is open.");
    onDirtyChange?.(true);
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
        if (alive) setError(String(e));
      });
    return () => {
      alive = false;
    };
  }, []);
  const blocked = !name.trim()
    ? {
        message: "Name the automation.",
        field: "automation-name",
        section: "setup",
      }
    : pristine && kind !== "blank" && !session
      ? {
          message: "Choose a conversation.",
          field: "automation-session",
          section: "setup",
        }
      : pristine && kind === "review" && !profile
        ? {
            message: "Choose a review design.",
            field: "automation-profile",
            section: "setup",
          }
        : pristine && kind !== "blank" && !prompt.trim() && !path
          ? {
              message: "Add instructions or choose an existing paper.",
              field: "automation-prompt",
              section: "setup",
            }
          : pristine && kind === "review" && !!path && !pathValid
            ? {
                message:
                  "Choose an available paper in this conversation’s project.",
                field: "automation-paper",
                section: "setup",
              }
            : !chain.steps.length
              ? {
                  message: "Add at least one step.",
                  field: "automation-steps",
                  section: "steps",
                }
              : null;
  async function prepare() {
    setAttempted(true);
    if (blocked) {
      setSection(blocked.section);
      requestAnimationFrame(() => {
        const field = document.getElementById(blocked.field);
        if (field instanceof HTMLDetailsElement) field.open = true;
        (field?.querySelector<HTMLElement>("input, button") ?? field)?.focus();
      });
      return;
    }
    const invalid = surface.current?.querySelector<HTMLElement>(
      "input:invalid, select:invalid, textarea:invalid",
    );
    if (invalid) {
      const panel = invalid.closest<HTMLElement>("[data-builder-section]");
      if (panel?.dataset.builderSection)
        setSection(panel.dataset.builderSection);
      requestAnimationFrame(() => invalid.focus());
      return;
    }

    setBusy(true);
    setError("");
    try {
      const validated = await taskClient.validate(JSON.stringify(chain));
      const parsed: unknown = JSON.parse(inputs);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
        throw new Error("Inputs must be a JSON object");
      const run = await taskClient.prepare(
        validated,
        session || null,
        parsed as Record<string, Json>,
        trigger,
        operation.current,
      );
      clearAutomationDraft(draftKey);
      onDirtyChange?.(false);
      onPrepared(run);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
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
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section
      ref={surface}
      className="task-builder"
      aria-label="New automation"
      onChangeCapture={() => {
        operation.current = crypto.randomUUID();
        onDirtyChange?.(true);
      }}
    >
      <div className="task-section-heading">
        <h2 ref={heading} tabIndex={-1}>
          New automation
        </h2>
        <div className="automation-heading-actions">
          {onChooseType && (
            <button
              type="button"
              className="ui-button ui-button--sm"
              onClick={onChooseType}
            >
              Change type
            </button>
          )}
          <IconButton
            type="button"
            onClick={onClose}
            label="Close new automation"
          >
            <Icon name="close" className="h-4 w-4" />
          </IconButton>
        </div>
      </div>
      {!onChooseType && (
        <details>
          <summary>Change type</summary>{" "}
          <div
            className="task-template-picker"
            aria-label="Automation template"
          >
            {(
              [
                ["review", "Review and revise"],
                ["prompt", "Follow up"],
                ["input", "Wait for input"],
                ["blank", "Start empty"],
              ] as const
            ).map(([id, title]) => (
              <button
                key={id}
                type="button"
                aria-label={title}
                aria-pressed={selectedTemplate === id}
                onClick={() => selectTemplate(id)}
              >
                <strong>{title}</strong>
              </button>
            ))}
          </div>
        </details>
      )}
      <div className="flex flex-wrap items-center gap-2 text-ui-meta text-ink-muted">
        <span>
          {recovered ? "Draft restored. " : ""}Draft saved on this device.
        </span>
        <button
          type="button"
          className="ui-button ui-button--sm"
          disabled={busy}
          onClick={() => {
            clearAutomationDraft(draftKey);
            onDirtyChange?.(false);
            onClose();
          }}
        >
          Discard draft
        </button>
      </div>
      {draftError && (
        <p role="alert" className="task-error">
          {draftError}
        </p>
      )}
      <fieldset disabled={busy} className="automation-builder-fields">
        <div className="automation-builder-context">
          <label>
            Automation name
            <input
              id="automation-name"
              aria-invalid={attempted && !name.trim()}
              aria-describedby={
                attempted && !name.trim() ? "automation-blocked" : undefined
              }
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          <label>
            Conversation
            <select
              id="automation-session"
              aria-invalid={
                attempted && blocked?.field === "automation-session"
              }
              value={session}
              onChange={(e) => setSession(e.target.value)}
            >
              <option value="">Select a conversation</option>
              {sessions.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.title}
                  {s.workspaceName ? ` · ${s.workspaceName}` : ""}
                </option>
              ))}
            </select>
          </label>
        </div>
        {!sessions.length && (
          <p className="task-muted">
            Create a conversation to give this automation a project and model
            connection.{" "}
            <button
              type="button"
              onClick={() =>
                void router.navigate({ page: "workspace", surface: "chat" })
              }
            >
              Create conversation
            </button>
          </p>
        )}
        <details>
          <summary>My templates</summary>
          <label>
            My templates
            <select
              value={
                selectedTemplate.startsWith("saved:")
                  ? selectedTemplate.slice(6)
                  : ""
              }
              onChange={(e) => {
                const item = saved.find((v) => v.id === e.target.value);
                if (item) selectTemplate(`saved:${item.id}`, item.chain);
              }}
            >
              <option value="">
                {saved.length ? "Choose a template" : "No saved templates yet"}
              </option>
              {saved.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.chain.name}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            disabled={busy || !name.trim() || !chain.steps.length}
            onClick={() => void saveAsTemplate()}
          >
            Save as template
          </button>
        </details>
        <div
          className="ui-page-tabs"
          role="tablist"
          aria-label="Automation settings"
        >
          {["setup", "steps", "advanced"].map((id) => (
            <button key={id} {...tabs.tabProps(id)}>
              {
                {
                  setup: "Setup & schedule",
                  steps: "Steps & limits",
                  advanced: "Definition (advanced)",
                }[id]
              }
            </button>
          ))}
        </div>
        <div
          data-builder-section="setup"
          {...tabs.panelProps("setup")}
          hidden={section !== "setup"}
        >
          <div className="automation-builder-columns">
            <section
              className="automation-builder-card automation-builder-stack"
              aria-label="Instructions"
            >
              {pristine && kind !== "blank" && (
                <>
                  <label>
                    {kind === "review"
                      ? "Idea or instructions"
                      : "What should happen next?"}
                    <textarea
                      id="automation-prompt"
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
                      <div className="task-form-row">
                        <label>
                          Review design
                          <select
                            id="automation-profile"
                            aria-invalid={
                              attempted &&
                              blocked?.field === "automation-profile"
                            }
                            value={profile}
                            onChange={(e) => setProfile(e.target.value)}
                          >
                            {profiles.map((p) => (
                              <option key={p.id} value={p.id}>
                                {p.name}
                              </option>
                            ))}
                          </select>
                        </label>
                        <label>
                          Maximum reviews
                          <NumberField
                            min={1}
                            max={32}
                            value={rounds}
                            onChange={setRounds}
                          />
                        </label>
                      </div>
                      <details id="automation-paper" tabIndex={-1}>
                        <summary>Start from an existing paper</summary>
                        <PaperInput
                          sessionId={session}
                          value={path}
                          onChange={(next) => {
                            onDirtyChange?.(true);
                            setPath(next);
                          }}
                          onValidChange={setPathValid}
                        />
                        <p className="task-muted">
                          Leave blank to draft from your idea. Revisions from
                          this template are saved as Markdown.
                        </p>
                      </details>
                    </>
                  )}
                </>
              )}
              {(!pristine || kind === "blank") && (
                <div>
                  <h3>Custom steps</h3>

                  <button type="button" onClick={() => setSection("steps")}>
                    Edit steps and limits
                  </button>
                </div>
              )}
            </section>
            <section className="automation-builder-card" aria-label="Schedule">
              <Timing
                value={trigger}
                onChange={(next) => {
                  onDirtyChange?.(true);
                  setTrigger(next);
                }}
                workspaceId={
                  sessions.find((s) => s.id === session)?.workspaceId
                }
              />
            </section>
          </div>
        </div>
        <div
          data-builder-section="steps"
          {...tabs.panelProps("steps")}
          hidden={section !== "steps"}
        >
          <div className="automation-builder-columns automation-builder-step-columns">
            <section
              className="automation-builder-card"
              aria-label="Automation steps"
            >
              <h3 id="automation-steps" tabIndex={-1}>
                Steps
              </h3>
              <OutlineEditor
                chain={chain}
                onChange={setChain}
                profiles={profiles}
              />
            </section>
            <section
              className="automation-builder-card automation-builder-stack"
              aria-label="Limits and templates"
            >
              <h3>Limits</h3>
              {/* Same ranges as validate() in orchestration/definition.rs. */}
              <div className="task-form-row">
                <label>
                  Action limit
                  <NumberField
                    min={1}
                    max={1024}
                    value={chain.limits.maxActions}
                    onChange={(maxActions) =>
                      setChain({
                        ...chain,
                        limits: { ...chain.limits, maxActions },
                      })
                    }
                  />
                </label>
                <AllowanceField
                  cents={chain.limits.maxApiCostCents}
                  onChange={(maxApiCostCents) =>
                    setChain({
                      ...chain,
                      limits: { ...chain.limits, maxApiCostCents },
                    })
                  }
                />
                <label>
                  Deadline (hours)
                  <NumberField
                    min={1}
                    max={8760}
                    value={chain.limits.deadlineHours}
                    onChange={(deadlineHours) =>
                      setChain({
                        ...chain,
                        limits: { ...chain.limits, deadlineHours },
                      })
                    }
                  />
                </label>
              </div>
            </section>
          </div>
        </div>
        <div
          data-builder-section="advanced"
          {...tabs.panelProps("advanced")}
          hidden={section !== "advanced"}
        >
          <section className="automation-builder-card task-advanced">
            <h3>Definition (advanced)</h3>
            <pre className="task-code" aria-label="Automation definition">
              {JSON.stringify(chain, null, 2)}
            </pre>
            <div className="task-actions">
              <button
                type="button"
                onClick={() =>
                  void navigator.clipboard
                    ?.writeText(JSON.stringify(chain, null, 2))
                    .then(() => setNotice("Definition copied."))
                    .catch(() => setError("Could not copy the definition."))
                }
              >
                Copy definition
              </button>
              <label className="task-import">
                Import automation
                <input
                  type="file"
                  accept=".json,application/json"
                  onChange={(e) => {
                    const file = e.target.files?.[0];
                    if (!file) return;
                    if (file.size > 262144) {
                      setError("Chain exceeds 256 KiB");
                      return;
                    }
                    void file
                      .text()
                      .then(taskClient.validate)
                      .then((c) => setChain(c))
                      .catch((err) => setError(String(err)));
                    e.target.value = "";
                  }}
                />
              </label>
            </div>
            <label>
              Named inputs
              <textarea
                className="task-code"
                spellCheck={false}
                rows={3}
                value={inputs}
                onChange={(e) => setInputs(e.target.value)}
              />
            </label>
          </section>
        </div>
      </fieldset>
      <footer className="automation-builder-footer">
        <div>
          {blocked && (
            <p
              id="automation-blocked"
              role={attempted ? "alert" : "status"}
              className="task-muted"
            >
              {blocked.message}
            </p>
          )}
          {error && (
            <p className="task-error" role="alert">
              {error}
              <ReportIssueLink />
            </p>
          )}
          {notice && (
            <p className="task-muted" role="status">
              {notice}
            </p>
          )}
        </div>
        <button
          className="ui-button ui-button--primary"
          disabled={busy}
          aria-describedby={blocked ? "automation-blocked" : undefined}
          onClick={() => void prepare()}
        >
          {busy ? "Preparing…" : "Preview automation →"}
        </button>
      </footer>
    </section>
  );
}
