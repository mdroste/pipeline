import { useId } from "react";
import { openExternal } from "../lib/externalLinks";
import type { DepsReport } from "../lib/settingsTypes";
import {
  PROVIDER_LABELS,
  dependencyAvailable,
  isProviderDependency,
  systemDependenciesReady,
} from "../lib/dependencyReadiness";
import useModalDialog from "../hooks/useModalDialog";
import { Button, Notice, Skeleton, Spinner } from "../ui";
import { dependencyConnectionState } from "../lib/connectionStatus";
import ConnectionPill, { StatusPill } from "./settings/ConnectionPill";
import ReportIssueLink from "./ReportIssueLink";

interface Props {
  /** The latest result, kept on screen while a newer check runs. */
  report: DepsReport | null;
  scope?: "system" | "review";
  checking?: boolean;
  error?: string | null;
  onRetry?: () => void;
  onDismiss: () => void;
  onOpenModels?: (targetId?: string) => void;
  onOpenPdfSettings?: () => void;
}

type Dependency = DepsReport["deps"][number];

const BUNDLED_PDF_DEPENDENCIES = new Set(["pdftoppm", "pdftotext"]);

const HIDDEN_DEPENDENCIES = new Set([
  "Local LLM server",
  "PDF extractor configuration",
  ...BUNDLED_PDF_DEPENDENCIES,
]);

/** Names researchers see; the report's names stay identifiers. */
const DEPENDENCY_LABELS: Record<string, string> = {
  "PaddleOCR-VL Full Parser": "Full Parser",
};
const FULL_PARSER = "PaddleOCR-VL Full Parser";
const dependencyLabel = (dep: Dependency) =>
  DEPENDENCY_LABELS[dep.name] ?? dep.name;

// API-mode providers report "direct API" in place of a CLI version.
const usesApiKey = (dep: Dependency) => dep.version === "direct API";

const openSetupGuide = (
  event: React.MouseEvent<HTMLAnchorElement>,
  url: string,
) => {
  event.preventDefault();
  void openExternal(url).then((failed) => {
    if (failed)
      console.warn("Unable to open dependency setup guide:", failed.cause);
  });
};

/** A PDF tool's state, in the same pill as a model connection. The Full
 * Parser is required only when a review was set to use it. */
const pdfToolStatus = (dep: Dependency) =>
  dependencyAvailable(dep)
    ? ({ tone: "ok", label: "Installed" } as const)
    : dep.required
      ? ({ tone: "error", label: "Required" } as const)
      : dep.name === FULL_PARSER
        ? ({ tone: "idle", label: "Recommended" } as const)
        : ({ tone: "idle", label: "Optional" } as const);

/** How a provider connects, its version and path stay available as a
 * tooltip for troubleshooting. */
const diagnostics = (dep: Dependency) =>
  [
    isProviderDependency(dep) &&
      dep.name !== "Local LLM server" &&
      (usesApiKey(dep) ? "API key" : "Subscription"),
    !usesApiKey(dep) && dep.version,
    dep.path,
  ]
    .filter(Boolean)
    .join(" · ") || undefined;

const linkClass = "font-medium underline underline-offset-2 hover:text-ink";

function DependencyHint({
  dep,
  onOpenPdfSettings,
}: {
  dep: Dependency;
  onOpenPdfSettings?: () => void;
}) {
  const pdfSettingsLabel = "Settings → Reviews → PDF extraction";
  // Older dependency reports use the previous Settings navigation labels.
  const hint = dep.hint
    .replace(
      /Settings → (?:(?:Reviews|Workflows) → )?PDF extraction/gi,
      pdfSettingsLabel,
    )
    .replace(/PaddleOCR-VL Full Parser/g, "the Full Parser");
  const pdfSettingsIndex = hint.indexOf(pdfSettingsLabel);
  const linksToPdfSettings =
    dep.name === FULL_PARSER &&
    pdfSettingsIndex >= 0 &&
    Boolean(onOpenPdfSettings);

  return (
    <>
      {linksToPdfSettings ? (
        <>
          {hint.slice(0, pdfSettingsIndex)}
          <a
            href="#paddleocr-local-engine"
            onClick={(event) => {
              event.preventDefault();
              onOpenPdfSettings?.();
            }}
            className={linkClass}
          >
            {pdfSettingsLabel}
          </a>
          {hint.slice(pdfSettingsIndex + pdfSettingsLabel.length)}
        </>
      ) : (
        hint
      )}
      {dep.help_url && (
        <>
          {" "}
          <a
            href={dep.help_url}
            onClick={(event) => openSetupGuide(event, dep.help_url!)}
            className={linkClass}
          >
            Official installation guide
          </a>
          .
        </>
      )}
    </>
  );
}

function ProviderTile({ dep }: { dep: Dependency }) {
  return (
    <li
      title={diagnostics(dep)}
      className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 rounded-ui-md border border-line px-3 py-2"
    >
      <span className="text-ui-label font-medium text-ink">
        {PROVIDER_LABELS[dep.name]}
      </span>
      <ConnectionPill state={dependencyConnectionState(dep)} />
    </li>
  );
}

function DependencyRow({
  dep,
  onOpenPdfSettings,
}: {
  dep: Dependency;
  onOpenPdfSettings?: () => void;
}) {
  const available = dependencyAvailable(dep);
  const status = pdfToolStatus(dep);

  return (
    <div title={diagnostics(dep)} className="px-3 py-2.5 text-sm">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className="font-medium text-ink">{dependencyLabel(dep)}</span>
        <StatusPill tone={status.tone} label={status.label} />
      </div>
      {dep.hint && !available && (
        <p className="mt-1 text-xs leading-5 text-ink-muted">
          <DependencyHint dep={dep} onOpenPdfSettings={onOpenPdfSettings} />
        </p>
      )}
    </div>
  );
}

function SectionStatus({
  ready,
  checking,
}: {
  ready: boolean;
  checking: boolean;
}) {
  return checking ? (
    <StatusPill tone="idle" label="Checking" className="shrink-0" />
  ) : ready ? (
    <StatusPill tone="ok" label="Ready" className="shrink-0" />
  ) : (
    <StatusPill tone="error" label="Needs attention" className="shrink-0" />
  );
}

export default function DepsCheck({
  report,
  scope = "review",
  checking: checkRunning = false,
  error,
  onRetry,
  onDismiss,
  onOpenPdfSettings,
  onOpenModels,
}: Props) {
  const titleId = useId();
  const descriptionId = useId();
  const modelsTitleId = useId();
  const pdfTitleId = useId();
  const dialogRef = useModalDialog<HTMLDivElement>(onDismiss);
  // The window opens before the first result arrives, so an empty report with
  // no error means a check is still on its way.
  const checking = checkRunning || (!report && !error);
  const failed = !report && !checking;
  const deps = report?.deps ?? [];
  const providerDeps = deps.filter(isProviderDependency);
  const system = scope === "system";
  const modelAccessReady = system
    ? providerDeps.some(dependencyAvailable)
    : providerDeps.every((dep) => !dep.required || dependencyAvailable(dep));
  const pdfDeps = deps.filter((dep) => !isProviderDependency(dep));
  const visible = (dep: Dependency) =>
    !HIDDEN_DEPENDENCIES.has(dep.name) ||
    (dep.required &&
      !dependencyAvailable(dep) &&
      !BUNDLED_PDF_DEPENDENCIES.has(dep.name));
  const visibleProviders = providerDeps
    .filter((dep) => visible(dep) || (system && dependencyAvailable(dep)))
    .map((dep) => (system ? { ...dep, required: !modelAccessReady } : dep));
  // Unused providers that are not set up need no remedy here.
  const providerTargets: Record<string, string> = {
    "Claude CLI": "anthropic-provider",
    "Codex CLI": "openai-provider",
    "ChatGPT (reviews)": "openai-provider",
    "Google API": "google-provider",
    "Local LLM server": "local-provider",
  };
  const missingProvider = visibleProviders.find(
    (dep) => dep.required && !dependencyAvailable(dep),
  );
  const providerProblems = visibleProviders.filter(
    (dep) => dep.required && !dependencyAvailable(dep) && dep.hint,
  );
  const bundledPdfUnavailable = deps.some(
    (dep) =>
      BUNDLED_PDF_DEPENDENCIES.has(dep.name) &&
      dep.required &&
      !dependencyAvailable(dep),
  );
  const pdfReady =
    !bundledPdfUnavailable &&
    pdfDeps.every((dep) => !dep.required || dependencyAvailable(dep));
  const hasBlockers = report
    ? !(system ? systemDependenciesReady(report) : report.ready)
    : false;
  const blockerMessage =
    !modelAccessReady && !pdfReady
      ? "Model access and PDF parsing need attention."
      : !modelAccessReady
        ? system
          ? "Connect at least one provider in Settings → Models."
          : "Check the required model connections in Settings → Models."
        : bundledPdfUnavailable
          ? "Bundled PDF tools are unavailable. Reinstall Pipeline."
          : !pdfReady
            ? "Required PDF parsing tools are missing."
            : "Pipeline is not ready to run a review.";

  const parserMissing = pdfDeps.some(
    (dep) =>
      dep.name === FULL_PARSER && dep.required && !dependencyAvailable(dep),
  );
  const fix =
    !hasBlockers || checking
      ? null
      : !modelAccessReady && onOpenModels
        ? {
            label: "Open model settings",
            run: () =>
              onOpenModels(
                missingProvider
                  ? providerTargets[missingProvider.name]
                  : undefined,
              ),
          }
        : parserMissing && onOpenPdfSettings
          ? { label: "Install Full Parser", run: onOpenPdfSettings }
          : null;

  return (
    <div
      data-testid="dependencies-modal"
      className="fixed inset-0 z-ui-dialog flex items-center justify-center bg-scrim p-4"
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descriptionId}
        tabIndex={-1}
        className="ui-overlay-frame max-h-[calc(100vh-2rem)] w-full max-w-xl overflow-y-auto p-5"
      >
        <h2 id={titleId} className="text-ui-title font-semibold text-ink">
          {system ? "Setup check" : "Ready to review?"}
        </h2>
        <p id={descriptionId} className="mt-1 text-sm text-ink-muted">
          {checking ? (
            <Spinner inline label="Checking setup…" />
          ) : failed ? (
            "Couldn’t finish checking setup."
          ) : hasBlockers ? (
            system ? (
              "Complete the highlighted setup to get started."
            ) : (
              "Complete the highlighted setup before running this review."
            )
          ) : (
            "Models and document tools are ready."
          )}
        </p>

        {failed ? (
          <Notice
            tone="error"
            role="alert"
            className="mt-5 [overflow-wrap:anywhere]"
            action={
              onRetry && (
                <Button size="sm" onClick={onRetry}>
                  Retry
                </Button>
              )
            }
          >
            {error}
            <ReportIssueLink />
          </Notice>
        ) : (
          <div className="mt-5 space-y-4">
            <section
              aria-labelledby={modelsTitleId}
              aria-busy={checking}
              className="overflow-hidden rounded-ui-md border border-line"
            >
              <div className="flex items-start justify-between gap-4 border-b border-line bg-sunken px-3.5 py-3">
                <div>
                  <h3
                    id={modelsTitleId}
                    className="text-sm font-semibold text-ink"
                  >
                    Model access
                  </h3>
                  <p className="mt-0.5 text-xs leading-5 text-ink-muted">
                    {system
                      ? "One connected provider is enough to get started."
                      : "Each provider this review uses needs a subscription or API key."}
                  </p>
                </div>
                <SectionStatus ready={modelAccessReady} checking={checking} />
              </div>
              <div className="p-3">
                {report ? (
                  <ul className="grid grid-cols-[repeat(auto-fit,minmax(8.5rem,1fr))] gap-2">
                    {visibleProviders.map((dep) => (
                      <ProviderTile key={dep.name} dep={dep} />
                    ))}
                  </ul>
                ) : (
                  <Skeleton label="Checking model access" lines={2} />
                )}
                {providerProblems.map((dep) => {
                  const label = PROVIDER_LABELS[dep.name];
                  return (
                    <p
                      key={dep.name}
                      className="mt-2 text-xs leading-5 text-ink-muted"
                    >
                      {!dep.hint.includes(label) && (
                        <>
                          <span className="font-medium text-ink">
                            {label}:
                          </span>{" "}
                        </>
                      )}
                      <DependencyHint dep={dep} />
                    </p>
                  );
                })}
              </div>
            </section>

            <section
              aria-labelledby={pdfTitleId}
              aria-busy={checking}
              className="overflow-hidden rounded-ui-md border border-line"
            >
              <div className="flex items-start justify-between gap-4 border-b border-line bg-sunken px-3.5 py-3">
                <div>
                  <h3
                    id={pdfTitleId}
                    className="text-sm font-semibold text-ink"
                  >
                    PDF parsing
                  </h3>
                  <p className="mt-0.5 text-xs leading-5 text-ink-muted">
                    Tools for reading PDF inputs.
                  </p>
                </div>
                <SectionStatus ready={pdfReady} checking={checking} />
              </div>
              {report ? (
                <div className="divide-y divide-line">
                  {pdfDeps.filter(visible).map((dep) => (
                    <DependencyRow
                      key={dep.name}
                      dep={dep}
                      onOpenPdfSettings={onOpenPdfSettings}
                    />
                  ))}
                </div>
              ) : (
                <Skeleton
                  label="Checking PDF parsing"
                  lines={2}
                  className="p-3"
                />
              )}
            </section>
          </div>
        )}

        <div className="mt-5 flex flex-wrap items-center justify-end gap-2 border-t border-line pt-4">
          {hasBlockers && !checking && (
            <p className="mr-auto text-sm text-danger">{blockerMessage}</p>
          )}
          {/* When something blocks the review, the way to fix it is the main
              button and walking away is the quiet one. */}
          <Button
            onClick={onDismiss}
            data-testid="dependencies-dismiss"
            data-autofocus={fix ? undefined : true}
            variant={fix ? "default" : "primary"}
          >
            {fix ? "Not now" : "Close"}
          </Button>
          {fix && (
            <Button variant="primary" data-autofocus onClick={fix.run}>
              {fix.label}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
