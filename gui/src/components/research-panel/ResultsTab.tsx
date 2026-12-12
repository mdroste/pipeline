import Figures, { figures } from "../project-surface/Figures";
import ScriptSuggestions from "./ScriptSuggestions";
import CommandReview, { rememberApproval } from "../CommandReview";
import { useEffect, useRef, useState } from "react";
import ExecutionArguments from "./ExecutionArguments";
import ExecutionEvidence from "./ExecutionEvidence";
import { scriptSetup } from "../../lib/analysisSetup";
import { projectClient } from "../../lib/projectClient";
import { executionClient } from "../../lib/workbench/executionClient";
import { parseArgvText } from "../../lib/argvText";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { operation } from "./useResearchPanelController";
import { compactHash, plainLabel } from "./format";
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
  const [editing, setEditing] = useState<ExecutionProfile | null>(null);
  const shownProfiles = initialScript
    ? profiles.filter(
        (profile) =>
          profile.entrypoint === initialScript.path ||
          profile.name === initialScript.path ||
          profile.inputs.includes(initialScript.path),
      )
    : profiles;
  useEffect(() => {
    if (!initialScript) return;
    const setup = scriptSetup(initialScript.path, guessPlatform());
    setEditing(null);
    setProfileName(initialScript.path);
    setAdapter(setup.adapter);
    setArgv(JSON.stringify(setup.argv));
    setInputs(initialScript.path);
    setOutputs(setup.outputs.join("\n"));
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
        <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
          {editing ? `Edit ${editing.name}` : "New execution profile"}
        </h3>
        <input
          aria-label="Profile name"
          value={profileName}
          onChange={(event) => setProfileName(event.target.value)}
          className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
        />
        <select
          value={adapter}
          aria-label="Execution adapter"
          onChange={(event) => {
            const next = event.target.value as ExecutionProfile["adapter"];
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
          className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
        >
          {ADAPTER_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
        <p className="text-ui-meta text-gray-500">{ADAPTER_HELP[adapter]}</p>
        {adapter === "quarto" && initialScript && !editing && (
          <label className="block text-ui-label">
            Render preset
            <select
              className="ui-input w-full"
              aria-label="Render preset"
              value=""
              onChange={(e) => {
                const format = e.target.value;
                if (!format) return;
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
            >
              <option value="">Choose a preset…</option>
              <option value="project">Use document or project format</option>
              {["html", "pdf", "docx", "pptx", "revealjs"].map((f) => (
                <option key={f} value={f}>
                  {f === "revealjs" ? "Reveal.js slides" : f.toUpperCase()}
                </option>
              ))}
            </select>
          </label>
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
        <textarea
          aria-label="Input paths"
          value={inputs}
          onChange={(event) => setInputs(event.target.value)}
          rows={2}
          placeholder="Input paths, one relative path per line"
          className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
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
                        'stata -q -b do "' + initialScript.path + '"',
                      ]),
                    )
                : undefined
            }
          />
        )}
        <textarea
          aria-label="Expected output paths"
          value={outputs}
          onChange={(event) => setOutputs(event.target.value)}
          rows={2}
          placeholder="Expected output paths, one per line"
          className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
        />
        <label className="block text-ui-label">
          Time limit (seconds)
          <input
            type="number"
            min={1}
            max={TIMEOUT_MAX}
            step={1}
            value={timeout}
            onChange={(event) => setTimeoutText(event.target.value)}
            className="mt-1 block w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
          />
        </label>
        <p className="text-ui-meta text-gray-500">
          Pipeline stops the command when this runs out. The default is{" "}
          {TIMEOUT_DEFAULT} seconds; the longest allowed is{" "}
          {TIMEOUT_MAX.toLocaleString()} seconds, or two hours.
          {editing && " Saving a change clears the last test result."}
        </p>
        <button
          type="button"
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
              await executionClient.saveExecutionProfile({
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
              setEditing(null);
            })
          }
          className="rounded border px-3 py-2 text-ui-label"
        >
          {editing ? "Save changes" : "Save profile"}
        </button>
        {editing && (
          <button
            type="button"
            className="ml-2 rounded border px-3 py-2 text-ui-label"
            onClick={() => setEditing(null)}
          >
            Stop editing
          </button>
        )}
        {!workspace?.root && (
          <p className="text-xs text-warning">
            Attach a project folder before setting up commands.
          </p>
        )}
      </section>
      <section hidden={resultsView === "runs"}>
        <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
          Profiles
        </h3>
        <div className="mt-2 space-y-2">
          {shownProfiles.map((profile) => (
            <div
              key={profile.id}
              className="rounded border bg-white p-3 dark:bg-neutral-950"
            >
              <div className="font-medium">{profile.name}</div>
              <pre className="mt-1 overflow-auto whitespace-pre-wrap text-ui-meta text-gray-500">
                {JSON.stringify(profile.argv)}
              </pre>
              <p className="mt-1 text-ui-meta text-gray-500">
                Time limit: {profile.timeoutSeconds} seconds
              </p>
              <div className="mt-2 flex items-center gap-2">
                <span
                  className={`text-ui-meta ${profile.testStatus === "passed" ? "text-success" : "text-gray-500"}`}
                >
                  {plainLabel(profile.testStatus ?? "untested")}
                </span>
                <button
                  type="button"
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
                  className="rounded border px-2 py-1 text-ui-label"
                >
                  Test
                </button>
                <button
                  type="button"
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
                  className="rounded border px-2 py-1 text-ui-label"
                >
                  Run
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => editProfile(profile)}
                  className="rounded border px-2 py-1 text-ui-label"
                >
                  Edit
                </button>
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
          <button
            className="rounded border px-3 py-2 text-ui-label"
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
          </button>
          <button
            className="ml-2 rounded border px-3 py-2 text-ui-label"
            onClick={() => setHostPreview(null)}
          >
            Cancel
          </button>
        </section>
      )}
      <section hidden={resultsView === "profiles"}>
        <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
          Run history
        </h3>
        <div className="mt-2 space-y-2">
          {executions.map((run) => (
            <details
              key={run.id}
              ref={(row) => {
                if (row) runRows.current.set(run.id, row);
                else runRows.current.delete(run.id);
              }}
              open={executionTargetId === run.id || undefined}
              className="rounded border bg-white p-3 dark:bg-neutral-950"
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
                          ? "text-gray-500"
                          : "text-danger"
                  }
                >
                  {plainLabel(run.outcome)}
                </span>{" "}
                · {adapterLabel(run.adapter)} ·{" "}
                {compactHash(run.dependencyHash)}
              </summary>
              <div className="mt-2 space-y-2 text-ui-meta">
                <pre className="overflow-auto whitespace-pre-wrap">
                  {JSON.stringify(run.command)}
                </pre>
                <p>
                  {run.inputManifest.snapshotConsistency ===
                  "captured_inputs_verified"
                    ? "Listed inputs checked · Uses your computer’s permissions"
                    : `Snapshot: ${run.snapshotConsistency}`}{" "}
                  · exit {run.exitStatus ?? "—"}
                </p>
                {["queued", "running"].includes(run.outcome) && (
                  <button
                    className="rounded border px-2 py-1 text-danger"
                    onClick={() =>
                      void executionClient
                        .cancelExecution(run.id)
                        .catch((error) => onError(workbenchErrorMessage(error)))
                    }
                  >
                    Stop execution
                  </button>
                )}
                {run.adapter === "stata" && stataUsesLauncher(run.command) && (
                  <p>
                    Stopping gives the Stata launcher up to 30 seconds to exit
                    on its own before it is forced to stop.
                  </p>
                )}
                {run.validation.stataCleanupRequired === true && (
                  <p role="alert" className="text-danger">
                    {STATA_CLEANUP_NOTICE}
                  </p>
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
                <pre className="overflow-auto whitespace-pre-wrap">
                  {JSON.stringify(run.validation, null, 2)}
                </pre>
              </div>
            </details>
          ))}
        </div>
        <p className="mt-2 text-ui-meta text-gray-500">
          These checks compare exported numbers. Assess identification, causal
          interpretation, and model validity separately.
        </p>
      </section>
    </div>
  );
}
