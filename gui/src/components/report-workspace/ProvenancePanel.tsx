/** The Details tab: headline numbers, how the run was set up, the automatic
 * checks, time and usage by step, and what became of each reviewer comment.
 * The report header above already names the document and its status. */
import AuthorNoteSummary from "../AuthorNoteSummary";
import { useArtifactLabels } from "../report-viewer/artifactLabels";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { copyText } from "../../lib/clipboard";
import type { RunManifest } from "../../lib/artifactTypes";
import { fileName } from "../../lib/format";
import { fmtTokens } from "../../lib/consolePresentation";
import {
  formatRunDate,
  formatRunDuration,
  type RunProvenance,
} from "../../lib/runProvenance";
import {
  reportStatusDisplay,
  reportStatusSentence,
} from "../../lib/reportPresentation";
import { runModels } from "../../lib/stepUsageTable";
import type { PipelineReport, ReportQuality } from "../../lib/reviewTypes";
import { DetailHeading, FactRow, Stat } from "./DetailParts";
import EditingFacts from "./EditingFacts";
import ReportChecks from "./ReportChecks";
import ReviewerDecisions from "./ReviewerDecisions";
import StepUsageTable from "./StepUsageTable";

/** Host-issued keys sort in selection order. A stopped run may record an
 *  original path before the corresponding readable copy has been saved. */
function SavedDocuments({
  manifest,
  open,
}: {
  manifest: RunManifest;
  open: (relPath: string) => void;
}) {
  const labels = useArtifactLabels();
  const inputs = manifest.extra_inputs ?? {};
  const links = Object.keys(inputs)
    .sort()
    .flatMap((key) => {
      const match = /^attachment-(\d{2})-(document|folder)$/.exec(key);
      const path = inputs[key];
      if (!match || !path.startsWith("context/inputs/") || !labels.has(path))
        return [];
      const folder = match[2] === "folder";
      const name =
        fileName(manifest.extra_input_sources?.[key] ?? "") ||
        fileName(
          labels.get(path)?.replace(/^Optional document · /, "") ?? "",
        ) ||
        `${folder ? "Folder" : "Document"} ${Number(match[1])}`;
      return (
        <li key={key} className="min-w-0">
          <Button
            variant="link"
            size="sm"
            tooltip={
              folder
                ? "Open folder inventory in Sources"
                : "Open saved text in Sources"
            }
            onClick={() => open(path)}
            className="max-w-full"
          >
            <Icon
              name={folder ? "folder" : "file"}
              size="sm"
              className="shrink-0"
            />
            <span className="truncate">{name}</span>
          </Button>
        </li>
      );
    });
  if (!links.length) return null;
  return (
    <section aria-labelledby="report-documents-heading" className="mt-6">
      <DetailHeading id="report-documents-heading">
        Optional documents
      </DetailHeading>
      <ul className="flex flex-wrap gap-x-5 gap-y-1">{links}</ul>
    </section>
  );
}

function Copyable({
  value,
  label,
  what,
}: {
  value: string;
  label: string;
  what: string;
}) {
  return (
    <span className="-my-1 flex min-w-0 items-center gap-1">
      <span
        className="min-w-0 truncate font-mono text-ui-meta text-ink-muted"
        title={value}
      >
        {value}
      </span>
      <IconButton
        size="sm"
        label={label}
        onClick={() => void copyText(value, what)}
      >
        <Icon name="copy" className="h-3.5 w-3.5" />
      </IconButton>
    </span>
  );
}

function SummaryStats({
  report,
  provenance,
  quality,
}: {
  report?: PipelineReport;
  provenance: RunProvenance;
  quality?: ReportQuality;
}) {
  const ledger = quality && quality.schema_version > 0 ? quality : undefined;
  const completed = ledger?.completed_steps?.length ?? 0;
  // A step skipped by its condition was not meant to run, so it is counted
  // apart rather than as a step that did not complete.
  const skipped = ledger?.skipped_steps?.length ?? 0;
  const steps = completed + (ledger?.failed_steps?.length ?? 0);
  const checked = ledger
    ? ledger.verified_evidence +
      ledger.partially_verified_evidence +
      ledger.unverified_evidence
    : 0;
  const comments = report?.products?.findings?.paper_review?.comments?.length;
  const { input_tokens: input, output_tokens: output } = provenance.totals;
  return (
    <div className="flex flex-wrap gap-x-10 gap-y-3 border-b border-line pb-5">
      {!!provenance.duration_secs && (
        <Stat
          value={formatRunDuration(provenance.duration_secs)}
          label="total time"
        />
      )}
      {steps > 0 ? (
        <Stat
          value={`${completed} of ${steps}`}
          label={`steps completed${skipped ? ` · ${skipped} skipped` : ""}`}
        />
      ) : (
        skipped > 0 && (
          <Stat
            value={skipped}
            label={skipped === 1 ? "step skipped" : "steps skipped"}
          />
        )
      )}
      {!!comments && (
        <Stat value={comments} label="reviewer comments before combining" />
      )}
      {ledger && checked > 0 && (
        <Stat
          value={`${ledger.verified_evidence} of ${checked}`}
          label="checked quotations verified"
        />
      )}
      {input + output > 0 && (
        <Stat
          value={`${fmtTokens(input)} → ${fmtTokens(output)}`}
          label="input → output tokens"
        />
      )}
    </div>
  );
}

function RunFacts({
  provenance,
  quality,
}: {
  provenance: RunProvenance;
  quality?: ReportQuality;
}) {
  const { lines, usesProviderDefault } = runModels(provenance);
  return (
    <section aria-labelledby="report-run-heading" className="min-w-0">
      <DetailHeading id="report-run-heading">Run</DetailHeading>
      <dl>
        <FactRow label="Review">{provenance.workflow}</FactRow>
        {provenance.authors.length > 0 && (
          <FactRow label="Authors">{provenance.authors.join(", ")}</FactRow>
        )}
        <FactRow label="Started">{formatRunDate(provenance.started)}</FactRow>
        <FactRow label={lines.length > 1 ? "Models" : "Model"}>
          {lines.length ? (
            lines.map((line) => (
              <div key={`${line.model}\u0000${line.provider}`}>
                {line.model}{" "}
                <span className="text-ink-muted">· {line.provider}</span>
              </div>
            ))
          ) : (
            <>
              {provenance.model_summary}
              <span className="text-ink-muted">
                {" "}
                · {provenance.provider_summary}
              </span>
            </>
          )}
          {usesProviderDefault && (
            <div className="mt-0.5 text-ui-meta text-ink-muted">
              Some steps ran on a model the CLI chose and did not report.
            </div>
          )}
        </FactRow>
        <FactRow label="Report ID">
          {provenance.run_id ? (
            <Copyable
              value={provenance.run_id}
              label="Copy report ID"
              what="report ID"
            />
          ) : (
            "Unsaved"
          )}
        </FactRow>
        {quality && quality.schema_version > 0 && (
          <FactRow label="Reproducibility">
            {quality.reproducibility_hash ? (
              <Copyable
                value={quality.reproducibility_hash}
                label="Copy reproducibility hash"
                what="reproducibility hash"
              />
            ) : (
              "Unavailable"
            )}
          </FactRow>
        )}
      </dl>
    </section>
  );
}

export default function ProvenancePanel({
  report,
  provenance,
  runManifest,
  onOpenSource,
  quality,
  status,
}: {
  report?: PipelineReport;
  provenance: RunProvenance;
  runManifest?: RunManifest | null;
  onOpenSource?: (relPath: string) => void;
  quality?: ReportQuality;
  /** The status the report header shows, after checking the report text. */
  status: string;
}) {
  // The header shows a clean completion; anything else is repeated here.
  const display = reportStatusDisplay(status, quality);
  const statusLine =
    display.tone === "good"
      ? ""
      : [
          reportStatusSentence(status, display),
          ...display.notes.map((note) => `${note}.`),
        ].join(" ");
  const manualChecks = report?.products?.validation_dispositions?.filter(
    (decision) => decision.disposition === "deferred_manual_review",
  );
  const ledger = quality && quality.schema_version > 0 ? quality : undefined;

  return (
    <div className="h-full overflow-y-auto">
      <section
        aria-label="Report details"
        className="mx-auto max-w-6xl px-[var(--ui-page-gutter)] py-6"
      >
        {statusLine && (
          <p
            className={`mb-5 rounded-ui-sm px-3 py-2 text-ui-label ${
              display.tone === "bad"
                ? "bg-danger-soft text-danger"
                : "bg-warning-soft text-warning"
            }`}
          >
            {statusLine}
          </p>
        )}
        <SummaryStats
          report={report}
          provenance={provenance}
          quality={quality}
        />
        <div className="mt-6 flex flex-wrap gap-x-12 gap-y-6 [&>*]:min-w-0 [&>:first-child]:flex-[1_1_22rem] [&>:nth-child(2)]:flex-[1.35_1_28rem]">
          <RunFacts provenance={provenance} quality={quality} />
          {(ledger || !!manualChecks?.length) && (
            <ReportChecks
              quality={ledger}
              manualChecks={manualChecks}
              edits={!!report?.products?.edits}
            />
          )}
        </div>
        {runManifest?.extra_inputs && onOpenSource && (
          <SavedDocuments manifest={runManifest} open={onOpenSource} />
        )}
        {report?.products?.edits && (
          <EditingFacts set={report.products.edits} provenance={provenance} />
        )}
        <StepUsageTable provenance={provenance} report={report} />
        {report && <ReviewerDecisions report={report} />}
        {runManifest?.author_note && (
          <div className="mt-6">
            <AuthorNoteSummary note={runManifest.author_note} />
          </div>
        )}
      </section>
    </div>
  );
}
