import { useEffect, useId, useRef } from "react";
import type { DepsReport } from "../../lib/settingsTypes";
import { Button, Dialog } from "../../ui";
import { Icon } from "../../ui/icons";
import ConnectionsStep from "./ConnectionsStep";
import ReadyStep from "./ReadyStep";
import { setupSummary, type Tone } from "./guide";
import type { GuideStatus } from "./useGuideStatus";

export const GET_STARTED_STEPS = ["Connect a model", "Setup summary"] as const;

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
  const headingId = useId();
  const summary = setupSummary({
    dependencies: props.dependencies,
    dependenciesLoading: props.dependenciesLoading,
    account: status.account,
    accountError: status.accountError,
    apiCheck: status.apiCheck,
    settings: status.settings,
    parserInstalled: status.parserInstalled,
    parserDamaged: status.parserDamaged,
  });
  const tones = [summary.model.tone, summary.summaryTone];
  const previousStep = useRef(step);
  useEffect(() => {
    if (previousStep.current === step) return;
    previousStep.current = step;
    document.getElementById(headingId)?.focus();
  }, [step, headingId]);

  return (
    <Dialog
      open
      onClose={onClose}
      size="lg"
      title="Get started with Pipeline"
      closeButton
      closeLabel="Close setup guide"
      inertBackground
      toolbar={
        <ol aria-label="Setup steps" className="flex flex-wrap gap-1.5">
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
                {tones[index] === "ok" && <Icon size="sm" name="check" />}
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
      }
      footer={
        <>
          {step < last && (
            <Button variant="link" className="mr-auto" onClick={onClose}>
              Skip for now
            </Button>
          )}
          {step > 0 && (
            <Button className="mr-auto" onClick={() => onStepChange(step - 1)}>
              Back
            </Button>
          )}
          <Button
            variant="primary"
            data-autofocus
            onClick={step === last ? onClose : () => onStepChange(step + 1)}
          >
            {step === last ? "Done" : `Next: ${GET_STARTED_STEPS[step + 1]}`}
          </Button>
        </>
      }
    >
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
          summary={summary}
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
    </Dialog>
  );
}
