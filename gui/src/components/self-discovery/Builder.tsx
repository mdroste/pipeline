/** Discovery setup in the shared builder shell: Where, What (topic, who
 * chooses, how many ideas and papers, and the settings most runs leave alone)
 * and Limits, then the setup check, which starts the discovery. */
import useAction from "../../hooks/useAction";
import {
  automationDraftKey,
  readAutomationDraft,
  clearAutomationDraft,
  useAutomationDraft,
} from "../../lib/automationDraft";
import { displayPath } from "../../lib/displayPath";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useId, useRef, useState } from "react";
import Button from "../../ui/Button";
import Radio from "../../ui/Radio";
import TextField from "../../ui/TextField";
import CountField from "../tasks/CountField";
import { workflowProfileClient } from "../../lib/workflowProfileClient";
import { taskClient } from "../../lib/taskClient";
import { type SessionChoice } from "../../lib/taskTypes";
import {
  discoveryClient,
  discoveryProblem,
  discoveryTitle,
  newDiscovery,
  type DiscoveryMode,
  type DiscoveryDefinition,
  type DiscoveryRun,
} from "../../lib/discoveryClient";
import BudgetPreview, { ActionLimitWarning } from "./BudgetPreview";
import { limitFacts } from "../tasks/limits";
import SelectField from "../tasks/SelectField";
import SetupOptions, { ResourceLimits } from "./SetupOptions";
import {
  BuilderBlocked,
  BuilderError,
  BuilderFooter,
  BuilderHeading,
  BuilderSection,
  DraftStatus,
  PICKER_LABEL,
  revealField,
  ReviewFacts,
  ReviewScreen,
} from "../tasks/BuilderShell";
import "./setup.css";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** Each part of setup that can block it, by the id of its control. */
const FIELDS = {
  folder: "discovery-folder",
  prompt: "automation-prompt",
  candidateCount: "discovery-candidates",
  shortlistCount: "discovery-shortlist",
  paperCount: "discovery-papers",
  ideaAgents: "discovery-idea-assistants",
};

export default function Builder({
  initialMode,
  initialSessionId,
  onChooseType,
  onDirtyChange,
  onStarted,
  onClose,
  background = null,
  onBackgroundSetup,
}: {
  initialMode: DiscoveryMode;
  initialSessionId?: string | null;
  onChooseType?: (edited: boolean) => void;
  onDirtyChange?: (dirty: boolean) => void;
  onStarted: (run: DiscoveryRun) => void;
  onClose: () => void;
  /** Whether Pipeline keeps running with its window closed, for the check. */
  background?: boolean | null;
  onBackgroundSetup?: () => void;
}) {
  const draftKey = automationDraftKey("discovery");
  const [recovered] = useState(() =>
    readAutomationDraft<{
      definition: DiscoveryDefinition;
      session: string;
      projectRoot: string | null;
      operation: string;
      edited?: boolean;
    }>(
      draftKey,
      (value) =>
        value.definition?.schemaVersion === 1 &&
        typeof value.definition.prompt === "string" &&
        typeof value.session === "string" &&
        typeof value.operation === "string",
      // An earlier version saved the defaults on open: that is no draft.
      (value) =>
        !value.edited &&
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
  const { busy, error, setError, run } = useAction();
  const draftError = useAutomationDraft(
    draftKey,
    { definition, session, projectRoot, operation, edited },
    edited,
  );
  const mounted = useRef(true);
  const form = useRef<HTMLFormElement>(null);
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
  /** Whether "Check setup" was pressed, after which setup says what it needs. */
  const [attempted, setAttempted] = useState(false);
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
  }, [setError]);
  function patch(update: Partial<DiscoveryDefinition>) {
    setEdited(true);
    setDefinition((d) => ({ ...d, ...update }));
    setOperation(crypto.randomUUID());
  }
  const connection = sessions.find(
    (choice) => choice.id === session,
  )?.connectionId;
  const problem = discoveryProblem(definition);
  const blocked =
    !session && !projectRoot
      ? {
          field: FIELDS.folder,
          message: "Choose a folder for the new project.",
        }
      : problem
        ? { field: FIELDS[problem.field], message: problem.message }
        : (definition.ideaAgents ?? 0) > 0 &&
            connection &&
            connection !== "claude" &&
            connection !== "codex"
          ? {
              field: FIELDS.ideaAgents,
              message:
                "Choose a ChatGPT or Claude Code project for idea assistants, or set Idea assistants to 0.",
            }
          : null;
  const needed = attempted ? blocked : null;
  /** What a control takes while setup waits for it. */
  const field = (key: keyof typeof FIELDS) => ({
    id: FIELDS[key],
    "aria-invalid": needed?.field === FIELDS[key] || undefined,
    "aria-describedby": needed?.field === FIELDS[key] ? blockedId : undefined,
  });

  function check() {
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
    setError("");
    setPreview(true);
  }
  async function start() {
    if (blocked) {
      setError(blocked.message);
      return;
    }
    await run(async () => {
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
    });
  }
  const project = session
    ? (sessions.find((item) => item.id === session)?.workspaceName ?? session)
    : projectRoot;
  if (preview)
    return (
      <ReviewScreen
        type="Discovery"
        name={discoveryTitle(definition.prompt)}
        headingRef={previewHeading}
        error={error}
        busy={busy}
        startDisabled={Boolean(blocked)}
        background={background}
        onBackgroundSetup={onBackgroundSetup}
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
              "Idea selection",
              definition.mode === "supervised"
                ? "You choose the ideas"
                : "Pipeline chooses the ideas",
            ],
            [
              "Plan",
              `${definition.candidateCount} ideas · ${definition.shortlistCount} shortlisted · up to ${definition.paperCount} papers`,
            ],
            ...limitFacts({
              ...definition,
              actionTimeoutSeconds:
                definition.actionTimeoutSeconds ===
                newDiscovery().actionTimeoutSeconds
                  ? undefined
                  : definition.actionTimeoutSeconds,
            }),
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
      ref={form}
      className="discovery-builder automation-shell"
      noValidate
      aria-label="New discovery"
      onChangeCapture={() => setEdited(true)}
      onSubmit={(e) => {
        e.preventDefault();
        check();
      }}
    >
      <BuilderHeading
        title="Discover research ideas"
        headingRef={heading}
        dirty={dirty}
        edited={edited}
        onChangeType={onChooseType}
      />
      <DraftStatus
        shown={edited}
        recovered={Boolean(recovered)}
        written={
          Boolean(definition.prompt.trim()) ||
          definition.rankingPriorities !== newDiscovery().rankingPriorities
        }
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
            <div className="ui-field">
              <span className="ui-field-label">Project folder (required)</span>
              <div className="ui-actions">
                <Button
                  id={FIELDS.folder}
                  aria-describedby={
                    needed?.field === FIELDS.folder ? blockedId : undefined
                  }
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
          <TextField
            multiline
            {...field("prompt")}
            label="Research topics and questions"
            maxLength={16000}
            rows={3}
            value={definition.prompt}
            placeholder="What would you like to investigate? Include any sources, methods, or constraints you have in mind."
            onChange={(e) => patch({ prompt: e.target.value })}
          />
          <fieldset>
            <legend className="ui-field-label mb-2">
              Who chooses the ideas?
            </legend>
            <div className="automation-step-row">
              <Radio<DiscoveryMode>
                name={modeGroup}
                value="supervised"
                checked={definition.mode === "supervised"}
                onChange={(mode) => patch({ mode })}
                label="I’ll choose"
                description="Pause at the shortlist for my selection."
              />
              <Radio<DiscoveryMode>
                name={modeGroup}
                value="unsupervised"
                checked={definition.mode === "unsupervised"}
                onChange={(mode) => patch({ mode })}
                label="Let Pipeline choose"
                description="Continue from shortlist to papers automatically."
              />
            </div>
          </fieldset>
          <div className="automation-step-row">
            <CountField
              {...field("candidateCount")}
              label="Candidate ideas"
              min={50}
              max={100}
              value={definition.candidateCount}
              onChange={(candidateCount) => patch({ candidateCount })}
            />
            <CountField
              {...field("shortlistCount")}
              label="Shortlisted ideas"
              min={1}
              max={25}
              value={definition.shortlistCount}
              onChange={(shortlistCount) => patch({ shortlistCount })}
            />
            <CountField
              {...field("paperCount")}
              label="Papers requested"
              min={1}
              max={9}
              value={definition.paperCount}
              onChange={(paperCount) => patch({ paperCount })}
            />
          </div>
          <SetupOptions
            definition={definition}
            patch={patch}
            hasProject={Boolean(session)}
            profiles={profiles}
          />
        </BuilderSection>
        <BuilderSection title="Limits">
          <ResourceLimits definition={definition} patch={patch} />
          <ActionLimitWarning definition={definition} />
        </BuilderSection>
      </fieldset>
      <BuilderFooter busy={busy} describedBy={needed ? blockedId : undefined}>
        <BuilderError title="Couldn’t start the discovery." error={error} />
        {needed && (
          <BuilderBlocked id={blockedId}>{needed.message}</BuilderBlocked>
        )}
      </BuilderFooter>
    </form>
  );
}
