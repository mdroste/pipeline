// Sources for a report with no saved run: extracted text, the document
// overview and each step's output. A compact view is the source pane beside
// the findings and shows only the extracted text.
import Notice from "../../ui/Notice";
import PaneToolbar from "../../ui/PaneToolbar";
import { useEffect, useMemo, useState, type ComponentType } from "react";
import type {
  ArtifactSelectionRequest,
  SourceReturn,
} from "../../lib/artifactTypes";
import {
  renderSpecialistMarkdown,
  renderStructuredMarkdown,
} from "../../lib/issues";
import { reviewStepLabel } from "../../lib/autoReview";
import { renderSurvey } from "../../lib/surveyMarkdown";
import type { PipelineReport } from "../../lib/reviewTypes";
import type { QuoteRequest } from "../report-viewer/quoteHighlight";
import {
  BackButton,
  QuoteBar,
  SourceTitle,
} from "../artifact-explorer/SourceBars";
import {
  SourceReader,
  SourceReading,
  SourceReadingButtons,
} from "../artifact-explorer/SourceReading";
import SourceRow from "../artifact-explorer/SourceRow";

const pageHeading = (page: number) => `Page ${page}`;

/** Whether extracted text has the page headings an evidence link can jump to. */
export function hasPageHeadings(extractedText?: string): boolean {
  return /^#{1,6} Page \d+\s*$/m.test(extractedText ?? "");
}

export default function LocalSources({
  ReportViewer,
  extractedText,
  report,
  selectionRequest = null,
  compact = false,
  returnTo = null,
}: {
  ReportViewer: ComponentType<{
    markdown: string;
    initialContentsOpen?: boolean;
    scrollRequest?: { key: number; heading: string } | null;
    highlightQuote?: QuoteRequest | null;
    onQuoteResult?: (found: boolean) => void;
  }>;
  extractedText: string;
  report: PipelineReport;
  selectionRequest?: ArtifactSelectionRequest | null;
  compact?: boolean;
  returnTo?: SourceReturn | null;
}) {
  const options = [
    { id: "extracted", label: "Extracted text", markdown: extractedText },
    {
      id: "orientation",
      label: "Document overview",
      markdown: renderSurvey(report.orientation),
    },
    ...report.step_outputs.map((step) => ({
      id: `step:${step.step_id}`,
      label: reviewStepLabel(step.step_id, step.step_label),
      // Specialist findings artifacts render back to their readable referee
      // form; other structured artifacts get a generic schema-aware view.
      // The raw JSON stays inspectable in the artifact explorer.
      markdown:
        step.rendered_markdown ??
        renderSpecialistMarkdown(step.raw_text) ??
        (step.structured_json
          ? renderStructuredMarkdown(step.raw_text)
          : null) ??
        step.raw_text,
    })),
  ];
  const [selected, setSelected] = useState(options[0]?.id ?? "");
  const active = options.find((option) => option.id === selected) ?? options[0];
  const requestedPage = selectionRequest?.page;

  const pageMissing =
    !!requestedPage &&
    !new RegExp(`^#{1,6} ${pageHeading(requestedPage)}\\s*$`, "m").test(
      extractedText,
    );

  useEffect(() => {
    if (requestedPage) setSelected("extracted");
  }, [requestedPage, selectionRequest?.key]);

  // One request object per request, so re-rendering does not repeat it.
  const requestKey = selectionRequest?.key;
  const extractedActive = active?.id === "extracted";
  const scrollRequest = useMemo(
    () =>
      requestedPage && requestKey !== undefined && extractedActive
        ? { key: requestKey, heading: pageHeading(requestedPage) }
        : null,
    [requestedPage, requestKey, extractedActive],
  );
  const requestedQuote = selectionRequest?.quote?.trim();
  const highlightQuote = useMemo(
    () =>
      requestedQuote && requestKey !== undefined && extractedActive
        ? { key: requestKey, quote: requestedQuote }
        : null,
    [requestedQuote, requestKey, extractedActive],
  );
  const [quoteFound, setQuoteFound] = useState<{
    key: number;
    found: boolean;
  } | null>(null);

  return (
    <SourceReading>
      <div className="flex h-full min-h-0">
        <nav
          hidden={compact}
          aria-label="Sources"
          className="w-56 shrink-0 overflow-y-auto border-r border-line p-2.5"
        >
          <ul className="space-y-0.5">
            {options.map((option) => (
              <SourceRow
                key={option.id}
                label={option.label}
                selected={option.id === active?.id}
                onClick={() => setSelected(option.id)}
              />
            ))}
          </ul>
        </nav>
        <div className="flex min-w-0 flex-1 flex-col">
          {!compact && (
            <PaneToolbar>
              {returnTo && (
                <BackButton
                  label={returnTo.label}
                  onClick={returnTo.onReturn}
                />
              )}
              <SourceTitle>{active?.label}</SourceTitle>
              <SourceReadingButtons />
            </PaneToolbar>
          )}
          {pageMissing && active?.id === "extracted" && (
            <Notice
              role="status"
              tone="warning"
              className="shrink-0 rounded-none border-x-0 border-t-0"
            >
              Page {requestedPage} is not in the extracted text.
            </Notice>
          )}
          {highlightQuote && (
            <QuoteBar
              quote={highlightQuote.quote}
              found={
                quoteFound?.key === highlightQuote.key ? quoteFound.found : null
              }
            />
          )}
          <div className="min-h-0 flex-1">
            {active && (
              <SourceReader>
                <ReportViewer
                  key={active.id}
                  markdown={active.markdown}
                  initialContentsOpen={false}
                  scrollRequest={scrollRequest}
                  highlightQuote={highlightQuote}
                  onQuoteResult={(found) =>
                    highlightQuote &&
                    setQuoteFound({ key: highlightQuote.key, found })
                  }
                />
              </SourceReader>
            )}
          </div>
        </div>
      </div>
    </SourceReading>
  );
}
