import {
  automationDraftKey,
  readAutomationDraft,
  clearAutomationDraft,
  useAutomationDraft,
} from "../../lib/automationDraft";
import { displayPath } from "../../lib/displayPath";
import { Icon } from "../../ui/icons";
import { open } from "@tauri-apps/plugin-dialog";
import IconButton from "../../ui/IconButton";
import { useEffect, useId, useRef, useState } from "react";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
import { taskClient } from "../../lib/taskClient";
import { type SessionChoice } from "../../lib/taskTypes";
import {
  discoveryClient,
  discoveryError,
  newDiscovery,
  type DiscoveryMode,
  type DiscoveryDefinition,
  type DiscoveryRun,
} from "../../lib/discoveryClient";
import BudgetPreview from "./BudgetPreview";
import SetupOptions, { CountField } from "./SetupOptions";
import "./setup.css";
import ReportIssueLink from "../ReportIssueLink";

export default function Builder({
  initialMode,
  initialSessionId,
  onChooseType,
  onDirtyChange,
  onStarted,
  onClose,
}: {
  initialMode: DiscoveryMode;
  initialSessionId?: string | null;
  onChooseType?: () => void;
  onDirtyChange?: (dirty: boolean) => void;
  onStarted: (run: DiscoveryRun) => void;
  onClose: () => void;
}) {
  const draftKey = automationDraftKey("discovery");
  const [recovered] = useState(() =>
    readAutomationDraft<{
      definition: DiscoveryDefinition;
      session: string;
      projectRoot: string | null;
      operation: string;
    }>(
      draftKey,
      (value) =>
        value.definition?.schemaVersion === 1 &&
        typeof value.definition.prompt === "string" &&
        typeof value.session === "string" &&
        typeof value.operation === "string",
    ),
  );
  const [preview, setPreview] = useState(false);
  const [definition, setDefinition] = useState<DiscoveryDefinition>(
    () =>
      recovered?.definition ?? {
        ...newDiscovery(initialMode),
        acquireLiterature: !initialSessionId,
      },
  );
  const [session, setSession] = useState(
    initialSessionId ?? recovered?.session ?? "",
  );
  const [projectRoot, setProjectRoot] = useState<string | null>(
    recovered?.projectRoot ?? null,
  );
  const [sessions, setSessions] = useState<SessionChoice[]>([]);
  const [profiles, setProfiles] = useState<{ id: string; name: string }[]>([]);
  const [operation, setOperation] = useState(() =>
    recovered && (!initialSessionId || initialSessionId === recovered.session)
      ? recovered.operation
      : crypto.randomUUID(),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const draftError = useAutomationDraft(draftKey, {
    definition,
    session,
    projectRoot,
    operation,
  });
  const mounted = useRef(true);
  const previewHeading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (preview) previewHeading.current?.focus();
  }, [preview]);
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange]);
  const blockedId = useId();
  const modeGroup = useId();
  useEffect(() => {
    mounted.current = true;
    let live = true;
    void Promise.all([taskClient.sessions(), workflowProfileClient.profiles()])
      .then(([s, p]) => {
        if (live) {
          setSessions(s.filter((s) => s.workspaceName));
          setProfiles(p);
        }
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
      mounted.current = false;
    };
  }, []);
  function patch(update: Partial<DiscoveryDefinition>) {
    setDefinition((d) => ({ ...d, ...update }));
    setOperation(crypto.randomUUID());
  }
  const connection = sessions.find(
    (choice) => choice.id === session,
  )?.connectionId;
  const invalid =
    discoveryError(definition) ??
    (!session && !projectRoot
      ? "Choose a folder for the new project."
      : null) ??
    ((definition.ideaAgents ?? 0) > 0 &&
    connection &&
    connection !== "claude" &&
    connection !== "codex"
      ? "Choose a ChatGPT or Claude Code project for idea subagents, or set Idea subagents to 0."
      : null);

  async function start() {
    if (invalid) {
      setError(invalid);
      return;
    }
    setBusy(true);
    setError("");
    try {
      const result = await discoveryClient.start(
        {
          ...definition,
          inputPaths: definition.inputPaths
            .map((p) => p.trim())
            .filter(Boolean),
        },
        session || null,
        operation,
        session ? null : projectRoot,
      );
      clearAutomationDraft(draftKey);
      onDirtyChange?.(false);
      if (mounted.current) onStarted(result);
    } catch (e) {
      if (mounted.current) setError(String(e));
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  if (preview)
    return (
      <section
        className="task-detail discovery-preview"
        aria-label="Review discovery automation"
      >
        <h2 ref={previewHeading} tabIndex={-1}>
          Review discovery automation
        </h2>
        <p className="whitespace-pre-wrap break-words">{definition.prompt}</p>
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2 text-ui-label">
          <dt>Project</dt>
          <dd className="break-words">
            {session
              ? (sessions.find((item) => item.id === session)?.workspaceName ??
                session)
              : projectRoot}
          </dd>
          <dt>Project selection</dt>
          <dd>
            {definition.mode === "supervised"
              ? "You choose the projects"
              : "Pipeline chooses the projects"}
          </dd>
          <dt>Plan</dt>
          <dd>
            {definition.candidateCount} candidates · {definition.shortlistCount}{" "}
            shortlisted · up to {definition.paperCount} papers
          </dd>
          <dt>Limits</dt>
          <dd>
            {definition.maxActions} actions · {definition.deadlineHours} hours ·{" "}
            {definition.maxApiCostCents == null
              ? "No additional API cap"
              : `$${(definition.maxApiCostCents / 100).toFixed(2)} API allowance`}
          </dd>
          <dt>Models</dt>
          <dd>
            Author: {definition.authorModel || "Project default"} · Reviewer:{" "}
            {definition.reviewerModel || "Project default"}
          </dd>
          <dt>Sources</dt>
          <dd className="whitespace-pre-wrap break-words">
            {definition.inputPaths.filter((path) => path.trim()).join("\n") ||
              "No selected files"}
            {definition.acquireLiterature ? " · Literature search enabled" : ""}
          </dd>
          <dt>Computation</dt>
          <dd>{definition.allowComputation ? "Allowed" : "Off"}</dd>
          <dt>Start</dt>
          <dd>Immediately after you choose Start</dd>
          <dt>Review design</dt>
          <dd>
            {profiles.find((item) => item.id === definition.reviewProfileId)
              ?.name ?? "Default review design"}
          </dd>
        </dl>
        <BudgetPreview definition={definition} />
        <p className="task-muted">
          Starting creates the automation and may begin model calls. Keep
          Pipeline open and the computer awake.
        </p>
        {error && (
          <p role="alert" className="task-error">
            {error}
          </p>
        )}
        <footer className="automation-builder-footer">
          <button
            className="ui-button"
            disabled={busy}
            onClick={() => {
              setPreview(false);
              setError("");
            }}
          >
            Back to configure
          </button>
          <button
            className="ui-button ui-button--primary"
            disabled={busy || Boolean(invalid)}
            onClick={() => void start()}
          >
            {busy ? "Starting…" : "Start research discovery"}
          </button>
        </footer>
      </section>
    );
  return (
    <form
      className="task-detail discovery-builder"
      aria-label="New research discovery automation"
      onChangeCapture={() => onDirtyChange?.(true)}
      onSubmit={(e) => {
        e.preventDefault();
        if (!invalid) {
          setError("");
          setPreview(true);
        }
      }}
    >
      <div className="task-section-heading">
        <h2>Discover and develop research</h2>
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
            label="Close research discovery builder"
            onClick={onClose}
          >
            <Icon name="close" />
          </IconButton>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 text-ui-meta text-ink-muted">
        <span>
          {recovered ? "Draft restored. " : ""}Draft saved on this device.
        </span>
        <button
          type="button"
          className="ui-button ui-button--sm"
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
      <p className="task-muted">
        Describe the research topic, methods, and constraints you want Pipeline
        to explore.
      </p>
      <fieldset disabled={busy} className="ds-layout">
        <div className="ds-brief">
          <label className="ds-field ds-prompt">
            Research topics and questions
            <textarea
              required
              maxLength={16000}
              rows={3}
              value={definition.prompt}
              placeholder="What would you like to investigate? Include any sources, methods, or constraints you have in mind."
              onChange={(e) => patch({ prompt: e.target.value })}
            />
          </label>
          <label className="ds-field">
            Project context
            <select
              value={session}
              onChange={(e) => {
                setSession(e.target.value);
                patch({ acquireLiterature: !e.target.value, inputPaths: [] });
              }}
            >
              <option value="">Create a project for this research</option>
              {sessions.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.title} · {s.workspaceName}
                </option>
              ))}
            </select>
          </label>
          {!session && (
            <div className="ds-field">
              <span>Project folder (required)</span>
              <button
                type="button"
                className="ui-button ui-button--sm"
                onClick={() => {
                  void open({ directory: true, multiple: false })
                    .then((selected) => {
                      if (typeof selected === "string") {
                        setProjectRoot(selected);
                        setOperation(crypto.randomUUID());
                      }
                    })
                    .catch((cause) => setError(String(cause)));
                }}
              >
                Choose project folder…
              </button>
              {projectRoot && (
                <span className="break-words">{displayPath(projectRoot)}</span>
              )}
            </div>
          )}
          <fieldset className="ds-selection">
            <legend>Who chooses the projects?</legend>
            <div className="ds-mode-grid">
              {(
                [
                  [
                    "supervised",
                    "I’ll choose",
                    "Pause at the shortlist for my selection.",
                  ],
                  [
                    "unsupervised",
                    "Let Pipeline choose",
                    "Continue from shortlist to papers automatically.",
                  ],
                ] as const
              ).map(([mode, title, note]) => (
                <label key={mode} className="ds-mode">
                  <input
                    type="radio"
                    name={modeGroup}
                    value={mode}
                    checked={definition.mode === mode}
                    onChange={() => patch({ mode })}
                  />
                  <span>
                    <strong>{title}</strong>
                    <small>{note}</small>
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
          <SetupOptions
            definition={definition}
            patch={patch}
            hasProject={Boolean(session)}
            profiles={profiles}
          />
        </div>
        <section className="ds-plan" aria-label="Portfolio plan">
          <header>
            <Icon name="grid" />
            <h3>Portfolio plan</h3>
          </header>
          <div className="ds-targets">
            <CountField
              label="Candidate projects"
              hint="Explore 50–100"
              min={50}
              max={100}
              value={definition.candidateCount}
              onChange={(candidateCount) => patch({ candidateCount })}
            />
            <CountField
              label="Shortlisted projects"
              hint="Keep 1–25 proposals"
              min={1}
              max={25}
              value={definition.shortlistCount}
              onChange={(shortlistCount) => patch({ shortlistCount })}
            />
            <CountField
              label="Papers requested"
              hint="Develop up to 9"
              min={1}
              max={9}
              value={definition.paperCount}
              onChange={(paperCount) => patch({ paperCount })}
            />
          </div>
          <p className="ds-plan-note">
            The final report ranks the drafts and lists unfinished work.
          </p>
          <BudgetPreview definition={definition} />
        </section>
      </fieldset>
      <footer className="automation-builder-footer">
        <div>
          {error && (
            <p className="task-error" role="alert">
              {error}
              <ReportIssueLink />
            </p>
          )}
          {invalid && (
            <p id={blockedId} className="task-muted">
              {invalid}
            </p>
          )}
          <p className="task-muted">
            {definition.mode === "supervised"
              ? "The automation pauses for your project selection, then continues through the papers."
              : "The automation makes research decisions without follow-up questions."}{" "}
            Keep Pipeline open and the computer awake. Pipeline may finish fewer
            papers than requested and will report missing evidence and
            unfinished work.
          </p>
        </div>
        <button
          className="ui-button ui-button--primary"
          disabled={busy || Boolean(invalid)}
          aria-describedby={invalid ? blockedId : undefined}
        >
          {busy ? "Preparing…" : "Preview automation →"}
        </button>
      </footer>
    </form>
  );
}
