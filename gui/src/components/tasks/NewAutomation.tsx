/** One creation entry point: the starting points, then each type's setup in
 * the shared builder shell. Each automation keeps its own preparation, start
 * command and runtime. */
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import type { TaskRun } from "../../lib/taskTypes";
import type { Mission } from "../../lib/missionClient";
import type { DiscoveryRun } from "../../lib/discoveryClient";
import IconButton from "../../ui/IconButton";
import Spinner from "../../ui/Spinner";
import { Icon } from "../../ui/icons";
import Builder, { type TemplateKind } from "./Builder";
import "../research-missions/Missions.css";
import "../self-discovery/discovery.css";
import "./Builder.css";

const ResearchBuilder = lazy(() => import("../research-missions/Builder"));
const DiscoveryBuilder = lazy(() => import("../self-discovery/Builder"));
type Kind = TemplateKind | "research" | "discovery";
const options: { id: Kind; title: string; description: string }[] = [
  {
    id: "review",
    title: "Review and revise",
    description:
      "Draft or load a paper, review it, and revise within your limits.",
  },
  {
    id: "prompt",
    title: "Follow up",
    description:
      "Continue a conversation now, later, or on a recurring schedule.",
  },
  {
    id: "research",
    title: "Investigate a question",
    description:
      "Investigate a research question and review the findings in repeated rounds.",
  },
  {
    id: "discovery",
    title: "Discover research projects",
    description:
      "Explore a topic, compare proposals, and develop selected papers.",
  },
  {
    id: "input",
    title: "Wait for input",
    description: "Ask for missing information, then continue the conversation.",
  },
  {
    id: "blank",
    title: "Custom steps",
    description:
      "Build your own sequence of assistant work, reviews, and checks.",
  },
];

export default function NewAutomation({
  initialSessionId,
  initialPath,
  skipChooser = false,
  onStarted,
  onMissionStarted,
  onDiscoveryStarted,
  onDirtyChange,
  onClose,
  background = null,
  onBackgroundSetup,
}: {
  initialSessionId?: string | null;
  skipChooser?: boolean;
  initialPath?: string | null;
  onStarted: (run: TaskRun) => void;
  onMissionStarted: (mission: Mission) => void;
  onDiscoveryStarted: (run: DiscoveryRun) => void;
  onDirtyChange: (dirty: boolean) => void;
  onClose: () => void;
  background?: boolean | null;
  onBackgroundSetup?: () => void;
}) {
  const describe = useId();
  const [kind, setKind] = useState<Kind | null>(skipChooser ? "review" : null);
  const dirty = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const changeDirty = useCallback(
    (value: boolean) => {
      dirty.current = value;
      onDirtyChange(value);
    },
    [onDirtyChange],
  );
  useEffect(() => {
    if (kind === null) {
      heading.current?.focus({ preventScroll: true });
      heading.current?.scrollIntoView?.({ block: "nearest" });
    }
  }, [kind]);
  useEffect(() => () => onDirtyChange(false), [onDirtyChange]);
  function chooseType() {
    changeDirty(false);
    setKind(null);
  }
  return (
    <div className="automation-setup">
      {kind === null ? (
        <section className="automation-chooser" aria-label="New automation">
          <div className="task-section-heading">
            <div>
              <h2 ref={heading} tabIndex={-1}>
                Choose a starting point
              </h2>
              <p className="task-muted">What would you like Pipeline to do?</p>
            </div>
            <IconButton onClick={onClose} label="Close new automation">
              <Icon name="close" />
            </IconButton>
          </div>
          <div className="automation-type-grid">
            {options.map((option) => (
              <button
                key={option.id}
                className="automation-type-card"
                aria-label={option.title}
                aria-describedby={`${describe}-${option.id}`}
                onClick={() => setKind(option.id)}
              >
                <strong>
                  {option.title}
                  <span aria-hidden="true">→</span>
                </strong>
                <span id={`${describe}-${option.id}`}>
                  {option.description}
                </span>
              </button>
            ))}
          </div>
        </section>
      ) : (
        <Suspense fallback={<Spinner label="Loading automation setup…" />}>
          {kind === "research" ? (
            <ResearchBuilder
              initialSessionId={initialSessionId}
              onDirtyChange={changeDirty}
              onStarted={onMissionStarted}
              onClose={onClose}
              onChooseType={() => void chooseType()}
            />
          ) : kind === "discovery" ? (
            <DiscoveryBuilder
              initialSessionId={initialSessionId}
              initialMode="supervised"
              onDirtyChange={changeDirty}
              onStarted={onDiscoveryStarted}
              onClose={onClose}
              onChooseType={() => void chooseType()}
            />
          ) : (
            <Builder
              initialKind={kind}
              initialSessionId={initialSessionId}
              initialPath={initialPath}
              onStarted={onStarted}
              background={background}
              onBackgroundSetup={onBackgroundSetup}
              onDirtyChange={changeDirty}
              onClose={onClose}
              onChooseType={() => void chooseType()}
            />
          )}
        </Suspense>
      )}
    </div>
  );
}
