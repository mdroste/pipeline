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
import useLoaded from "../../hooks/useLoaded";
import { taskClient } from "../../lib/taskClient";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import Notice from "../../ui/Notice";
import PageHeader from "../../ui/PageHeader";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import Builder, { type TemplateKind } from "./Builder";
import type { SavedTemplate } from "./TemplateTools";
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
    title: "Discover research ideas",
    description: "Explore a topic, compare ideas, and develop selected papers.",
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
      "Build your own sequence of assistant work, reviews, and commands.",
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
  const [choice, setChoice] = useState<Kind | SavedTemplate | null>(
    skipChooser ? "review" : null,
  );
  const kind = typeof choice === "string" ? choice : choice ? "blank" : null;
  // A link from a conversation prefills a type on the first visit. Once the
  // user has edited it, the draft's conversation and paper take precedence.
  const [drafts, setDrafts] = useState<string[]>([]);
  const key = typeof choice === "string" ? choice : choice?.id;
  const resume = key && drafts.includes(key);
  const sessionId = resume ? null : initialSessionId;
  const [attempt, setAttempt] = useState(0);
  const { value: templates, error } = useLoaded(
    kind === null ? String(attempt) : null,
    taskClient.chains,
  );
  const [dirty, setDirty] = useState(false);
  const chooser = useRef<HTMLElement>(null);
  const changeDirty = useCallback(
    (value: boolean) => {
      setDirty(value);
      onDirtyChange(value);
    },
    [onDirtyChange],
  );
  useEffect(() => {
    if (kind === null) {
      chooser.current?.focus({ preventScroll: true });
      chooser.current?.scrollIntoView?.({ block: "nearest" });
    }
  }, [kind]);
  useEffect(() => () => onDirtyChange(false), [onDirtyChange]);
  function chooseType(edited: boolean) {
    if (edited && key && !resume) setDrafts([...drafts, key]);
    setChoice(null);
  }
  return (
    <div className="automation-setup">
      <nav className="ui-location mb-1" aria-label="Location">
        <Button variant="link" size="sm" disabled={dirty} onClick={onClose}>
          <Icon name="arrow-left" size="sm" />
          All automations
        </Button>
      </nav>
      {kind === null ? (
        <section
          ref={chooser}
          tabIndex={-1}
          className="automation-chooser"
          aria-label="New automation"
        >
          <PageHeader
            title="New automation"
            action={
              templates?.length ? (
                <Select
                  label="Use a saved template"
                  placeholder="Use a saved template"
                  size="sm"
                  align="end"
                  value=""
                  options={templates.map(({ id, chain }) => ({
                    value: id,
                    label: chain.name,
                  }))}
                  onChange={(id) => {
                    const item = templates.find(
                      (template) => template.id === id,
                    );
                    if (item) setChoice(item);
                  }}
                />
              ) : null
            }
          />
          {error && (
            <Notice
              tone="error"
              role="alert"
              action={
                <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
                  Retry
                </Button>
              }
            >
              Couldn’t load saved templates. {error}
            </Notice>
          )}
          <div className="automation-type-grid">
            {options.map((option) => (
              <button
                key={option.id}
                className="automation-type-card"
                aria-label={option.title}
                aria-describedby={`${describe}-${option.id}`}
                onClick={() => setChoice(option.id)}
              >
                <strong>{option.title}</strong>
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
              initialSessionId={sessionId}
              onDirtyChange={changeDirty}
              onStarted={onMissionStarted}
              background={background}
              onBackgroundSetup={onBackgroundSetup}
              onClose={onClose}
              onChooseType={chooseType}
            />
          ) : kind === "discovery" ? (
            <DiscoveryBuilder
              initialSessionId={sessionId}
              initialMode="supervised"
              onDirtyChange={changeDirty}
              onStarted={onDiscoveryStarted}
              background={background}
              onBackgroundSetup={onBackgroundSetup}
              onClose={onClose}
              onChooseType={chooseType}
            />
          ) : (
            <Builder
              initialKind={kind}
              initialTemplate={
                choice && typeof choice === "object" ? choice : undefined
              }
              initialSessionId={sessionId}
              initialPath={!resume && kind === "review" ? initialPath : null}
              onStarted={onStarted}
              background={background}
              onBackgroundSetup={onBackgroundSetup}
              onDirtyChange={changeDirty}
              onClose={onClose}
              onChooseType={chooseType}
            />
          )}
        </Suspense>
      )}
    </div>
  );
}
