import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { workflowProfileClient } from "../lib/workflowProfileClient";
import type { AppPage } from "./NavRail";
import type { ProfileSummary } from "../lib/workflowTypes";
import Button from "../ui/Button";
import { router, type HelpSection } from "../lib/router";
import HelpContent from "./help/HelpContent";
import { ExternalLink } from "./help/parts";

const FlappyBirdGame = lazy(() => import("./FlappyBirdGame"));

interface Props {
  onClose: () => void;
  showBack?: boolean;
  /** Lets Help sections jump to the page they describe; links are hidden without it. */
  onNavigate?: (page: AppPage) => void;
  /** Jumps to the PaddleOCR-VL install card in Settings → Reviews → PDF extraction. */
  onOpenPdfSettings?: () => void;
  /** Opens and scrolls to a section on arrival (used by the run-setup privacy link). */
  initialSection?: HelpSection;
}

const KONAMI_CODE = [
  "ArrowUp",
  "ArrowUp",
  "ArrowDown",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "ArrowLeft",
  "ArrowRight",
  "b",
  "a",
  "Enter",
] as const;

function useKonamiCode(onComplete: () => void) {
  const callbackRef = useRef(onComplete);
  callbackRef.current = onComplete;

  useEffect(() => {
    let position = 0;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.repeat || event.altKey || event.ctrlKey || event.metaKey)
        return;
      const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
      if (key === KONAMI_CODE[position]) {
        position += 1;
        if (position === KONAMI_CODE.length) {
          event.preventDefault();
          position = 0;
          callbackRef.current();
        }
        return;
      }
      position = key === KONAMI_CODE[0] ? 1 : 0;
    };

    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);
}

export default function HelpPage({
  onClose,
  showBack = true,
  onNavigate,
  onOpenPdfSettings,
  initialSection,
}: Props) {
  const [gameOpen, setGameOpen] = useState(false);
  const [builtinProfiles, setBuiltinProfiles] = useState<ProfileSummary[]>([]);
  useKonamiCode(() => setGameOpen(true));

  useEffect(() => {
    let live = true;
    void workflowProfileClient
      .profiles()
      .then((profiles) => {
        if (live)
          setBuiltinProfiles(profiles.filter((profile) => profile.builtin));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  return (
    <>
      <div className="help-page min-h-full">
        <div className="ui-page ui-page--index help-shell">
          <HelpContent
            onNavigate={onNavigate}
            onOpenPdfSettings={onOpenPdfSettings}
            initialSection={initialSection}
            builtinProfiles={builtinProfiles}
            headerAction={
              showBack ? <Button onClick={onClose}>Back</Button> : undefined
            }
            footer={<AboutFooter />}
          />
        </div>
      </div>
      {gameOpen && (
        <Suspense fallback={null}>
          <FlappyBirdGame onClose={() => setGameOpen(false)} />
        </Suspense>
      )}
    </>
  );
}

const REPOSITORY = "https://github.com/mdroste/pipeline";

/** The version and where to read more. Licenses and updates live in one place,
 *  Settings → About Pipeline, which the footer links to. */
function AboutFooter() {
  const [version, setVersion] = useState("");

  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => setVersion(""));
  }, []);

  return (
    <footer className="help-footer">
      <p>
        <span className="help-footer-name">
          Pipeline{version ? ` ${version}` : ""}
        </span>
        {" · "}
        <button
          type="button"
          className="help-link"
          onClick={() =>
            void router.navigate({ page: "settings", section: "pipeline" })
          }
        >
          Version, updates, and licenses
        </button>
      </p>
      <p className="help-footer-links">
        <ExternalLink url={REPOSITORY}>
          github.com/mdroste/pipeline
        </ExternalLink>
        <ExternalLink url={`${REPOSITORY}/blob/main/docs/README.md`}>
          User guides
        </ExternalLink>
      </p>
    </footer>
  );
}
