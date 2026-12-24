import Figures, { figures } from "../project-surface/Figures";
import ScriptSuggestions from "./ScriptSuggestions";
import CommandReview, { rememberApproval } from "../CommandReview";
import { useEffect, useId, useRef, useState } from "react";
import ExecutionArguments from "./ExecutionArguments";
import ExecutionEvidence from "./ExecutionEvidence";
import { profileFor, scriptSetup } from "../../lib/analysisSetup";
import { confirmDialog } from "../DialogService";
import { projectClient } from "../../lib/projectClient";
import { taskClient } from "../../lib/taskClient";
import { executionClient } from "../../lib/workbench/executionClient";
import { parseArgvText } from "../../lib/argvText";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { operation } from "./useResearchPanelController";
import { plainLabel } from "./format";
import { Button, Notice, Select, TextField } from "../../ui";
import { relativeTime } from "../../lib/time";
import RunOutput from "./RunOutput";
import ToolchainPicker from "./ToolchainPicker";
import {
  ADAPTER_HELP,
  ADAPTER_OPTIONS,
  adapterTemplate,
  guessPlatform,
  isUntouchedTemplate,
  STATA_CLEANUP_NOTICE,
  stataUsesLauncher,
} from "../../lib/workbench/toolchains";
import type { useResearchPanelController } from "./useResearchPanelController";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../lib/workbench/executionTypes";

type Panel = ReturnType<typeof useResearchPanelController>;
type Props = Pick<
  Panel,
  | "busy"
  | "act"
  | "workspace"
  | "profileName"
  | "setProfileName"
  | "adapter"
  | "setAdapter"
  | "argv"
  | "setArgv"
  | "inputs"
  | "setInputs"
  | "outputs"
  | "setOutputs"
  | "profiles"
  | "hostPreview"
  | "setHostPreview"
  | "executions"
> & {
  workspaceId: string;
  snapshot: ConversationSnapshot | null;
  resultsView: "all" | "runs" | "profiles";
  initialScript?: { path: string; request: number };
  executionTargetId?: string;
  /** Changes with each request to open the target, even for the same run. */
  executionTargetRequest?: number;
  onExecutionStarted?: (run: ResearchExecution) => void;
  onError: (message: string) => void;
};

/** The backend's limit on one run, in seconds. */
const TIMEOUT_MAX = 7_200;
const TIMEOUT_DEFAULT = 300;

const adapterLabel = (adapter: string) =>
  ADAPTER_OPTIONS.find((option) => option.value === adapter)?.label ?? adapter;

function lines(value: string) {
  return value
    .split("\n")
    .map((item) => item.trim())
    .filter(Boolean);
}

export default function ResultsTab({
  busy,
  act,
  workspace,
  profileName,
  setProfileName,
  adapter,
  setAdapter,
  argv,
  setArgv,
  inputs,
  setInputs,
  outputs,
  setOutputs,
  profiles,
  hostPreview,
  setHostPreview,
  executions,
  workspaceId,
  snapshot,
  resultsView,
  onError,
  initialScript,
  executionTargetId,
  executionTargetRequest,
  onExecutionStarted,
}: Props) {
  const [timeout, setTimeoutText] = useState(String(TIMEOUT_DEFAULT));
  const presetLabel = useId();
  const [editing, setEditing] = useState<ExecutionProfile | null>(null);
  const shownProfiles = initialScript
    ? profiles.filter(
        (profile) =>
          profile.entrypoint === initialScript.path ||
          profile.name === initialScript.path ||
          profile.inputs.includes(initialScript.path),
      )
    : profiles;
  const newSetup = () => {
    setEditing(null);
    if (!initialScript) return;
    const setup = scriptSetup(initialScript.path, guessPlatform());
    setProfileName(initialScript.path);
    setAdapter(setup.adapter);
    setArgv(JSON.stringify(setup.argv));
    setInputs(initialScript.path);
    setOutputs(setup.outputs.join("\n"));
    setTimeoutText(String(TIMEOUT_DEFAULT));
  };
  useEffect(() => {
    if (!initialScript) return;
    newSetup();
    setHostPreview(null);
  }, [initialScript]);
  const editProfile = (profile: ExecutionProfile) => {
    setEditing(profile);
    setProfileName(profile.name);
    setAdapter(profile.adapter);
    setArgv(JSON.stringify(profile.argv));
    setInputs(profile.inputs.join("\n"));
    setOutputs(profile.outputs.join("\n"));
    setTimeoutText(String(profile.timeoutSeconds));
  };
  // A script that is already set up opens with its setup, once the saved ones
  // have been read. Saving a second one would leave two that both run it.
  const opened = useRef<typeof initialScript>(undefined);
  useEffect(() => {
    if (!initialScript || opened.current === initialScript) return;
    const saved = profileFor(profiles, initialScript.path);
    if (!saved) return;
    opened.current = initialScript;
    editProfile(saved);
  }, [initialScript, profiles]);
  const remove = async (profile: ExecutionProfile) => {
    // An automation keeps the setup's ID in its steps or in what starts it.
    const using = await taskClient.schedules().then(
      (all) =>
        all
          .filter((item) =>
            JSON.stringify(item).includes(JSON.stringify(profile.id)),
          )
          .map((item) => `“${item.name}”`),
      () => null,
    );
    const effect =
      using === null
        ? " An automation that uses it will need another command."
        : using.length === 0
          ? ""
          : using.length === 1
            ? ` The automation ${using[0]} uses it and will need another command.`
            : ` These automations use it and will need another command: ${using.join(", ")}.`;
    const confirmed = await confirmDialog(`Its past runs are kept.${effect}`, {
      title: `Delete ${profile.name}?`,
      confirmLabel: "Delete",
      destructive: true,
    });
    if (!confirmed) return;
    await act(async () => {
      await executionClient.deleteExecutionProfile({
        workspaceId,
        profileId: profile.id,
        operationId: operation("profile-delete"),
      });
      if (editing?.id === profile.id) newSetup();
      if (hostPreview?.preview.profileId === profile.id) setHostPreview(null);
    });
  };
  const reviewedProfile = hostPreview
    ? profiles.find((p) => p.id === hostPreview.preview.profileId)
    : undefined;
  const [openRuns, setOpenRuns] = useState<ReadonlySet<string>>(new Set());
  // The `open` prop opens the target when it first renders. A repeat request
  // for the same run leaves that prop unchanged, so it opens the row here.
  const runRows = useRef(new Map<string, HTMLDetailsElement>());
  useEffect(() => {
    if (!executionTargetId) return;
    const row = runRows.current.get(executionTargetId);
    if (!row) return;
    row.open = true;
    row.scrollIntoView?.({ block: "nearest" });
  }, [executionTargetId, executionTargetRequest]);
  const toggleRun = (id: string, open: boolean) =>
    setOpenRuns((old) => {
      const next = new Set(old);
      if (open) next.add(id);
      else next.delete(id);
      return next;
    });
  return (
    <div className="space-y-4">
      <section hidden={resultsView === "runs"} className="space-y-2">
        <h3 className="ui-section-label">
          {editing ? `Edit ${editing.name}` : "New command"}
        </h3>
        <TextField
          label="Profile name"
          value={profileName}
          onChange={(event) => setProfileName(event.target.value)}
        />
        <Select
          label="Run with"
          className="w-full"
          value={adapter}
          onChange={(next) => {
            // Replace only unedited templates; typed arguments stay.
            const template = adapterTemplate(next, guessPlatform());
            if (isUntouchedTemplate(argv, adapter, "argv"))
              setArgv(JSON.stringify(template.argv));
            if (
              !outputs.trim() ||
              isUntouchedTemplate(outputs, adapter, "outputs")
            )
              setOutputs(template.outputs.join("\n"));
            setAdapter(next);
          }}
          options={ADAPTER_OPTIONS}
        />
        <p className="text-ui-meta text-ink-muted">{ADAPTER_HELP[adapter]}</p>
        {adapter === "quarto" && initialScript && !editing && (
          <div className="ui-field">
            <span id={presetLabel} className="ui-field-label">
              Render preset
            </span>
            <Select
              labelledBy={presetLabel}
              className="w-full"
              value=""
              placeholder="Choose a preset…"
              options={[
                { value: "project", label: "Use document or project format" },
                ...["html", "pdf", "docx", "pptx", "revealjs"].map((f) => ({
                  value: f,
                  label:
                    f === "revealjs" ? "Reveal.js slides" : f.toUpperCase(),
                })),
              ]}
              onChange={(format) => {
                const path = initialScript.path;
                const base = path.replace(/\.[^.]+$/, "");
                setArgv(
                  JSON.stringify([
                    "quarto",
                    "render",
                    path,
                    ...(format === "project" ? [] : ["--to", format]),
                  ]),
                );
                setOutputs(
                  format === "project"
                    ? ""
                    : base + "." + (format === "revealjs" ? "html" : format),
                );
              }}
            />
          </div>
        )}
        <ExecutionArguments value={argv} onChange={setArgv} />
        <ToolchainPicker
          workspaceId={workspaceId}
          adapter={adapter}
          argv={argv}
          setArgv={setArgv}
          disabled={busy}
          onError={onError}
        />
        <TextField
          multiline
          label="Input paths"
          value={inputs}
          onChange={(event) => setInputs(event.target.value)}
          rows={2}
          spellCheck={false}
          placeholder="Input paths, one relative path per line"
        />
        {initialScript && (
          <ScriptSuggestions
            key={initialScript.request}
            workspaceId={workspaceId}
            path={initialScript.path}
            outputs={lines(outputs)}
            onAdd={(file) => setOutputs([...lines(outputs), file].join("\n"))}
            onAlias={
              adapter === "stata"
                ? () =>
                    setArgv(
                      JSON.stringify([
                        "/bin/zsh",
                        "-lic",
                        // Stata needs quotes of its own around a space.
                        /\s/.test(initialScript.path)
                          ? `stata -q -b do '"${initialScript.path}"'`
                          : `stata -q -b do "${initialScript.path}"`,
                      ]),
                    )
                : undefined
            }
          />
        )}
        <TextField
          multiline
          label="Expected output paths"
          value={outputs}
          onChange={(event) => setOutputs(event.target.value)}
          rows={2}
          spellCheck={false}
          placeholder="Expected output paths, one per line"
        />
        <TextField
          label="Time limit (seconds)"
          type="number"
          min={1}
          max={TIMEOUT_MAX}
          step={1}
          value={timeout}
          onChange={(event) => setTimeoutText(event.target.value)}
          help={
            <>
              Pipeline stops the command when this runs out. The default is{" "}
              {TIMEOUT_DEFAULT} seconds; the longest allowed is{" "}
              {TIMEOUT_MAX.toLocaleString()} seconds, or two hours.
              {editing && " Saving a change clears the last test result."}
            </>
          }
        />
        <Button
          disabled={busy || !workspace?.root}
          onClick={() =>
            void act(async () => {
              const seconds = Number(timeout);
              if (
                !Number.isInteger(seconds) ||
                seconds < 1 ||
                seconds > TIMEOUT_MAX
              )
                throw new Error(
                  `Enter a time limit from 1 to ${TIMEOUT_MAX.toLocaleString()} seconds.`,
                );
              const parsed = parseArgvText(argv);
              const saved = await executionClient.saveExecutionProfile({
                profileId: editing?.id ?? null,
                workspaceId,
                name: profileName,
                adapter,
                argv: parsed,
                cwd: editing?.cwd ?? workspace!.root!,
                environment: editing?.environment ?? {},
                inputs: lines(inputs),
                timeoutSeconds: seconds,
                outputs: lines(outputs),
                expectedRevision: editing?.revision ?? null,
                operationId: operation("profile"),
              });
              opened.current = initialScript;
              setEditing(initialScript ? saved : null);
            })
          }
        >
          {editing ? "Save changes" : "Save profile"}
        </Button>
        {editing && (
          <Button className="ml-2" onClick={newSetup}>
            {initialScript ? "New command" : "Cancel"}
          </Button>
        )}
        {!workspace?.root && (
          <Notice tone="warning">
            Attach a project folder before setting up commands.
          </Notice>
        )}
      </section>
      <section hidden={resultsView === "runs"}>
        <h3 className="ui-section-label">Profiles</h3>
        <div className="mt-2 space-y-2">
          {shownProfiles.map((profile) => (
            <div
              key={profile.id}
              className="rounded border border-line bg-surface p-3"
            >
              <div className="font-medium">{profile.name}</div>
              <pre className="mt-1 overflow-auto whitespace-pre-wrap text-ui-meta text-ink-muted">
                {JSON.stringify(profile.argv)}
              </pre>
              <p className="mt-1 text-ui-meta text-ink-muted">
                Time limit: {profile.timeoutSeconds} seconds
              </p>
              <div className="mt-2 flex items-center gap-2">
                <span
                  className={`text-ui-meta ${profile.testStatus === "passed" ? "text-success" : "text-ink-muted"}`}
                >
                  {plainLabel(profile.testStatus ?? "untested")}
                </span>
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() =>
                    void act(async () => {
                      setHostPreview({
                        preview: await projectClient.previewExecution(
                          profile.id,
                        ),
                        testOnly: true,
                      });
                    })
                  }
                >
                  Test
                </Button>
                <Button
                  size="sm"
                  disabled={busy || profile.testStatus !== "passed"}
                  onClick={() =>
                    void act(async () => {
                      setHostPreview({
                        preview: await projectClient.previewExecution(
                          profile.id,
                        ),
                        testOnly: false,
                      });
                    })
                  }
                >
                  Run
                </Button>
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() => editProfile(profile)}
                >
                  Edit
                </Button>
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() => void remove(profile)}
                >
                  Delete
                </Button>
              </div>
            </div>
          ))}
        </div>
      </section>
      {hostPreview && (
        <section className="space-y-3 border-t border-line py-4">
          <h3 className="text-xs font-semibold">
            Review command before running
          </h3>
          <CommandReview
            target={`${hostPreview.testOnly ? "Test" : "Run"} · ${reviewedProfile?.name || hostPreview.preview.profileId}`}
            preview={hostPreview.preview}
            timeout={reviewedProfile?.timeoutSeconds}
          />
          <Button
            variant="primary"
            disabled={busy}
            onClick={() =>
              void act(async () => {
                const pending = hostPreview;
                rememberApproval(
                  await projectClient.authorizeExecution(
                    pending.preview.profileId,
                    pending.preview.fingerprint,
                  ),
                );
                setHostPreview(null);
                const started = await executionClient.runExecution({
                  profileId: pending.preview.profileId,
                  sessionId: snapshot?.session.id ?? null,
                  testOnly: pending.testOnly,
                  operationId: operation("authorized-host-run"),
                });
                onExecutionStarted?.(started);
              })
            }
          >
            Authorize this command and {hostPreview.testOnly ? "test" : "run"}
          </Button>
          <Button className="ml-2" onClick={() => setHostPreview(null)}>
            Cancel
          </Button>
        </section>
      )}
      <section hidden={resultsView === "profiles"}>
        <h3 className="ui-section-label">Run history</h3>
        <div className="mt-2 space-y-2">
          {executions.map((run) => (
            <details
              key={run.id}
              ref={(row) => {
                if (row) runRows.current.set(run.id, row);
                else runRows.current.delete(run.id);
              }}
              open={executionTargetId === run.id || undefined}
              className="rounded border border-line bg-surface p-3"
              onToggle={(event) => toggleRun(run.id, event.currentTarget.open)}
            >
              <summary className="cursor-pointer text-ui-label">
                <span
                  className={
                    run.outcome === "completed"
                      ? "text-success"
                      : run.outcome === "running"
                        ? "text-running"
                        : run.outcome === "queued"
                          ? "text-ink-muted"
                          : "text-danger"
                  }
                >
                  {plainLabel(run.outcome)}
                </span>{" "}
                · {adapterLabel(run.adapter)}
                {relativeTime(run.endedAt ?? run.startedAt ?? run.createdAt) &&
                  ` · ${relativeTime(run.endedAt ?? run.startedAt ?? run.createdAt)}`}
              </summary>
              <div className="mt-2 space-y-2 text-ui-meta">
                <pre className="overflow-auto whitespace-pre-wrap">
                  {JSON.stringify(run.command)}
                </pre>
                <p>
                  {run.inputManifest.snapshotConsistency ===
                  "captured_inputs_verified"
                    ? "Listed inputs checked · Uses your computer’s permissions"
                    : `Inputs captured: ${plainLabel(run.snapshotConsistency ?? "uncertain").toLowerCase()}`}
                  {run.exitStatus != null && ` · Exit code ${run.exitStatus}`}
                </p>
                {["queued", "running"].includes(run.outcome) && (
                  <Button
                    size="sm"
                    onClick={() =>
                      void executionClient
                        .cancelExecution(run.id)
                        .catch((error) => onError(workbenchErrorMessage(error)))
                    }
                  >
                    Stop run
                  </Button>
                )}
                {run.adapter === "stata" && stataUsesLauncher(run.command) && (
                  <p>
                    Stopping gives the Stata launcher up to 30 seconds to exit
                    on its own before it is forced to stop.
                  </p>
                )}
                {run.validation.stataCleanupRequired === true && (
                  <Notice tone="error" role="alert">
                    {STATA_CLEANUP_NOTICE}
                  </Notice>
                )}
                {openRuns.has(run.id) && (
                  <>
                    <Figures
                      items={figures(workspaceId, run)}
                      history={executions
                        .filter(
                          (older) =>
                            older.profileId &&
                            older.profileId === run.profileId &&
                            older.id !== run.id,
                        )
                        .flatMap((older) => figures(workspaceId, older))}
                    />
                    <RunOutput workspaceId={workspaceId} run={run} />
                    <ExecutionEvidence workspaceId={workspaceId} run={run} />
                  </>
                )}
                <details>
                  <summary className="cursor-pointer">Run details</summary>
                  <pre className="overflow-auto whitespace-pre-wrap">
                    {JSON.stringify(run.validation, null, 2)}
                  </pre>
                </details>
              </div>
            </details>
          ))}
        </div>
        <p className="mt-2 text-ui-meta text-ink-muted">
          These checks compare exported numbers. Assess identification, causal
          interpretation, and model validity separately.
        </p>
      </section>
    </div>
  );
}
