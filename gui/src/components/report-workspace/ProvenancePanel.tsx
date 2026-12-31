/** The Details tab: how the review was set up and what it used, the automatic
 * checks, time and usage by step, and what became of each reviewer comment.
 * The report header above already names the document and its status. */
import AuthorNoteSummary from "../AuthorNoteSummary";
import { useArtifactLabels } from "../report-viewer/artifactLabels";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import Notice from "../../ui/Notice";
import { copyText } from "../../lib/clipboard";
import type { RunManifest } from "../../lib/artifactTypes";
import { fileName } from "../../lib/format";
import { isUnrecordedModelLabel } from "../../lib/modelChoice";
import { fmtTokens } from "../../lib/consolePresentation";
import { formatRunDuration, type RunProvenance } from "../../lib/runProvenance";
import {
  reportStatusDisplay,
  reportStatusSentence,
} from "../../lib/reportPresentation";
import { runModels } from "../../lib/stepUsageTable";
import { dateTimeLabel } from "../../lib/time";
import type { PipelineReport, ReportQuality } from "../../lib/reviewTypes";
import { DetailHeading } from "./DetailParts";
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
            tooltip="Open in Sources"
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
        <Icon name="copy" />
      </IconButton>
    </span>
  );
}

/** Who chose the models no step reported: "Claude Code", for example. */
function modelChoosers({ usage }: RunProvenance): string {
  const names = usage
    .filter(({ model }) => isUnrecordedModelLabel(model))
    .map(({ model }) => model.split("’s choice")[0])
    .map((name) =>
      /^(?:Provider|Local server)$/.test(name)
        ? `the ${name.toLowerCase()}`
        : name,
    );
  return [...new Set(names)].join(" or ");
}

function ReviewFacts({
  report,
  provenance,
  quality,
}: {
  report?: PipelineReport;
  provenance: RunProvenance;
  quality?: ReportQuality;
}) {
  const { lines, usesProviderDefault } = runModels(provenance);
  const comments = report?.products?.findings?.paper_review?.comments?.length;
  const { input_tokens: input, output_tokens: output } = provenance.totals;
  return (
    <section aria-labelledby="report-review-heading" className="min-w-0">
      <DetailHeading id="report-review-heading">Review</DetailHeading>
      <Facts>
        <Fact label="Workflow">{provenance.workflow}</Fact>
        {provenance.authors.length > 0 && (
          <Fact label="Authors">{provenance.authors.join(", ")}</Fact>
        )}
        <Fact label="Started">
          {dateTimeLabel(provenance.started) || provenance.started || "—"}
        </Fact>
        {!!provenance.duration_secs && (
          <Fact label="Duration">
            {formatRunDuration(provenance.duration_secs)}
          </Fact>
        )}
        <Fact label={lines.length > 1 ? "Models" : "Model"}>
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
              Some steps ran on a model {modelChoosers(provenance)} chose and
              did not report.
            </div>
          )}
        </Fact>
        {input + output > 0 && (
          <Fact label="Tokens">
            {fmtTokens(input)} input · {fmtTokens(output)} output
          </Fact>
        )}
        {!!comments && (
          <Fact label="Reviewer comments">{comments} before combining</Fact>
        )}
        <Fact label="Review ID">
          {provenance.run_id ? (
            <Copyable
              value={provenance.run_id}
              label="Copy review ID"
              what="review ID"
            />
          ) : (
            "Unsaved"
          )}
        </Fact>
        {quality && quality.schema_version > 0 && (
          <Fact label="Reproducibility">
            {quality.reproducibility_hash ? (
              <Copyable
                value={quality.reproducibility_hash}
                label="Copy reproducibility hash"
                what="reproducibility hash"
              />
            ) : (
              "Unavailable"
            )}
          </Fact>
        )}
      </Facts>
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
          <Notice
            variant="inline"
            tone={display.tone === "bad" ? "error" : "warning"}
            className="mb-5"
          >
            {statusLine}
          </Notice>
        )}
        <div className="flex flex-wrap gap-x-12 gap-y-6 [&>*]:min-w-0 [&>:first-child]:flex-[1_1_22rem] [&>:nth-child(2)]:flex-[1.35_1_28rem]">
          <ReviewFacts
            report={report}
            provenance={provenance}
            quality={quality}
          />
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
