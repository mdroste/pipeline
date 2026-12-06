import type { DepsReport } from "../../lib/settingsTypes";
import { Badge, Button } from "../../ui";
import EnginesPanel from "../EnginesPanel";
import { bundledPdfTools, fullParserInstalled, pdfMethodStatus } from "./guide";
import type { GuideStatus } from "./useGuideStatus";

const METHODS = [
  {
    name: "Full Parser",
    where: "On this computer",
    use: "Keeps equations, tables, and reading order. Needs about 4 GB of disk space.",
  },
  {
    name: "Your selected model",
    where: "Sent to your provider",
    use: "Reads the PDF in batches, which uses model calls and may add API charges.",
  },
  {
    name: "pdftotext",
    where: "On this computer",
    use: "Bundled and fast, but it loses page layout and usually loses equations.",
  },
] as const;

/**
 * How reviews will read PDFs, with the Full Parser's installer in place. The
 * method itself is chosen in Settings; this step never saves settings.
 */
export default function PdfStep({
  dependencies,
  onCheckDependencies,
  onOpenPdfSettings,
  status,
  headingId,
}: {
  dependencies: DepsReport | null;
  onCheckDependencies: () => void;
  onOpenPdfSettings: () => void;
  status: GuideStatus;
  headingId: string;
}) {
  const current = pdfMethodStatus({
    settings: status.settings,
    parserInstalled:
      status.parserInstalled ?? fullParserInstalled(dependencies),
  });

  return (
    <section aria-labelledby={headingId} className="space-y-4">
      <div>
        <h3
          id={headingId}
          tabIndex={-1}
          className="text-ui-body font-semibold outline-none"
        >
          Reading PDFs
        </h3>
        <p className="mt-1 text-ui-label text-ink-muted">
          Before reviewers see a PDF, Pipeline turns it into text. How well that
          goes decides whether they can check your equations and tables. LaTeX
          and Word files are read directly.
        </p>
      </div>

      <div
        role="status"
        className="flex items-start gap-3 rounded-ui-md bg-sunken px-3 py-2.5"
      >
        <span aria-hidden="true" className="mt-1.5">
          <Badge kind={current.tone} label="" />
        </span>
        <div className="min-w-0 flex-1 text-ui-label">
          <p>
            {current.checking ? (
              "Checking how reviews read PDFs…"
            ) : (
              <>
                Reviews read PDFs with{" "}
                <span className="font-medium">{current.method}</span>.
              </>
            )}
          </p>
          {!current.checking && (
            <p className="mt-0.5 text-ui-meta text-ink-muted">
              {current.detail}
            </p>
          )}
        </div>
      </div>

      <ul aria-label="Ways to read a PDF" className="space-y-1.5">
        {METHODS.map((method) => (
          <li key={method.name} className="text-ui-label">
            <span className="font-medium">{method.name}</span>
            <span className="text-ink-muted"> · {method.where}. </span>
            <span className="text-ink-muted">{method.use}</span>
          </li>
        ))}
      </ul>

      {bundledPdfTools(dependencies) === "missing" && (
        <p role="alert" className="text-ui-label text-danger">
          Pipeline's bundled PDF tools are missing, so no method can read PDFs.
          Reinstall Pipeline.
        </p>
      )}

      <EnginesPanel
        allowUninstall={false}
        onSystemChange={onCheckDependencies}
        onEngineStatusChange={status.onEngineStatusChange}
      />

      <p className="text-ui-meta text-ink-muted">
        With the Automatic method, reviews use the Full Parser as soon as it's
        installed. You can still choose a different method for a single review.{" "}
        <Button variant="link" onClick={onOpenPdfSettings}>
          PDF settings
        </Button>
      </p>
    </section>
  );
}
