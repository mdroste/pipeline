import { useEffect, useState } from "react";
import { executionClient } from "../../lib/workbench/executionClient";
import type { EventMatch, EventOutcome, Trigger } from "../../lib/taskTypes";
import { NumberField } from "./NumberField";

type EventTrigger = Extract<Trigger, { kind: "event" }>;

export const DEFAULT_FILE_PATTERN = "output/**";

/** The event schedule a new choice of "When something happens" starts from. */
export const startingEvent: EventTrigger = {
  kind: "event",
  on: { event: "build", outcome: "any" },
  settleSeconds: 60,
};

function match(event: string, previous: EventMatch): EventMatch {
  const outcome = "outcome" in previous ? previous.outcome : "any";
  if (event === "run") return { event: "run", outcome };
  if (event === "files")
    return { event: "files", pattern: DEFAULT_FILE_PATTERN };
  if (event === "commits") return { event: "commits" };
  return { event: "build", outcome };
}

/** The **When something happens** fields: what to wait for, and how long to
 * wait after the first event so that a burst starts one run. */
export function EventTiming({
  value,
  workspaceId,
  onChange,
}: {
  value: EventTrigger;
  workspaceId?: string | null;
  onChange: (trigger: Trigger) => void;
}) {
  const on = value.on;
  const [profiles, setProfiles] = useState<
    { id: string; name: string }[] | null
  >(null);
  const [profileError, setProfileError] = useState("");
  const wantsProfiles = on.event === "run" && !!workspaceId;
  useEffect(() => {
    if (!wantsProfiles || !workspaceId) return;
    let current = true;
    setProfileError("");
    void executionClient
      .listExecutionProfiles(workspaceId)
      .then((list) => {
        if (current)
          setProfiles(
            list
              .filter(
                (profile) => !profile.isBuild && profile.adapter !== "latex",
              )
              .map(({ id, name }) => ({ id, name })),
          );
      })
      .catch((e) => {
        if (current) setProfileError(String(e));
      });
    return () => {
      current = false;
    };
  }, [wantsProfiles, workspaceId]);
  const set = (next: EventMatch) => onChange({ ...value, on: next });
  const outcome = (current: EventOutcome) => (
    <select
      aria-label="Outcome"
      value={current}
      onChange={(e) =>
        set({ ...on, outcome: e.target.value as EventOutcome } as EventMatch)
      }
    >
      <option value="any">Succeeded or failed</option>
      <option value="succeeded">Succeeded</option>
      <option value="failed">Failed</option>
    </select>
  );
  const savedProfileMissing =
    on.event === "run" &&
    !!on.profileId &&
    profiles !== null &&
    !profiles.some((profile) => profile.id === on.profileId);
  return (
    <>
      <select
        aria-label="Event"
        value={on.event}
        onChange={(e) => set(match(e.target.value, on))}
      >
        <option value="build">After a build</option>
        <option value="run">After a run</option>
        <option value="files">When files change</option>
        <option value="commits">When new commits arrive</option>
      </select>
      {on.event === "run" && (
        <select
          aria-label="Run profile"
          value={on.profileId ?? ""}
          onChange={(e) => {
            const chosen = profiles?.find((p) => p.id === e.target.value);
            set(
              chosen
                ? {
                    event: "run",
                    profileId: chosen.id,
                    profileName: chosen.name,
                    outcome: on.outcome,
                  }
                : { event: "run", outcome: on.outcome },
            );
          }}
        >
          <option value="">Any run profile</option>
          {savedProfileMissing && (
            <option value={on.profileId}>
              {on.profileName ?? "A profile"} (not found)
            </option>
          )}
          {profiles?.map((profile) => (
            <option key={profile.id} value={profile.id}>
              {profile.name}
            </option>
          ))}
        </select>
      )}
      {(on.event === "build" || on.event === "run") && outcome(on.outcome)}
      {on.event === "files" && (
        <label>
          Files matching{" "}
          <input
            className="ui-input"
            aria-label="File pattern"
            value={on.pattern}
            placeholder={DEFAULT_FILE_PATTERN}
            onChange={(e) => set({ event: "files", pattern: e.target.value })}
          />
        </label>
      )}
      <label>
        Start{" "}
        <NumberField
          aria-label="Seconds to wait"
          min={10}
          max={3600}
          value={value.settleSeconds}
          onChange={(settleSeconds) => onChange({ ...value, settleSeconds })}
        />{" "}
        seconds after the first event
      </label>
      {!workspaceId && (
        <p className="task-muted">
          Choose a conversation in a project. The schedule watches that project.
        </p>
      )}
      {profileError && <p role="alert">{profileError}</p>}
      {savedProfileMissing && (
        <p role="alert">
          This run profile is no longer in the project. Choose another.
        </p>
      )}
    </>
  );
}

/** What the note under **When** says about event timing. */
export function eventNote(on: EventMatch) {
  const source =
    on.event === "files"
      ? "Changes count when Pipeline checks the project folder: every 30 seconds if that check is on, when you come back to Pipeline, and on Refresh file list."
      : on.event === "commits"
        ? "New commits count when you choose Check GitHub, Check for updates, or Pull. Pipeline never checks on its own."
        : on.event === "build"
          ? "A build you stop doesn’t count."
          : "A run you stop doesn’t count.";
  return `${source} What this automation’s own runs do doesn’t start it again. Events during a run wait for it to finish, then start one more. Nothing that happens while Pipeline is closed counts. Steps can read what happened as {{input:event}}.`;
}
