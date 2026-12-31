import ScriptSuggestions from "./ScriptSuggestions";
import CommandReview, {
  RUN_COMMAND_TITLE,
  rememberApproval,
} from "../CommandReview";
import { useEffect, useId, useRef, useState } from "react";
import ExecutionArguments from "./ExecutionArguments";
import { profileFor, scriptSetup } from "../../lib/analysisSetup";
import { confirmDialog } from "../DialogService";
import { projectClient } from "../../lib/projectClient";
import { taskClient } from "../../lib/taskClient";
import { executionClient } from "../../lib/workbench/executionClient";
import { parseArgvText } from "../../lib/argvText";
import { operation } from "./useResearchPanelController";
import { commandLine } from "./format";
import {
  Button,
  Field,
  Notice,
  SectionHeading,
  Select,
  TextField,
} from "../../ui";
import RunHistory from "./RunHistory";
import ToolchainPicker from "./ToolchainPicker";
import {
  ADAPTER_HELP,
  ADAPTER_OPTIONS,
  adapterTemplate,
  guessPlatform,
  isUntouchedTemplate,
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

/** A command runs only after its test passed. */
const TEST_STATUS = {
  passed: "Test passed",
  failed: "Test failed",
  untested: "Not tested",
} as const;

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
      title: `Delete “${profile.name}”?`,
      confirmLabel: "Delete command",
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
  const approvalTitle = useId();
  /** Shows what a run would do, for the researcher to allow. */
  const review = (profile: ExecutionProfile, testOnly: boolean) =>
    void act(async () => {
      setHostPreview({
        preview: await projectClient.previewExecution(profile.id),
        testOnly,
      });
    });
  return (
    <div className="space-y-4">
      <section hidden={resultsView === "runs"} className="space-y-2">
        <SectionHeading level={3} look="label">
          {editing ? `Edit ${editing.name}` : "New command"}
        </SectionHeading>
        <TextField
          label="Name"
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
          <Field label="Render preset">
            {(field) => (
              <Select
                id={field.id}
                labelledBy={field.labelId}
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
            )}
          </Field>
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
          label="Input paths (one per line)"
          value={inputs}
          onChange={(event) => setInputs(event.target.value)}
          rows={2}
          spellCheck={false}
          placeholder={"data/panel.dta\ncode/clean.do"}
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
          label="Expected output paths (one per line)"
          value={outputs}
          onChange={(event) => setOutputs(event.target.value)}
          rows={2}
          spellCheck={false}
          placeholder={"results/table1.tex\nresults/figure1.pdf"}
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
              {TIMEOUT_DEFAULT} seconds, and the longest allowed is{" "}
              {TIMEOUT_MAX.toLocaleString()} seconds, or two hours.
              {editing && " Saving a change clears the last test result."}
            </>
          }
        />
        <div className="flex flex-wrap gap-2">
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
            {editing ? "Save changes" : "Save command"}
          </Button>
          {editing && (
            <Button onClick={newSetup}>
              {initialScript ? "New command" : "Cancel"}
            </Button>
          )}
        </div>
        {!workspace?.root && (
          <Notice tone="warning">
            Attach a project folder before setting up commands.
          </Notice>
        )}
      </section>
      <section hidden={resultsView === "runs"}>
        <SectionHeading level={3} look="label">
          Saved commands
        </SectionHeading>
        <ul className="divide-y divide-line">
          {shownProfiles.map((profile) => (
            <li
              key={profile.id}
              className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 py-2.5"
            >
              <div className="min-w-0 flex-1 basis-56 [overflow-wrap:anywhere]">
                <p className="text-ui-label font-medium text-ink">
                  {profile.name}
                </p>
                <code className="block font-mono text-ui-meta text-ink-muted select-text">
                  {commandLine(profile.argv)}
                </code>
                <p
                  className={`mt-0.5 text-ui-meta ${profile.testStatus === "failed" ? "text-danger" : "text-ink-muted"}`}
                >
                  {TEST_STATUS[profile.testStatus ?? "untested"]}
                </p>
              </div>
              <div className="flex flex-wrap gap-1.5">
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() => review(profile, true)}
                >
                  Test
                </Button>
                <Button
                  size="sm"
                  disabled={busy || profile.testStatus !== "passed"}
                  onClick={() => review(profile, false)}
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
            </li>
          ))}
        </ul>
      </section>
      {hostPreview && (
        <section
          aria-labelledby={approvalTitle}
          className="space-y-3 border-t border-line py-4"
        >
          <SectionHeading level={3} id={approvalTitle}>
            {RUN_COMMAND_TITLE}
          </SectionHeading>
          <CommandReview
            target={`${hostPreview.testOnly ? "Test" : "Run"} · ${reviewedProfile?.name || hostPreview.preview.profileId}`}
            preview={hostPreview.preview}
            timeout={reviewedProfile?.timeoutSeconds}
          />
          <div className="flex flex-wrap gap-2">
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
              Allow and {hostPreview.testOnly ? "test" : "run"}
            </Button>
            <Button onClick={() => setHostPreview(null)}>Cancel</Button>
          </div>
        </section>
      )}
      <section hidden={resultsView === "profiles"}>
        <SectionHeading level={3} look="label">
          Run history
        </SectionHeading>
        <RunHistory
          workspaceId={workspaceId}
          executions={executions}
          profiles={profiles}
          targetId={executionTargetId}
          targetRequest={executionTargetRequest}
          onError={onError}
        />
      </section>
    </div>
  );
}
