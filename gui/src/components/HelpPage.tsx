import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { workflowProfileClient } from "../lib/workflowProfileClient";
import type { AppPage } from "./NavRail";
import type { ProfileSummary } from "../lib/workflowTypes";
import { router, type HelpSection } from "../lib/router";
import HelpContent from "./help/HelpContent";
import ExternalLink from "../ui/ExternalLink";
import { IssuesLink } from "./ReportIssueLink";

const FlappyBirdGame = lazy(() => import("./FlappyBirdGame"));

interface Props {
  /** Lets topics link to the pages they describe. */
  onNavigate?: (page: AppPage) => void;
  /** Jumps to the Full Parser's install card in Settings → Reviews → PDF reading. */
  onOpenPdfSettings?: () => void;
  /** The topic to open on, as New review's Data and privacy link does. */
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
    <div className="help-page">
      <HelpContent
        onNavigate={onNavigate}
        onOpenPdfSettings={onOpenPdfSettings}
        initialSection={initialSection}
        builtinProfiles={builtinProfiles}
        footer={<HelpFooter />}
      />
      {gameOpen && (
        <Suspense fallback={null}>
          <FlappyBirdGame onClose={() => setGameOpen(false)} />
        </Suspense>
      )}
    </div>
  );
}

const GUIDES_URL =
  "https://github.com/mdroste/pipeline/blob/main/docs/README.md";

/** The full guides, where to report a problem, and the version, which opens Settings → About Pipeline
 *  for updates and licenses. */
function HelpFooter() {
  const [version, setVersion] = useState("");

  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => setVersion(""));
  }, []);

  return (
    <footer className="help-footer">
      <ExternalLink url={GUIDES_URL} className="help-link">
        User guides
      </ExternalLink>
      <IssuesLink className="help-link">Report a problem</IssuesLink>
      <button
        type="button"
        className="help-link"
        onClick={() =>
          void router.navigate({ page: "settings", section: "pipeline" })
        }
      >
        Pipeline{version ? ` ${version}` : ""}
      </button>
    </footer>
  );
}
