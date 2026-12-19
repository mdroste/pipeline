import { useEffect, useRef, type RefObject } from "react";
import { Button } from "../../ui";
import { Icon } from "../../ui/icons";
import Tooltip from "../../ui/Tooltip";
import type { IconName } from "../../ui/icons";
import { useTutorialSpotlight } from "./useTutorialSpotlight";

export interface TutorialStep {
  id: string;
  title: string;
  body: string;
  target: string;
  interaction?: boolean;
  externalTarget?: boolean;
  actionTarget?: string;
  next?: string;
  prompt?: string;
}

export default function TutorialCoach({
  steps,
  label,
  icon,
  completionTitle,
  skipLabel,
  root,
  step,
  onNext,
  onBack,
  onRestart,
  onSkip,
  onExplore,
  onClose,
  closeLabel,
}: {
  steps: readonly TutorialStep[];
  label: string;
  icon: IconName;
  completionTitle: string;
  skipLabel?: string;
  root: RefObject<HTMLDivElement | null>;
  step: number;
  onNext: () => void;
  onBack: () => void;
  onRestart: () => void;
  onSkip: () => void;
  onExplore: () => void;
  onClose: () => void;
  closeLabel?: string;
}) {
  const coach = useRef<HTMLElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const complete = step === steps.length;
  const guide = steps[Math.min(step, steps.length - 1)];
  const { rect, glide, position } = useTutorialSpotlight(
    root,
    coach,
    complete ? null : guide.target,
    !!guide.interaction,
    step,
    {
      actionSelector: "actionTarget" in guide ? guide.actionTarget : undefined,
      externalTarget: !complete && !!guide.externalTarget,
      onExternalActivate: onNext,
    },
  );
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
  }, [step]);
  return (
    <>
      {/* The spotlight's own shadow dims the rest of the window, so the
          clear area always moves with the ring. */}
      <div
        className="review-tutorial-backdrop"
        data-state={complete ? "closed" : "open"}
        aria-hidden="true"
      >
        {rect ? (
          <div
            className="review-tutorial-spotlight"
            data-glide={glide || undefined}
            style={rect}
          >
            <span className="review-tutorial-beacon" />
          </div>
        ) : (
          <div className="review-tutorial-mask" />
        )}
      </div>
      {complete ? (
        <aside
          ref={coach}
          className="review-tutorial-completion"
          aria-label={label}
        >
          <div className="mr-auto">
            <span className="text-ui-meta text-ink-muted">
              Tutorial complete
            </span>
            <h2
              ref={title}
              tabIndex={-1}
              className="text-ui-label font-semibold"
            >
              {completionTitle}
            </h2>
          </div>
          <Button variant="link" onClick={onRestart}>
            Restart
          </Button>
          <Button variant="primary" onClick={onClose}>
            {closeLabel ?? "Finish tutorial"}
          </Button>
        </aside>
      ) : (
        <aside
          ref={coach}
          className="review-tutorial-coach"
          style={position ?? undefined}
          aria-label={label}
        >
          <header>
            <span>
              <Icon name={icon} />
              {label}
            </span>
            <Tooltip label={closeLabel ?? "Close example"} side="bottom">
              <button
                type="button"
                aria-label={closeLabel ?? "Close example"}
                onClick={onClose}
              >
                <Icon name="close" />
              </button>
            </Tooltip>
          </header>
          <div
            className="review-tutorial-meter"
            aria-label={`Step ${step + 1} of ${steps.length}`}
          >
            <span style={{ width: `${((step + 1) / steps.length) * 100}%` }} />
          </div>
          <h2 ref={title} tabIndex={-1}>
            {guide.title}
          </h2>
          <p>{guide.body}</p>
          <div className="review-tutorial-actions">
            <Button variant="link" onClick={onBack} disabled={step === 0}>
              <Icon name="arrow-left" /> Back
            </Button>
            {guide.next ? (
              <Button variant="primary" onClick={onNext}>
                {guide.next}
                <Icon name="chevron-right" />
              </Button>
            ) : (
              <span className="review-tutorial-prompt">
                <Icon name="arrow-up" />
                {guide.prompt}
              </span>
            )}
          </div>
          <footer>
            <button type="button" onClick={onRestart} disabled={step === 0}>
              Restart
            </button>
            {skipLabel ? (
              <button type="button" onClick={onSkip}>
                {skipLabel}
              </button>
            ) : (
              <button type="button" onClick={onExplore}>
                Explore freely
              </button>
            )}
            <span>
              {step + 1} / {steps.length}
            </span>
          </footer>
        </aside>
      )}
    </>
  );
}
