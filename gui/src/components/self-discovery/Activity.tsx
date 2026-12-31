/** What a discovery is doing now: when it last recorded something, the step it
 * is on, its idea assistants, and a feed. It polls while the run works and the
 * window is on screen. */
import { useEffect, useRef, useState } from "react";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import Tooltip from "../../ui/Tooltip";
import {
  discoveryClient,
  discoveryTerminal,
  type DiscoveryActivity,
  type DiscoveryRun,
} from "../../lib/discoveryClient";
import { workStatus } from "../../lib/workStatus";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { formatDuration } from "../../lib/format";
import { dateTimeLabel, relativeTime } from "../../lib/time";

/** How the scheduler starts the label of an idea assistant's record. */
const IDEA_AGENT = "Idea agent ";
const assistantName = (label: string) =>
  label.startsWith(IDEA_AGENT)
    ? `Idea assistant ${label.slice(IDEA_AGENT.length)}`
    : label;
const status = (state: string) => workStatus(state, "discovery").label;

export default function Activity({
  run,
  onUpdated,
}: {
  run: DiscoveryRun;
  onUpdated: (run: DiscoveryRun) => void;
}) {
  const [activity, setActivity] = useState<DiscoveryActivity | null>(null);
  const [error, setError] = useState("");
  const [clock, setClock] = useState(Date.now());
  const clockOffset = useRef(0);
  const update = useRef(onUpdated);
  update.current = onUpdated;
  const polling =
    !discoveryTerminal(run.state) &&
    (run.state === "running" ||
      run.state === "stopping" ||
      Boolean(run.activeChild));

  useEffect(() => {
    let live = true;
    let busy = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const hidden = () => document.visibilityState === "hidden";
    async function refresh() {
      timer = undefined;
      busy = true;
      try {
        const next = await discoveryClient.activity(run.id);
        if (!live) return;
        clockOffset.current = next.observedAt * 1000 - Date.now();
        setClock(Date.now());
        setActivity(next);
        setError("");
        if (next.revision > run.revision) {
          const fresh = await discoveryClient.get(run.id);
          if (live) update.current(fresh);
        }
      } catch (e) {
        if (live)
          setError(`Activity updates unavailable. ${workbenchErrorMessage(e)}`);
      } finally {
        busy = false;
        // A hidden window stops polling; showing it again reads at once.
        if (live && polling && !hidden())
          timer = setTimeout(() => void refresh(), 2000);
      }
    }
    const shown = () => {
      if (polling && !busy && timer === undefined && !hidden()) void refresh();
    };
    document.addEventListener("visibilitychange", shown);
    void refresh();
    return () => {
      live = false;
      if (timer) clearTimeout(timer);
      document.removeEventListener("visibilitychange", shown);
    };
  }, [run.id, run.revision, polling]);

  // Elapsed times, including "Last activity … ago" after the run ends,
  // advance while the window is on screen.
  useEffect(() => {
    const timer = setInterval(() => {
      if (document.visibilityState !== "hidden") setClock(Date.now());
    }, 1000);
    return () => clearInterval(timer);
  }, []);

  const now = (clock + clockOffset.current) / 1000;
  const step = activity?.step;
  const ideaAgents =
    activity?.agents.filter((a) => a.label.startsWith(IDEA_AGENT)) ?? [];
  const finished = ideaAgents.length
    ? ideaAgents.filter((a) => a.state === "completed").length
    : (run.completedIdeaAgents ?? 0);
  return (
    <section className="discovery-activity" aria-label="Live research activity">
      <div className="discovery-clocks">
        <p>
          Last activity{" "}
          {activity?.lastActivityAt != null ? (
            <Tooltip label={dateTimeLabel(activity.lastActivityAt * 1000)}>
              <time
                dateTime={new Date(
                  activity.lastActivityAt * 1000,
                ).toISOString()}
              >
                {formatDuration(now - activity.lastActivityAt)} ago
              </time>
            </Tooltip>
          ) : (
            "awaiting an update"
          )}
        </p>
        {step && (
          <p>
            Current step{" "}
            {step.startedAt != null &&
            (step.finishedAt != null ||
              ["running", "inProgress"].includes(step.state)) ? (
              <>
                <strong>
                  {formatDuration((step.finishedAt ?? now) - step.startedAt)}
                </strong>{" "}
                · {status(step.state)}
              </>
            ) : (
              <>
                {step.startedAt != null && "Elapsed time unavailable · "}
                {status(step.state)}
              </>
            )}
          </p>
        )}
      </div>
      {error && (
        <Notice tone="error" role="status">
          {error}
        </Notice>
      )}
      {Boolean(run.definition.ideaAgents) && (
        <p className="ui-muted">
          Idea assistants · {finished} of {run.definition.ideaAgents} finished
        </p>
      )}
      {!!activity?.agents.length && (
        <ul className="discovery-agents" aria-label="Assistants">
          {activity.agents.map((agent) => (
            <li key={agent.id}>
              <span>{assistantName(agent.label)}</span>
              <span data-state={agent.state}>{status(agent.state)}</span>
            </li>
          ))}
        </ul>
      )}
      <Fold title="Activity feed" open>
        {activity?.entries.length ? (
          <ol className="discovery-feed">
            {activity.entries.map((entry) => (
              <li key={entry.id}>
                <time
                  dateTime={new Date(entry.at * 1000).toISOString()}
                  title={dateTimeLabel(entry.at * 1000)}
                >
                  {relativeTime(entry.at * 1000, now * 1000)}
                </time>
                <span>{assistantName(entry.label)}</span>
                {entry.state !== "recorded" && (
                  <small>{status(entry.state)}</small>
                )}
              </li>
            ))}
          </ol>
        ) : (
          <p className="ui-muted">Waiting for recorded activity.</p>
        )}
      </Fold>
    </section>
  );
}
