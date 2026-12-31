/** The parts of discovery setup most runs leave alone, and its limits. They
 * edit the same draft as the topic and the counts above them. */
import { AllowanceField } from "../tasks/Budget";
import CountField from "../tasks/CountField";
import {
  ACTION_MINUTES,
  DEADLINE_HOURS,
  MAXIMUM_ACTIONS,
  RUNNING_HOURS,
} from "../tasks/limits";
import Checkbox from "../../ui/Checkbox";
import Fold from "../../ui/Fold";
import TextField from "../../ui/TextField";
import SelectField from "../tasks/SelectField";
import type { DiscoveryDefinition } from "../../lib/discoveryClient";

type Patch = (update: Partial<DiscoveryDefinition>) => void;
type CountKey = Exclude<
  {
    [K in keyof DiscoveryDefinition]-?: DiscoveryDefinition[K] extends number
      ? K
      : never;
  }[keyof DiscoveryDefinition],
  "schemaVersion"
>;

/** A field for one count of the draft. `scale` is how many of what is stored
 * make one of what is shown, such as 3600 seconds for an hour. */
function countOf(d: DiscoveryDefinition, patch: Patch) {
  return (
    key: CountKey,
    label: string,
    min: number,
    max: number,
    scale = 1,
  ) => (
    <CountField
      label={label}
      min={min}
      max={max}
      value={d[key] / scale}
      onChange={(value) => patch({ [key]: value * scale })}
    />
  );
}

export default function SetupOptions({
  definition: d,
  patch,
  hasProject,
  profiles,
}: {
  definition: DiscoveryDefinition;
  patch: Patch;
  hasProject: boolean;
  profiles: { id: string; name: string }[];
}) {
  const count = countOf(d, patch);
  return (
    <div>
      <Fold title="Sources and tools">
        <TextField
          multiline
          label="Research input files"
          help={
            hasProject ? "Each paper’s models can read these files." : undefined
          }
          rows={3}
          disabled={!hasProject}
          placeholder={
            hasProject
              ? "One file path per line, relative to the project folder"
              : "Choose an existing project to include files"
          }
          value={d.inputPaths.join("\n")}
          onChange={(e) => patch({ inputPaths: e.target.value.split("\n") })}
        />
        <Checkbox
          checked={d.acquireLiterature}
          onChange={(checked) => patch({ acquireLiterature: checked })}
          label="Search public literature records and available abstracts"
          description={
            hasProject
              ? "Turn on literature search in the project’s Sources first. Results may not include full text."
              : "Results may not include full text."
          }
        />
        <Checkbox
          checked={d.allowComputation}
          onChange={(checked) => patch({ allowComputation: checked })}
          label="Allow code and computation in isolated paper folders"
          description="Commands use installed tools without network access. Original project files stay outside the paper folders."
        />
      </Fold>
      <Fold title="Research and review">
        <div className="automation-step-row discovery-counts">
          <CountField
            id="discovery-idea-assistants"
            label="Idea assistants"
            min={0}
            max={8}
            value={d.ideaAgents ?? 0}
            onChange={(ideaAgents) => patch({ ideaAgents })}
          />
          {count("proposalReviewers", "Detailed proposal reviewers", 0, 4)}
          {count("proposalRevisionPasses", "Proposal revision passes", 0, 2)}
          {count("paperReviewers", "Paper reviewers per round", 0, 4)}
          {count("revisionPasses", "Revision passes", 0, 5)}
          {count("researchRounds", "Investigation rounds per paper", 1, 16)}
          {count(
            "maxReplacements",
            "Maximum ideas Pipeline can replace automatically",
            0,
            5,
          )}
        </div>
        <Checkbox
          checked={d.challengeResearch}
          onChange={(checked) => patch({ challengeResearch: checked })}
          label="Challenge findings after each research round"
        />
        <SelectField
          label="Additional structured Review"
          value={d.reviewProfileId ?? ""}
          onChange={(id) => patch({ reviewProfileId: id || null })}
          options={[
            {
              value: "",
              label: "Use built-in reviewers selected for the research field",
            },
            ...profiles.map((p) => ({ value: p.id, label: p.name })),
          ]}
        />
      </Fold>
      <Fold title="Models and ranking">
        <div className="automation-step-row">
          <TextField
            label="Author model"
            value={d.authorModel ?? ""}
            placeholder="Current configured model"
            onChange={(e) => patch({ authorModel: e.target.value || null })}
          />
          <TextField
            label="Reviewer model"
            value={d.reviewerModel ?? ""}
            placeholder="Current configured model"
            onChange={(e) => patch({ reviewerModel: e.target.value || null })}
          />
        </div>
        <TextField
          multiline
          label="Ranking priorities"
          rows={3}
          maxLength={4000}
          value={d.rankingPriorities}
          onChange={(e) => patch({ rankingPriorities: e.target.value })}
        />
      </Fold>
    </div>
  );
}

/** The whole discovery's limits, in setup's Limits section. */
export function ResourceLimits({
  definition: d,
  patch,
}: {
  definition: DiscoveryDefinition;
  patch: Patch;
}) {
  const count = countOf(d, patch);
  return (
    <div className="automation-step-row">
      <AllowanceField
        cents={d.maxApiCostCents}
        onChange={(maxApiCostCents) => patch({ maxApiCostCents })}
      />
      {count("maxActions", MAXIMUM_ACTIONS, 20, 2000)}
      {count("deadlineHours", DEADLINE_HOURS, 1, 720)}
      {count("activeSeconds", RUNNING_HOURS, 1, 168, 3600)}
      {count("actionTimeoutSeconds", ACTION_MINUTES, 1, 120, 60)}
    </div>
  );
}
