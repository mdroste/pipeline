import { useEffect, useId, useRef } from "react";
import useModalDialog from "../../hooks/useModalDialog";
import type { DepsReport } from "../../lib/settingsTypes";
import { Badge, Button, IconButton } from "../../ui";
import { Icon } from "../../ui/icons";
import ConnectionsStep from "./ConnectionsStep";
import ReadyStep from "./ReadyStep";
import {
  connectionRows,
  fullParserInstalled,
  pdfMethodStatus,
  readyConnections,
  type Tone,
} from "./guide";
import type { GuideStatus } from "./useGuideStatus";

export const GET_STARTED_STEPS = ["Connect a model", "You’re ready"] as const;

/** Where each step stands, for its pill: the same tones as its rows. */
function stepTones(
  status: GuideStatus,
  dependencies: DepsReport | null,
  dependenciesLoading: boolean,
): [Tone, Tone] {
  const rows = connectionRows({
    dependencies,
    dependenciesLoading,
    account: status.account,
    accountError: status.accountError,
    apiCheck: status.apiCheck,
    settings: status.settings,
  });
  const model: Tone = readyConnections(rows).length
    ? "ok"
    : rows.some((row) => row.state === "checking")
      ? "idle"
      : "attention";
  const pdf = pdfMethodStatus({
    settings: status.settings,
    parserInstalled:
      status.parserInstalled ?? fullParserInstalled(dependencies),
  });
  return [model, model === "ok" && pdf.tone === "ok" ? "ok" : pdf.tone];
}

const TONE_WORDS: Record<Tone, string> = {
  ok: "done",
  attention: "needs setup",
  error: "has a problem",
  idle: "",
};

export interface GetStartedSheetProps {
  status: GuideStatus;
  step: number;
  onStepChange: (step: number) => void;
  dependencies: DepsReport | null;
  dependenciesLoading: boolean;
  onCheckDependencies: () => void;
  onClose: () => void;
  onOpenConnections: (target?: string) => void;
  onOpenPdfSettings: () => void;
  onOpenExampleReview: () => void;
  onOpenExampleProject: () => void;
  onNewReview: () => void;
  onNewProject: () => void;
}

/**
 * First-run guide in two steps: connect a model in place, then see what is
 * ready (PDF reading, research tools) with an action on each row, and the two
 * examples that need no setup. It signs in to ChatGPT and saves API keys in
 * place, installs the optional Full Parser when asked, and links to Settings
 * for everything else; it saves no other settings.
 */
export default function GetStartedSheet(props: GetStartedSheetProps) {
  const { status, onStepChange, onClose } = props;
  const last = GET_STARTED_STEPS.length - 1;
  const step = Math.min(Math.max(props.step, 0), last);
  const titleId = useId();
  const descriptionId = useId();
  const headingId = useId();
  const dialogRef = useModalDialog<HTMLDivElement>(onClose, true, true);
  const tones = stepTones(
    status,
    props.dependencies,
    props.dependenciesLoading,
  );
  const previousStep = useRef(step);
  useEffect(() => {
    if (previousStep.current === step) return;
    previousStep.current = step;
    document.getElementById(headingId)?.focus();
  }, [step, headingId]);

  return (
    <div
      data-testid="get-started"
      className="fixed inset-0 z-ui-dialog flex items-center justify-center bg-scrim p-2 sm:p-6"
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descriptionId}
        tabIndex={-1}
        className="ui-overlay-frame flex max-h-[calc(100vh-1rem)] w-full max-w-2xl flex-col overflow-hidden outline-none sm:max-h-[calc(100vh-3rem)]"
      >
        <header className="shrink-0 border-b border-line px-4 pb-3 pt-4 sm:px-5">
          <div className="flex items-start gap-3">
            <div className="min-w-0 flex-1">
              <h2 id={titleId} className="text-ui-title font-semibold">
                Get started with Pipeline
              </h2>
              <p
                id={descriptionId}
                className="mt-0.5 text-ui-label text-ink-muted"
              >
                Connect one model account to run reviews and conversations.
              </p>
            </div>
            <IconButton label="Close setup guide" onClick={onClose}>
              <Icon name="close" className="h-4 w-4" />
            </IconButton>
          </div>
          <ol aria-label="Setup steps" className="mt-3 flex flex-wrap gap-1.5">
            {GET_STARTED_STEPS.map((label, index) => (
              <li key={label}>
                <button
                  type="button"
                  aria-current={index === step ? "step" : undefined}
                  onClick={() => onStepChange(index)}
                  className={`flex items-center gap-1.5 rounded-ui-sm px-2.5 py-1 text-ui-label font-medium ${
                    index === step
                      ? "bg-line text-ink"
                      : "bg-sunken text-ink-muted hover:text-ink"
                  }`}
                >
                  <span aria-hidden="true">
                    {tones[index] === "ok" ? (
                      <Icon name="check" className="h-3.5 w-3.5" />
                    ) : (
                      <Badge kind={tones[index]} label="" />
                    )}
                  </span>
                  {index + 1}. {label}
                  {TONE_WORDS[tones[index]] && (
                    <span className="sr-only">
                      {`, ${TONE_WORDS[tones[index]]}`}
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ol>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4 sm:px-5">
          {step === 0 ? (
            <ConnectionsStep
              dependencies={props.dependencies}
              dependenciesLoading={props.dependenciesLoading}
              onCheckDependencies={props.onCheckDependencies}
              onOpenConnections={props.onOpenConnections}
              onOpenExampleReview={props.onOpenExampleReview}
              status={status}
              headingId={headingId}
            />
          ) : (
            <ReadyStep
              dependencies={props.dependencies}
              dependenciesLoading={props.dependenciesLoading}
              status={status}
              onStepChange={onStepChange}
              onCheckDependencies={props.onCheckDependencies}
              onOpenPdfSettings={props.onOpenPdfSettings}
              onOpenExampleReview={props.onOpenExampleReview}
              onOpenExampleProject={props.onOpenExampleProject}
              onNewReview={props.onNewReview}
              onNewProject={props.onNewProject}
              headingId={headingId}
            />
          )}
        </div>

        <footer className="ui-overlay-footer !mt-0 shrink-0 items-center border-t border-line px-4 py-3 sm:px-5">
          {step < last && (
            <Button variant="link" onClick={onClose}>
              Skip for now
            </Button>
          )}
          {step > 0 && (
            <Button onClick={() => onStepChange(step - 1)}>Back</Button>
          )}
          <span className="ml-auto" />
          <Button
            variant="primary"
            data-autofocus
            onClick={step === last ? onClose : () => onStepChange(step + 1)}
          >
            {step === last ? "Done" : `Next: ${GET_STARTED_STEPS[step + 1]}`}
          </Button>
        </footer>
      </div>
    </div>
  );
}
