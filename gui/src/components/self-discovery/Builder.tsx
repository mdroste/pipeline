import {
  automationDraftKey,
  readAutomationDraft,
  clearAutomationDraft,
  useAutomationDraft,
} from "../../lib/automationDraft";
/** Discovery setup in the shared builder shell: Where, What (topic, who
 * chooses, the portfolio plan and optional settings), When, Limits, then the
 * review screen, which starts the discovery. */
import { displayPath } from "../../lib/displayPath";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useId, useRef, useState } from "react";
import Button from "../../ui/Button";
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
import SelectField from "../tasks/SelectField";
import SetupOptions, { CountField, ResourceLimits } from "./SetupOptions";
import {
  BuilderError,
  BuilderFooter,
  BuilderHeading,
  BuilderSection,
  DraftStatus,
  PICKER_LABEL,
  ReviewFacts,
  ReviewScreen,
  STARTS_ON_START,
} from "../tasks/BuilderShell";
import "./setup.css";
import { workbenchErrorMessage } from "../../lib/workbenchError";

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
      // An earlier version saved the defaults on open: that is no draft.
      (value) =>
        !value.projectRoot &&
        JSON.stringify({ ...value.definition, acquireLiterature: false }) ===
          JSON.stringify({
            ...newDiscovery(value.definition.mode),
            acquireLiterature: false,
          }),
    ),
  );
  // Nothing is saved until the first edit; a reopened draft keeps saving.
  const [edited, setEdited] = useState(Boolean(recovered));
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
  const draftError = useAutomationDraft(
    draftKey,
    { definition, session, projectRoot, operation },
    edited,
  );
  const mounted = useRef(true);
  const heading = useRef<HTMLHeadingElement>(null);
  const previewHeading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    const target = preview ? previewHeading : heading;
    target.current?.focus({ preventScroll: true });
    target.current?.scrollIntoView?.({ block: "nearest" });
  }, [preview]);
  // A saved draft survives leaving. Only an unsaved draft or a start in
  // flight would be lost.
  const dirty = Boolean(draftError) || busy;
  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);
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
        if (live) setError(workbenchErrorMessage(e));
      });
    return () => {
      live = false;
      mounted.current = false;
    };
  }, []);
  function patch(update: Partial<DiscoveryDefinition>) {
    setEdited(true);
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
      if (mounted.current) setError(workbenchErrorMessage(e));
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  const project = session
    ? (sessions.find((item) => item.id === session)?.workspaceName ?? session)
    : projectRoot;
  if (preview)
    return (
      <ReviewScreen
        type="Discovery"
        headingRef={previewHeading}
        error={error}
        busy={busy}
        startDisabled={Boolean(invalid)}
        note="Starting creates the automation and may begin model calls. Keep Pipeline open and the computer awake."
        onEdit={() => {
          setPreview(false);
          setError("");
        }}
        onStart={() => void start()}
      >
        <p className="whitespace-pre-wrap break-words">{definition.prompt}</p>
        <ReviewFacts
          rows={[
            ["Runs in", project],
            [
              "Project selection",
              definition.mode === "supervised"
                ? "You choose the projects"
                : "Pipeline chooses the projects",
            ],
            [
              "Plan",
              `${definition.candidateCount} candidates · ${definition.shortlistCount} shortlisted · up to ${definition.paperCount} papers`,
            ],
            ["Starts", "When you choose Start automation"],
            [
              "Limits",
              `${definition.maxActions} actions · ${definition.deadlineHours} hours · ${
                definition.maxApiCostCents == null
                  ? "No additional API cap"
                  : `$${(definition.maxApiCostCents / 100).toFixed(2)} API allowance`
              }`,
            ],
            [
              "Models",
              `Author: ${definition.authorModel || "Project default"} · Reviewer: ${
                definition.reviewerModel || "Project default"
              }`,
            ],
            [
              "Sources",
              <span className="whitespace-pre-wrap" key="sources">
                {definition.inputPaths
                  .filter((path) => path.trim())
                  .join("\n") || "No selected files"}
                {definition.acquireLiterature
                  ? " · Literature search enabled"
                  : ""}
              </span>,
            ],
            ["Computation", definition.allowComputation ? "Allowed" : "Off"],
            [
              "Workflow",
              profiles.find((item) => item.id === definition.reviewProfileId)
                ?.name ?? "Built-in reviewers only",
            ],
            [
              "Results",
              "Ranked paper drafts, their reviews, and a portfolio report",
            ],
          ]}
        />
        <BudgetPreview definition={definition} />
      </ReviewScreen>
    );
  return (
    <form
      className="discovery-builder automation-shell"
      aria-label="New discovery"
      onChangeCapture={() => setEdited(true)}
      onSubmit={(e) => {
        e.preventDefault();
        if (!invalid) {
          setError("");
          setPreview(true);
        }
      }}
    >
      <BuilderHeading
        title="Discover research projects"
        headingRef={heading}
        onChangeType={onChooseType}
      />
      <DraftStatus
        shown={edited}
        recovered={Boolean(recovered)}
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
            value={session}
            onChange={(id) => {
              setSession(id);
              patch({ acquireLiterature: !id, inputPaths: [] });
            }}
            options={[
              { value: "", label: "Create a project for this research" },
              ...sessions.map((s) => ({
                value: s.id,
                label: `${s.title} · ${s.workspaceName}`,
              })),
            ]}
          />
          {!session && (
            <div className="task-field">
              <span>Project folder (required)</span>
              <div className="task-actions">
                <Button
                  size="sm"
                  onClick={() => {
                    void open({ directory: true, multiple: false })
                      .then((selected) => {
                        if (typeof selected === "string") {
                          setEdited(true);
                          setProjectRoot(selected);
                          setOperation(crypto.randomUUID());
                        }
                      })
                      .catch((cause) => setError(workbenchErrorMessage(cause)));
                  }}
                >
                  Choose project folder…
                </Button>
                {projectRoot && (
                  <span className="break-words">
                    {displayPath(projectRoot)}
                  </span>
                )}
              </div>
            </div>
          )}
        </BuilderSection>
        <BuilderSection title="What">
          <label className="task-field">
            Research topics and questions
            <textarea
              className="ui-input"
              required
              maxLength={16000}
              rows={3}
              value={definition.prompt}
              placeholder="What would you like to investigate? Include any sources, methods, or constraints you have in mind."
              onChange={(e) => patch({ prompt: e.target.value })}
            />
          </label>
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
          <section className="ds-plan" aria-label="Portfolio plan">
            <h4>Portfolio plan</h4>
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
            <p className="task-muted">
              The final report ranks the drafts and lists unfinished work.
            </p>
          </section>
          <SetupOptions
            definition={definition}
            patch={patch}
            hasProject={Boolean(session)}
            profiles={profiles}
          />
        </BuilderSection>
        <BuilderSection title="When">
          <p className="task-muted">{STARTS_ON_START}</p>
        </BuilderSection>
        <BuilderSection title="Limits">
          <ResourceLimits definition={definition} patch={patch} />
          <BudgetPreview definition={definition} />
        </BuilderSection>
      </fieldset>
      <BuilderFooter
        busy={busy}
        disabled={Boolean(invalid)}
        describedBy={invalid ? blockedId : undefined}
      >
        <BuilderError title="Couldn't start the discovery." error={error} />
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
          papers than requested and will report missing evidence and unfinished
          work.
        </p>
      </BuilderFooter>
    </form>
  );
}
