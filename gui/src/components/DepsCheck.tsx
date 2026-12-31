import { useId } from "react";
import { openExternal } from "../lib/externalLinks";
import type { DepsReport } from "../lib/settingsTypes";
import {
  PROVIDER_LABELS,
  dependencyAvailable,
  isProviderDependency,
  systemDependenciesReady,
} from "../lib/dependencyReadiness";
import {
  Button,
  Dialog,
  Notice,
  SectionHeading,
  Skeleton,
  Spinner,
} from "../ui";
import { dependencyConnectionState } from "../lib/connectionStatus";
import ConnectionPill, { StatusPill } from "./settings/ConnectionPill";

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

/** A PDF tool's state, in the same pill as a model connection. A missing one
 * is an error only when the review needs it. */
const pdfToolStatus = (dep: Dependency) =>
  dependencyAvailable(dep)
    ? ({ tone: "ok", label: "Installed" } as const)
    : ({
        tone: dep.required ? "error" : "idle",
        label: "Not installed",
      } as const);

/** How a provider connects, its version and its path, for troubleshooting. */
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
  const pdfSettingsLabel = "Settings → Reviews → PDF reading";
  // Dependency reports can use the previous names of this card.
  const hint = dep.hint
    .replace(
      /Settings → (?:(?:Reviews|Workflows) → )?PDF (?:extraction|reading)/gi,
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

/** One provider or tool: its name and state, then what to do about it. Where
 * it was found is a second line while it isn't ready, and hover text once it
 * is. */
function DependencyRow({
  dep,
  label,
  status,
  hint,
  onOpenPdfSettings,
}: {
  dep: Dependency;
  label: string;
  status: React.ReactNode;
  /** Whether to say how to set it up. */
  hint: boolean;
  onOpenPdfSettings?: () => void;
}) {
  const details = diagnostics(dep);
  // Without a version or a path there is only the kind of connection, which
  // the status already implies.
  const showDetails =
    !dependencyAvailable(dep) &&
    Boolean(dep.path || (!usesApiKey(dep) && dep.version));
  return (
    <li title={showDetails ? undefined : details} className="py-2.5">
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
        <span className="text-ui-label font-medium text-ink">{label}</span>
        {status}
      </div>
      {hint && dep.hint && (
        <p className="mt-1 text-ui-meta text-ink-muted">
          <DependencyHint dep={dep} onOpenPdfSettings={onOpenPdfSettings} />
        </p>
      )}
      {showDetails && (
        <p className="mt-1 break-words text-ui-meta text-ink-muted">
          {details}
        </p>
      )}
    </li>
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
  const modelsTitleId = useId();
  const pdfTitleId = useId();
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
      ? "Model access and PDF reading need attention."
      : !modelAccessReady
        ? system
          ? "Connect at least one provider in Settings → Models."
          : "Check the required model connections in Settings → Models."
        : bundledPdfUnavailable
          ? "Bundled PDF tools are unavailable. Reinstall Pipeline."
          : !pdfReady
            ? "Required PDF tools are missing."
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
    <Dialog
      open
      onClose={onDismiss}
      title={system ? "Setup check" : "Ready to review?"}
      description={
        checking ? (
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
        )
      }
      bodyClassName="space-y-5"
      footer={
        <>
          {hasBlockers && !checking && (
            <p className="mr-auto text-ui-label text-danger">
              {blockerMessage}
            </p>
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
        </>
      }
    >
      {failed ? (
        <Notice
          tone="error"
          role="alert"
          className="[overflow-wrap:anywhere]"
          action={
            onRetry && (
              <Button size="sm" onClick={onRetry}>
                Retry
              </Button>
            )
          }
        >
          {error}
        </Notice>
      ) : (
        <>
          <section aria-labelledby={modelsTitleId} aria-busy={checking}>
            <SectionHeading level={3} look="label" id={modelsTitleId}>
              Model access
            </SectionHeading>
            {report && !modelAccessReady && (
              <p className="mt-1 text-ui-meta text-ink-muted">
                {system
                  ? "One connected provider is enough to get started."
                  : "Each provider this review uses needs a subscription or API key."}
              </p>
            )}
            {report ? (
              <ul className="mt-1 divide-y divide-line">
                {visibleProviders.map((dep) => (
                  <DependencyRow
                    key={dep.name}
                    dep={dep}
                    label={PROVIDER_LABELS[dep.name]}
                    status={
                      <ConnectionPill state={dependencyConnectionState(dep)} />
                    }
                    hint={dep.required && !dependencyAvailable(dep)}
                  />
                ))}
              </ul>
            ) : (
              <Skeleton
                label="Checking model access"
                lines={2}
                className="mt-2"
              />
            )}
          </section>

          <section aria-labelledby={pdfTitleId} aria-busy={checking}>
            <SectionHeading level={3} look="label" id={pdfTitleId}>
              PDF reading
            </SectionHeading>
            {report ? (
              <ul className="mt-1 divide-y divide-line">
                {bundledPdfUnavailable && (
                  <li className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 py-2.5">
                    <span className="text-ui-label font-medium text-ink">
                      Bundled PDF tools
                    </span>
                    <StatusPill tone="error" label="Not installed" />
                  </li>
                )}
                {pdfDeps.filter(visible).map((dep) => (
                  <DependencyRow
                    key={dep.name}
                    dep={dep}
                    label={dependencyLabel(dep)}
                    status={<StatusPill {...pdfToolStatus(dep)} />}
                    hint={!dependencyAvailable(dep)}
                    onOpenPdfSettings={onOpenPdfSettings}
                  />
                ))}
              </ul>
            ) : (
              <Skeleton label="Checking PDF tools" lines={2} className="mt-2" />
            )}
          </section>
        </>
      )}
    </Dialog>
  );
}
