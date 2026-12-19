import { useEffect, useId, useRef, useState } from "react";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import type { WorkspaceConfig } from "../../lib/workbench/harnessTypes";
import { Button, Radio, Switch, TextField } from "../../ui";
import AssistantAccessChoice, {
  isAssistantAccess,
  type AssistantAccess,
} from "../AssistantAccessChoice";
import { Card, muted } from "./shared";

/** The project setting sent with every conversation's instructions. */
const FIELD_CONVENTIONS_KEY = "fieldConventions";
/** Matches the limit Pipeline enforces when the setting is saved. */
export const FIELD_CONVENTIONS_MAX_BYTES = 4 * 1024;
/**
 * Whether conversations receive the background from Settings → About you.
 * Unset means on, so a project stores it only to differ from the default.
 */
const ABOUT_YOU_KEY = "aboutYou";
/** Which writing examples from About you conversations here start with. */
const WRITING_EXAMPLES_KEY = "writingExamples";
type WritingExamples = "paper" | "grant";
const examplesChoices: Array<[WritingExamples, string]> = [
  ["paper", "Papers"],
  ["grant", "Grant proposals"],
];

const savedConventions = (config: WorkspaceConfig | null) => {
  const value = config?.body[FIELD_CONVENTIONS_KEY];
  return typeof value === "string" ? value : "";
};

/**
 * The project's assistant settings, which conversations in it inherit: the
 * access mode, the field and conventions every conversation follows, whether
 * they also receive About you, and which of its writing examples come first.
 */
export default function ProjectAssistantAccess({
  workspaceId,
  reportError,
  retiredGrant = false,
}: {
  workspaceId: string;
  reportError: (cause: unknown) => void;
  /**
   * The project was saved as a grant proposal under the retired Kind, which
   * puts grant proposals first until the project chooses here.
   */
  retiredGrant?: boolean;
}) {
  const { harnessClient, researcherClient } = useProjectEnvironment();
  const report = useRef(reportError);
  report.current = reportError;
  const examplesHintId = useId();
  const examplesGroup = useId();
  const [hasProposals, setHasProposals] = useState(false);
  useEffect(() => {
    let stale = false;
    void Promise.resolve()
      .then(() => researcherClient.profile())
      .then((profile) => {
        if (!stale)
          setHasProposals(
            profile.samples.some(
              (sample) => sample.kind === "grant" && sample.useAsExample,
            ),
          );
      })
      // About you is optional: without it there is nothing to choose between.
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [researcherClient]);
  const [config, setConfig] = useState<WorkspaceConfig | null>(null);
  const [inherited, setInherited] = useState<AssistantAccess>("inspect");
  const [conventions, setConventions] = useState("");
  const [aboutYouDefault, setAboutYouDefault] = useState(true);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let stale = false;
    setConfig(null);
    setConventions("");
    void Promise.all([
      harnessClient.getWorkspaceConfig(workspaceId),
      harnessClient.getWorkspaceConfig(null),
    ])
      .then(([project, global]) => {
        if (stale) return;
        setConfig(project);
        setConventions(savedConventions(project));
        setInherited(
          isAssistantAccess(global.body.mode) ? global.body.mode : "inspect",
        );
        setAboutYouDefault(global.body[ABOUT_YOU_KEY] !== false);
      })
      .catch((cause) => {
        if (!stale) report.current(cause);
      });
    return () => {
      stale = true;
    };
  }, [harnessClient, workspaceId]);
  const saved = config?.body.mode;
  const value = isAssistantAccess(saved) ? saved : inherited;
  const save = async (
    change: (body: Record<string, unknown>) => Record<string, unknown>,
    operation: string,
  ) => {
    setSaving(true);
    try {
      // The full profile editor writes the same record; start from its latest.
      const latest = await harnessClient.getWorkspaceConfig(workspaceId);
      const next = await harnessClient.saveWorkspaceConfig({
        workspaceId,
        expectedRevision: latest.revision,
        body: change({ ...latest.body }),
        operationId: `${operation}-${crypto.randomUUID()}`,
      });
      setConfig(next);
    } catch (cause) {
      report.current(cause);
    } finally {
      setSaving(false);
    }
  };
  const trimmed = conventions.trim();
  const tooLong =
    new TextEncoder().encode(trimmed).length > FIELD_CONVENTIONS_MAX_BYTES;
  const changed = trimmed !== savedConventions(config).trim();
  // An empty setting is removed, so a project that never sets one, and one
  // that clears it, send the same instructions.
  const saveConventions = () =>
    save((body) => {
      if (trimmed) body[FIELD_CONVENTIONS_KEY] = trimmed;
      else delete body[FIELD_CONVENTIONS_KEY];
      return body;
    }, "project-conventions");
  const ownAboutYou = config?.body[ABOUT_YOU_KEY];
  const aboutYou =
    typeof ownAboutYou === "boolean" ? ownAboutYou : aboutYouDefault;
  const saveAboutYou = (use: boolean) =>
    save((body) => {
      if (use === aboutYouDefault) delete body[ABOUT_YOU_KEY];
      else body[ABOUT_YOU_KEY] = use;
      return body;
    }, "project-about-you");
  // Saved even when it matches what comes first already, so a choice of papers
  // outlasts a retired grant Kind that another computer may still save.
  const ownExamples = config?.body[WRITING_EXAMPLES_KEY];
  const examples: WritingExamples =
    ownExamples === "paper" || ownExamples === "grant"
      ? ownExamples
      : retiredGrant
        ? "grant"
        : "paper";
  const saveExamples = (kind: WritingExamples) =>
    save(
      (body) => ({ ...body, [WRITING_EXAMPLES_KEY]: kind }),
      "project-writing-examples",
    );
  return (
    <Card title="Assistants">
      <AssistantAccessChoice
        value={value}
        onChange={(mode) =>
          void save((body) => ({ ...body, mode }), "project-access")
        }
        disabled={!config || saving}
        hint="Conversations in this project use this from their next message. A conversation that sets its own access in Assistant settings keeps that choice."
      />
      <TextField
        multiline
        className="mt-4"
        label="Field and conventions"
        rows={4}
        value={conventions}
        disabled={!config}
        placeholder="Economics. Use the field's notation; report standard errors clustered as in the paper."
        onChange={(event) => setConventions(event.target.value)}
        help={
          tooLong
            ? undefined
            : "Your field and the conventions assistants should follow. Every conversation in this project follows it from its next message, on every connection and with every assistant profile."
        }
        error={
          tooLong ? (
            <span role="alert">
              Text exceeds the 4 KiB limit (about 4,000 English characters).
              Shorten it to continue.
            </span>
          ) : undefined
        }
      />
      <Button
        className="mt-2"
        disabled={!config || saving || !changed || tooLong}
        onClick={() => void saveConventions()}
      >
        Save field and conventions
      </Button>
      <Switch
        className="mt-4"
        label="Use About you in this project"
        description="Sends your background from Settings → About you with every conversation here, before this project’s field and conventions. Turn it off for work written in someone else’s voice."
        checked={aboutYou}
        disabled={!config || saving}
        onChange={(use) => void saveAboutYou(use)}
      />
      {aboutYou && (hasProposals || examples === "grant") && (
        <fieldset
          className="mt-3 space-y-1.5 pl-6 text-xs"
          disabled={!config || saving}
          aria-describedby={examplesHintId}
        >
          <legend className="mb-1">Start with</legend>
          {examplesChoices.map(([kind, label]) => (
            <Radio
              key={kind}
              label={label}
              name={examplesGroup}
              value={kind}
              checked={examples === kind}
              onChange={(value) => void saveExamples(value)}
            />
          ))}
          <p id={examplesHintId} className={muted}>
            Conversations here read these writing examples from About you first.
            Choose Grant proposals for a grant project.
          </p>
        </fieldset>
      )}
    </Card>
  );
}
