import { reviewStages, type ReviewStage } from "../../lib/reviewStages";
import Button from "../../ui/Button";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import Notice from "../../ui/Notice";
import Tag from "../../ui/Tag";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";
import { useEffect, useMemo, useRef, useState } from "react";
import type {
  AutoReviewCatalog,
  AutoReviewCatalogRole,
} from "../../lib/reviewCatalogTypes";
import type { Phase } from "../../lib/workflowTypes";
import Dialog from "../../ui/Dialog";
import { MAX_STEP_LABEL_CHARS } from "./editorState";
import AnalyzerChoice, { type AnalyzerSelection } from "./AnalyzerChoice";
import ReportIssueLink from "../ReportIssueLink";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export type StepContextPreset =
  "standard" | "input" | "prior_reports" | "isolated";

export interface AddStepDraft {
  mode: "guided" | "adaptive" | "blank" | "check";
  label: string;
  instructions: string;
  phase: Phase;
  contextPreset: StepContextPreset;
  output: "report" | "issues" | ReviewStage;
  templateId?: string;
  /** For `check`: the Pipeline check and whether it may use the network. */
  analyzer?: AnalyzerSelection;
}

type AdaptiveCatalogTab = "subjects" | "methods";

interface ListedRole {
  role: AutoReviewCatalogRole;
  group: string;
}

function ChoiceCard({
  name,
  value,
  checked,
  disabled,
  title,
  description,
  onChange,
}: {
  name: string;
  value: string;
  checked: boolean;
  disabled?: boolean;
  title: string;
  description: string;
  onChange: () => void;
}) {
  return (
    <label
      className={`flex cursor-pointer items-start gap-2.5 rounded-lg border p-3 transition-colors ${
        checked
          ? "border-ink bg-sunken"
          : "border-line hover:border-line-strong"
      } ${disabled ? "cursor-not-allowed opacity-40" : ""}`}
    >
      <input
        type="radio"
        name={name}
        value={value}
        checked={checked}
        disabled={disabled}
        onChange={onChange}
        className="mt-0.5"
      />
      <span>
        <span className="block text-xs font-medium text-ink">{title}</span>
        <span className="mt-0.5 block text-ui-meta leading-relaxed text-ink-muted">
          {description}
        </span>
      </span>
    </label>
  );
}

function roleMatches(role: AutoReviewCatalogRole, query: string): boolean {
  if (!query) return true;
  return `${role.label} ${role.description} ${role.exclusions}`
    .toLowerCase()
    .includes(query);
}

function AdaptiveRoleCard({
  listed,
  selected,
  onSelect,
}: {
  listed: ListedRole;
  selected: boolean;
  onSelect: () => void;
}) {
  const { role, group } = listed;
  return (
    <Button
      aria-label={role.label}
      aria-pressed={selected}
      onClick={onSelect}
      align="start"
      block
      className={`flex-col items-stretch gap-0 rounded-xl p-3 font-normal ${
        selected
          ? "border-selection-indicator bg-selection-soft"
          : "border-line bg-surface hover:border-line-strong"
      }`}
    >
      <span className="flex items-start justify-between gap-3">
        <span className="text-sm font-medium text-ink">{role.label}</span>
        <Tag className="shrink-0">
          {role.level === "discipline" ? "Broad" : group}
        </Tag>
      </span>
      <span className="mt-1 block text-ui-meta leading-4 text-ink-muted">
        {role.description}
      </span>
      {selected && (
        <span className="mt-2 block border-t border-line pt-2 text-ui-meta leading-4 text-ink-muted">
          <span className="font-medium">Scope boundary:</span> {role.exclusions}
        </span>
      )}
    </Button>
  );
}

function AddStepDialog({
  onCreate,
  onCancel,
}: {
  onCreate: (draft: AddStepDraft) => void | Promise<void>;
  onCancel: () => void;
}) {
  const [mode, setMode] = useState<AddStepDraft["mode"]>("guided");
  const [label, setLabel] = useState("");
  const [instructions, setInstructions] = useState("");
  const [phase, setPhase] = useState<Phase>("parallel");
  const [contextPreset, setContextPreset] =
    useState<StepContextPreset>("standard");
  const [output, setOutput] = useState<AddStepDraft["output"]>("report");
  const [catalog, setCatalog] = useState<AutoReviewCatalog | null>(null);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [catalogAttempt, setCatalogAttempt] = useState(0);
  const [catalogTab, setCatalogTab] = useState<AdaptiveCatalogTab>("subjects");
  const [query, setQuery] = useState("");
  const [selectedDiscipline, setSelectedDiscipline] = useState("");
  const [selectedRoleId, setSelectedRoleId] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [analyzer, setAnalyzer] = useState<AnalyzerSelection | null>(null);
  const adaptiveSearchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (mode !== "adaptive" || catalog) return;
    let stale = false;
    setCatalogLoading(true);
    setCatalogError(null);
    workflowSchemaClient
      .catalog()
      .then((value) => {
        if (stale) return;
        setCatalog(value);
        setSelectedDiscipline(
          value.disciplines.find((discipline) => discipline.id === "economics")
            ?.id ??
            value.disciplines[0]?.id ??
            "",
        );
      })
      .catch((caught) => {
        if (!stale) {
          setCatalogError(workbenchErrorMessage(caught));
        }
      })
      .finally(() => {
        if (!stale) setCatalogLoading(false);
      });
    return () => {
      stale = true;
    };
  }, [mode, catalog, catalogAttempt]);

  useEffect(() => {
    if (mode !== "adaptive") return;
    const timer = window.setTimeout(
      () => adaptiveSearchRef.current?.focus(),
      0,
    );
    return () => window.clearTimeout(timer);
  }, [mode]);

  const normalizedQuery = query.trim().toLowerCase();
  const listedRoles = useMemo<ListedRole[]>(() => {
    if (!catalog) return [];
    if (catalogTab === "methods") {
      return catalog.methodFamilies.flatMap((family) =>
        family.roles
          .filter((role) => roleMatches(role, normalizedQuery))
          .map((role) => ({ role, group: family.label })),
      );
    }
    const disciplines = normalizedQuery
      ? catalog.disciplines
      : catalog.disciplines.filter(
          (discipline) => discipline.id === selectedDiscipline,
        );
    return disciplines.flatMap((discipline) =>
      discipline.roles
        .filter((role) => roleMatches(role, normalizedQuery))
        .map((role) => ({ role, group: discipline.label })),
    );
  }, [catalog, catalogTab, normalizedQuery, selectedDiscipline]);

  const selectedRole = useMemo(() => {
    if (!catalog || !selectedRoleId) return null;
    return (
      catalog.methodFamilies
        .flatMap((family) => family.roles)
        .find((role) => role.id === selectedRoleId) ??
      catalog.disciplines
        .flatMap((discipline) => discipline.roles)
        .find((role) => role.id === selectedRoleId) ??
      null
    );
  }, [catalog, selectedRoleId]);

  const choosePhase = (next: Phase) => {
    setPhase(next);
    if (
      next === "parallel" &&
      (output === "checked-findings" || output === "ranked-findings")
    )
      setOutput("report");
    if (next === "parallel" && contextPreset === "prior_reports") {
      setContextPreset("standard");
    }
  };
  const canCreate =
    mode === "adaptive"
      ? !!selectedRole
      : mode === "check"
        ? !!analyzer
        : !!label.trim() && (mode === "blank" || !!instructions.trim());

  const submit = async () => {
    if (!canCreate || submitting) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      await onCreate({
        mode,
        label: mode === "adaptive" ? (selectedRole?.label ?? "") : label.trim(),
        instructions: instructions.trim(),
        phase: mode === "adaptive" ? "parallel" : phase,
        contextPreset,
        output,
        templateId: mode === "adaptive" ? selectedRole?.id : undefined,
        analyzer: mode === "check" ? (analyzer ?? undefined) : undefined,
      });
    } catch (caught) {
      setSubmitError(workbenchErrorMessage(caught));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Dialog
      open
      onClose={onCancel}
      closeOnBackdrop
      size="lg"
      title="Add review step"
      description="Create a step or add a subject or methods specialist."
      toolbar={
        <div
          role="tablist"
          aria-label="Add step method"
          className="-mx-2.5 flex flex-wrap gap-0.5"
        >
          <button
            type="button"
            role="tab"
            aria-selected={mode === "guided"}
            onClick={() => setMode("guided")}
            className="ui-tab"
          >
            Guided setup
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "adaptive"}
            onClick={() => setMode("adaptive")}
            className="ui-tab"
          >
            Adaptive agent
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "blank"}
            onClick={() => setMode("blank")}
            className="ui-tab"
          >
            Blank step
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "check"}
            onClick={() => setMode("check")}
            className="ui-tab"
          >
            Pipeline check
          </button>
        </div>
      }
      footer={
        <>
          {submitError && (
            <p role="alert" className="ui-notice ui-notice--error w-full">
              Couldn't add this step. {submitError}
              <ReportIssueLink />
            </p>
          )}
          <button type="button" onClick={onCancel} className="ui-button">
            Cancel
          </button>
          <button
            type="button"
            disabled={!canCreate || submitting}
            onClick={() => void submit()}
            className="ui-button ui-button--primary"
          >
            {submitting
              ? "Copying…"
              : mode === "adaptive"
                ? "Copy step"
                : "Create step"}
          </button>
        </>
      }
    >
      {mode === "check" ? (
        <AnalyzerChoice value={analyzer} onChange={setAnalyzer} />
      ) : mode === "adaptive" ? (
        <div className="space-y-4">
          <Notice title="Choose an adaptive agent">
            Choose a subject or methods specialist to add as an editable step.
          </Notice>

          {catalogLoading && !catalog && (
            <Spinner label="Loading adaptive agents…" />
          )}
          {catalogError && !catalog && (
            <Notice
              tone="error"
              role="alert"
              action={
                <Button
                  size="sm"
                  onClick={() => setCatalogAttempt((attempt) => attempt + 1)}
                >
                  Retry
                </Button>
              }
            >
              Couldn't load the adaptive-agent catalog. {catalogError}
              <ReportIssueLink />
            </Notice>
          )}

          {catalog && (
            <>
              <div className="flex flex-col gap-3 sm:flex-row sm:items-center">
                <div
                  className="inline-flex w-fit rounded-lg bg-sunken p-1"
                  role="tablist"
                  aria-label="Adaptive agent type"
                >
                  <button
                    type="button"
                    role="tab"
                    aria-selected={catalogTab === "subjects"}
                    onClick={() => setCatalogTab("subjects")}
                    className={`rounded-md px-3 py-1.5 text-ui-label font-medium ${catalogTab === "subjects" ? "bg-raised text-ink shadow-ui-1" : "text-ink-muted"}`}
                  >
                    Subjects ({catalog.subjectCount})
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={catalogTab === "methods"}
                    onClick={() => setCatalogTab("methods")}
                    className={`rounded-md px-3 py-1.5 text-ui-label font-medium ${catalogTab === "methods" ? "bg-raised text-ink shadow-ui-1" : "text-ink-muted"}`}
                  >
                    Methods ({catalog.methodCount})
                  </button>
                </div>
                {catalogTab === "subjects" && !normalizedQuery && (
                  <div className="min-w-0 flex-1">
                    <Select
                      label="Subject discipline"
                      className="w-full"
                      value={selectedDiscipline}
                      onChange={setSelectedDiscipline}
                      options={catalog.disciplines.map((discipline) => ({
                        value: discipline.id,
                        label: `${discipline.label} (${discipline.roles.length})`,
                      }))}
                    />
                  </div>
                )}
                <label className="min-w-0 flex-1">
                  <span className="sr-only">Search adaptive agents</span>
                  <input
                    ref={adaptiveSearchRef}
                    type="search"
                    value={query}
                    onChange={(event) => setQuery(event.target.value)}
                    placeholder="Search e.g. macro, causal, proof…"
                    className="w-full rounded-lg border border-line-control bg-raised px-3 py-2 text-ui-label text-ink"
                  />
                </label>
              </div>

              <div className="max-h-[42vh] overflow-y-auto rounded-xl border border-line bg-sunken p-2">
                {listedRoles.length ? (
                  <div className="grid gap-2 md:grid-cols-2">
                    {listedRoles.map((listed) => (
                      <AdaptiveRoleCard
                        key={listed.role.id}
                        listed={listed}
                        selected={selectedRoleId === listed.role.id}
                        onSelect={() => setSelectedRoleId(listed.role.id)}
                      />
                    ))}
                  </div>
                ) : (
                  <p className="p-8 text-center text-sm text-ink-muted">
                    No adaptive agents match this search.
                  </p>
                )}
              </div>
            </>
          )}
        </div>
      ) : (
        <div className="space-y-5">
          <div>
            <label
              htmlFor="new-step-name"
              className="block text-ui-label font-medium text-ink"
            >
              Step name
            </label>
            <input
              id="new-step-name"
              data-autofocus
              maxLength={MAX_STEP_LABEL_CHARS}
              value={label}
              onChange={(event) => setLabel(event.target.value)}
              placeholder="e.g. Check identification strategy"
              className="mt-1.5 w-full rounded-lg border border-line-control bg-raised px-3 py-2 text-sm text-ink"
            />
          </div>

          {mode === "guided" && (
            <div>
              <label
                htmlFor="new-step-instructions"
                className="block text-ui-label font-medium text-ink"
              >
                What should this step do?
              </label>
              <textarea
                id="new-step-instructions"
                value={instructions}
                onChange={(event) => setInstructions(event.target.value)}
                rows={4}
                placeholder="Describe the judgment or analysis you want from the model."
                className="mt-1.5 w-full resize-y rounded-lg border border-line-control bg-raised px-3 py-2 text-sm leading-relaxed text-ink"
              />
            </div>
          )}

          <fieldset>
            <legend className="mb-2 text-xs font-medium text-ink">
              When can it run?
            </legend>
            <div className="grid gap-2 sm:grid-cols-2">
              <ChoiceCard
                name="new-step-phase"
                value="parallel"
                checked={phase === "parallel"}
                title="Independently"
                description="Run at the same time as other ready steps. This step cannot read their results."
                onChange={() => choosePhase("parallel")}
              />
              <ChoiceCard
                name="new-step-phase"
                value="sequential"
                checked={phase === "sequential"}
                title="After earlier steps"
                description="Can wait for earlier steps and read their reports or files."
                onChange={() => choosePhase("sequential")}
              />
            </div>
          </fieldset>

          {mode === "guided" && (
            <>
              {output === "checked-findings" || output === "ranked-findings" ? (
                <p className="text-xs text-ink-muted">
                  {output === "checked-findings"
                    ? "Uses the primary input, any optional documents and earlier review comments."
                    : "Uses the most recent checked findings."}{" "}
                  You can edit these inputs after adding the step.
                </p>
              ) : (
                <fieldset>
                  <legend className="mb-2 text-xs font-medium text-ink">
                    What should it receive?
                  </legend>
                  <div className="grid gap-2 sm:grid-cols-2">
                    <ChoiceCard
                      name="new-step-context"
                      value="standard"
                      checked={contextPreset === "standard"}
                      title="Recommended context"
                      description={
                        phase === "parallel"
                          ? "Primary input, any optional documents and the document overview."
                          : "Earlier reports and document overview."
                      }
                      onChange={() => setContextPreset("standard")}
                    />
                    <ChoiceCard
                      name="new-step-context"
                      value="input"
                      checked={contextPreset === "input"}
                      title="Primary input only"
                      description="Read the selected document or folder without optional documents or the document overview."
                      onChange={() => setContextPreset("input")}
                    />
                    <ChoiceCard
                      name="new-step-context"
                      value="prior_reports"
                      checked={contextPreset === "prior_reports"}
                      disabled={phase === "parallel"}
                      title="Earlier reports only"
                      description="Available for steps that run after earlier work."
                      onChange={() => setContextPreset("prior_reports")}
                    />
                    <ChoiceCard
                      name="new-step-context"
                      value="isolated"
                      checked={contextPreset === "isolated"}
                      title="No review files"
                      description="Run only from the instructions written in the prompt."
                      onChange={() => setContextPreset("isolated")}
                    />
                  </div>
                </fieldset>
              )}

              <fieldset>
                <legend className="mb-2 text-xs font-medium text-ink">
                  What should it produce?
                </legend>
                <div className="grid gap-2 sm:grid-cols-2">
                  <ChoiceCard
                    name="new-step-output"
                    value="report"
                    checked={output === "report"}
                    title="Markdown report"
                    description="A readable analysis for the final report."
                    onChange={() => setOutput("report")}
                  />
                  <ChoiceCard
                    name="new-step-output"
                    value="issues"
                    checked={output === "issues"}
                    title="Structured issues"
                    description="Validated JSON that powers the Findings table and annotations."
                    onChange={() => setOutput("issues")}
                  />
                  {(Object.keys(reviewStages) as ReviewStage[])
                    .filter(
                      (key) =>
                        phase === "sequential" || key === "review-comments",
                    )
                    .map((key) => (
                      <ChoiceCard
                        key={key}
                        name="new-step-output"
                        value={key}
                        checked={output === key}
                        {...reviewStages[key]}
                        onChange={() => setOutput(key)}
                      />
                    ))}
                </div>
              </fieldset>
            </>
          )}

          {mode === "blank" && (
            <p className="rounded-lg bg-sunken p-3 text-xs leading-relaxed text-ink-muted">
              Start with a suggested prompt and inputs. Then edit the step’s
              instructions, conditions, and models.
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}

export default AddStepDialog;
