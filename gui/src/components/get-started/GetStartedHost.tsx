import { Icon } from "../../ui/icons";
import { Button, IconButton } from "../../ui";
import { lazy, Suspense, useEffect, useState } from "react";
import {
  onGetStartedRequest,
  saveGetStarted,
  readGetStarted,
  shouldOfferGetStarted,
  type GetStartedView,
} from "../../lib/getStarted";
import { router } from "../../lib/router";
import type { DepsReport } from "../../lib/settingsTypes";
import useGuideStatus from "./useGuideStatus";

// The guide and the sample Review load only when opened.
const GetStartedSheet = lazy(() => import("./GetStartedSheet"));
const ExampleReview = lazy(() => import("./ExampleReview"));
const ExampleProject = lazy(() => import("./ExampleProject"));

/**
 * Owns when the Get started sheet and the Example Review are open. The sheet
 * opens by itself once on a first launch; Home and Settings reopen it through
 * `openGetStarted`.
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
  // WebDriver builds (`--mode e2e`) drive fresh profiles and never auto-open.
  const [view, setView] = useState<GetStartedView | null>(() =>
    import.meta.env.MODE !== "e2e" && shouldOfferGetStarted() ? "setup" : null,
  );
  const [step, setStepState] = useState(() => readGetStarted()?.step ?? 0);
  const [pendingSettings, setPendingSettings] = useState(
    () => !!readGetStarted()?.pendingSettings,
  );
  // Quitting before the first Next must not end the offer.
  const [offered] = useState(view === "setup");
  useEffect(() => {
    if (offered) saveGetStarted({ offered: true });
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
  // Loads only while the guide is open; kept across a visit to an example.
  const status = useGuideStatus(view === "setup");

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
  if (view !== "setup")
    return pendingSettings ? (
      <aside
        aria-label="Continue setup"
        className="fixed bottom-5 right-5 z-40 flex items-center gap-3 rounded-ui-md border border-line bg-raised p-3 text-ui-label shadow-ui-2"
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
          <Icon name="close" className="h-4 w-4" />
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
