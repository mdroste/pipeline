import { Icon } from "../../ui/icons";
import { Button, IconButton } from "../../ui";
import { lazy, Suspense, useEffect, useState } from "react";
import { appEvents } from "../../lib/appEvents";
import {
  claudePlanAwaitsNotice,
  claudePlanConfirmed,
  saveClaudePlanAnswer,
} from "../../lib/claudePlanNotice";
import {
  firstRunView,
  onGetStartedRequest,
  saveGetStarted,
  readGetStarted,
  type GetStartedView,
} from "../../lib/getStarted";
import { router } from "../../lib/router";
import type { DepsReport } from "../../lib/settingsTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import useGuideStatus from "./useGuideStatus";

// The card, the guide and the sample Review load only when opened.
const Welcome = lazy(() => import("./Welcome"));
const ClaudePlanDialog = lazy(() => import("../ClaudePlanDialog"));
const GetStartedSheet = lazy(() => import("./GetStartedSheet"));
const ExampleReview = lazy(() => import("./ExampleReview"));
const ExampleProject = lazy(() => import("./ExampleProject"));

/**
 * Owns when the Welcome card, the Get started sheet and the Example Review are
 * open. On a first launch the card opens by itself, then the sheet; Home and
 * Settings reopen either through `openGetStarted`. Someone who used Pipeline
 * before the Claude plan notice existed, and is signed in to a Claude plan,
 * gets the notice by itself, once.
 */
export default function GetStartedHost({
  dependencies,
  dependenciesLoading,
  onCheckDependencies,
  onNewReview,
  onNewProject,
}: {
  dependencies: DepsReport | null;
  dependenciesLoading: boolean;
  onCheckDependencies: () => void;
  onNewReview: () => void;
  onNewProject: () => void;
}) {
  // Decided during the first render, before any startup effect stores state.
  const [view, setView] = useState<GetStartedView | null>(firstRunView);
  const [step, setStepState] = useState(() => readGetStarted()?.step ?? 0);
  const [pendingSettings, setPendingSettings] = useState(
    () => !!readGetStarted()?.pendingSettings,
  );
  // Quitting before the first Next must not end the offer. The card carries
  // the Claude plan notice, so a first launch never gets it a second time.
  const [offered] = useState(view !== null);
  useEffect(() => {
    if (offered) saveGetStarted({ offered: true, planNoticeOffered: true });
  }, [offered]);
  const setStep = (value: number) => {
    setStepState(value);
    saveGetStarted({ step: value });
  };
  const openSettings = async (section: string, targetId?: string) => {
    setView(null);
    const allowed = await router.navigate({
      page: "settings",
      section,
      targetId,
    });
    if (allowed) {
      setPendingSettings(true);
      saveGetStarted({ pendingSettings: true, step });
    } else setView("setup");
  };
  const [returnToSetup, setReturnToSetup] = useState(false);
  // Loads only while the card or the guide is open; kept across a visit to an
  // example.
  const status = useGuideStatus(view === "welcome" || view === "setup");

  // The notice by itself, for a signed-in Claude plan found after an update.
  const [planNotice, setPlanNotice] = useState<{
    pending: boolean;
    error: string | null;
  } | null>(null);
  const planWaits = claudePlanAwaitsNotice(dependencies);
  useEffect(() => {
    if (view !== null || !planWaits) return;
    if (readGetStarted()?.planNoticeOffered) return;
    saveGetStarted({ planNoticeOffered: true });
    setPlanNotice({ pending: false, error: null });
  }, [view, planWaits]);
  // An answer given anywhere changes readiness. The check takes a moment, so a
  // confirmation also counts as having seen the notice until it is back.
  useEffect(
    () =>
      appEvents.on("claude-plan-notice-changed", (answer) => {
        if (claudePlanConfirmed(answer))
          saveGetStarted({ planNoticeOffered: true });
        onCheckDependencies();
      }),
    [onCheckDependencies],
  );
  const confirmPlan = async () => {
    setPlanNotice({ pending: true, error: null });
    try {
      await saveClaudePlanAnswer(true);
      setPlanNotice(null);
    } catch (error) {
      setPlanNotice({ pending: false, error: workbenchErrorMessage(error) });
    }
  };

  useEffect(
    () =>
      onGetStartedRequest((next) => {
        setReturnToSetup(false);
        setPendingSettings(false);
        saveGetStarted({ pendingSettings: false });
        setView(next);
      }),
    [],
  );

  const close = () => {
    saveGetStarted({
      dismissedAt: new Date().toISOString(),
      pendingSettings: false,
    });
    setPendingSettings(false);
    setView(null);
  };
  // Close first, so a navigation guard's confirmation is not hidden behind
  // this dialog.
  const leave = (action: () => void) => {
    close();
    action();
  };

  if (view === "welcome") {
    const saving = status.planSave;
    const finish = (next: GetStartedView | null) => {
      saveGetStarted({
        welcomed: true,
        // Closing the card is the same answer as closing the guide.
        ...(next ? {} : { dismissedAt: new Date().toISOString() }),
      });
      setView(next);
    };
    return (
      <Suspense fallback={null}>
        <Welcome
          planConfirmed={
            saving?.pending
              ? saving.confirmed
              : status.settings === undefined
                ? undefined
                : claudePlanConfirmed(status.settings)
          }
          planPending={saving?.pending}
          planError={saving?.error}
          onPlanChange={(confirmed) => void status.answerClaudePlan(confirmed)}
          onContinue={() => finish("setup")}
          onClose={() => finish(null)}
        />
      </Suspense>
    );
  }
  if (view === "project-example")
    return (
      <Suspense fallback={null}>
        <ExampleProject onClose={() => setView(null)} />
      </Suspense>
    );
  if (view === "example")
    return (
      <Suspense fallback={null}>
        <ExampleReview
          backLabel={returnToSetup ? "Back to setup" : undefined}
          onClose={() => {
            setView(returnToSetup ? "setup" : null);
            setReturnToSetup(false);
          }}
        />
      </Suspense>
    );
  if (view !== "setup" && planNotice)
    return (
      <Suspense fallback={null}>
        <ClaudePlanDialog
          open
          pending={planNotice.pending}
          error={planNotice.error}
          onConfirm={() => void confirmPlan()}
          onClose={() => setPlanNotice(null)}
        />
      </Suspense>
    );
  if (view !== "setup")
    return pendingSettings ? (
      <aside
        aria-label="Continue setup"
        className="fixed bottom-5 right-5 z-ui-pane-overlay flex items-center gap-3 rounded-ui-md border border-line bg-raised p-3 text-ui-label shadow-ui-2"
      >
        <span>Continue setting up Pipeline.</span>
        <Button
          size="sm"
          variant="primary"
          onClick={() => {
            setPendingSettings(false);
            saveGetStarted({ pendingSettings: false });
            onCheckDependencies();
            setView("setup");
          }}
        >
          Return to setup
        </Button>
        <IconButton label="Dismiss setup reminder" onClick={close}>
          <Icon name="close" />
        </IconButton>
      </aside>
    ) : null;
  return (
    <Suspense fallback={null}>
      <GetStartedSheet
        status={status}
        step={step}
        onStepChange={setStep}
        dependencies={dependencies}
        dependenciesLoading={dependenciesLoading}
        onCheckDependencies={onCheckDependencies}
        onClose={close}
        onOpenConnections={(targetId) =>
          void openSettings("providers", targetId)
        }
        onOpenPdfSettings={() =>
          void openSettings("extraction", "workflow-extraction")
        }
        onOpenExampleReview={() => {
          setReturnToSetup(true);
          setView("example");
        }}
        // The project walkthrough has no way back to the guide, so opening it
        // finishes the guide.
        onOpenExampleProject={() => leave(() => setView("project-example"))}
        onNewReview={() => leave(onNewReview)}
        onNewProject={() => leave(onNewProject)}
      />
    </Suspense>
  );
}
