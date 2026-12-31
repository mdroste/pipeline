import useLoaded from "../../hooks/useLoaded";
import { executionClient } from "../../lib/workbench/executionClient";
import type { EventMatch, EventOutcome, Trigger } from "../../lib/taskTypes";
import Field from "../../ui/Field";
import NumberField from "../../ui/NumberField";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";

type EventTrigger = Extract<Trigger, { kind: "event" }>;

const DEFAULT_FILE_PATTERN = "output/**";

/** The event schedule a new choice of "After an event" starts from. */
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

/** The **After an event** fields: what to wait for, and how long to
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
  const { value: profiles, error: profileError } = useLoaded(
    on.event === "run" && workspaceId ? workspaceId : null,
    async () =>
      (await executionClient.listExecutionProfiles(workspaceId!)).filter(
        (profile) => !profile.isBuild && profile.adapter !== "latex",
      ),
  );
  const set = (next: EventMatch) => onChange({ ...value, on: next });
  const outcome = (current: EventOutcome) => (
    <Select<EventOutcome>
      label="Outcome"
      value={current}
      onChange={(next) => set({ ...on, outcome: next } as EventMatch)}
      options={[
        { value: "any", label: "Succeeded or failed" },
        { value: "succeeded", label: "Succeeded" },
        { value: "failed", label: "Failed" },
      ]}
    />
  );
  const savedProfileMissing =
    on.event === "run" &&
    !!on.profileId &&
    profiles !== null &&
    !profiles.some((profile) => profile.id === on.profileId);
  return (
    <>
      <Select<EventMatch["event"]>
        label="Event"
        value={on.event}
        onChange={(event) => set(match(event, on))}
        options={[
          { value: "build", label: "After a build" },
          { value: "run", label: "After a run" },
          { value: "files", label: "When files change" },
          { value: "commits", label: "When new commits arrive" },
        ]}
      />
      {on.event === "run" && (
        <Select
          label="Command"
          value={on.profileId ?? ""}
          onChange={(id) => {
            const chosen = profiles?.find((p) => p.id === id);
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
          options={[
            { value: "", label: "Any command" },
            ...(savedProfileMissing && on.profileId
              ? [
                  {
                    value: on.profileId,
                    label: `${on.profileName ?? "A command"} (not found)`,
                  },
                ]
              : []),
            ...(profiles ?? []).map((profile) => ({
              value: profile.id,
              label: profile.name,
            })),
          ]}
        />
      )}
      {(on.event === "build" || on.event === "run") && outcome(on.outcome)}
      {on.event === "files" && (
        <TextField
          label="Files matching"
          aria-label="File pattern"
          value={on.pattern}
          placeholder={DEFAULT_FILE_PATTERN}
          onChange={(e) => set({ event: "files", pattern: e.target.value })}
        />
      )}
      <Field label="Start">
        {(field) => (
          <>
            <NumberField
              id={field.id}
              className="w-24"
              aria-label="Seconds to wait"
              min={10}
              max={3600}
              value={value.settleSeconds}
              onChange={(settleSeconds) =>
                onChange({ ...value, settleSeconds })
              }
            />
            <span className="ui-field-label">
              seconds after the first event
            </span>
          </>
        )}
      </Field>
      {!workspaceId && (
        <p className="ui-muted">
          Choose a conversation in a project. The schedule watches that project.
        </p>
      )}
      {profileError && (
        <Notice variant="inline" tone="error" role="alert">
          {profileError}
        </Notice>
      )}
      {savedProfileMissing && (
        <Notice variant="inline" tone="error" role="alert">
          This command is no longer in the project. Choose another.
        </Notice>
      )}
    </>
  );
}

/** What the note under **When** says about the chosen event. The rules every
 * event shares are in docs/automations.md. */
export function eventNote(on: EventMatch) {
  switch (on.event) {
    case "files":
      return "Pipeline checks the project folder about every 30 seconds.";
    case "commits":
      return "New commits count when you choose Check GitHub, Check for updates, or Pull. Pipeline never checks on its own.";
    case "build":
      return "A build you stop doesn’t count.";
    case "run":
      return "A run you stop doesn’t count.";
  }
}
