import type {
  EventMatch,
  EventOutcome,
  Schedule,
  Trigger,
} from "../../lib/taskTypes";

export const localZone = () =>
  Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
function zoneOffset(zone: string, at: number) {
  try {
    return new Intl.DateTimeFormat(undefined, {
      timeZone: zone,
      timeZoneName: "shortOffset",
    })
      .formatToParts(new Date(at * 1000))
      .find((part) => part.type === "timeZoneName")?.value;
  } catch {
    return undefined;
  }
}
export function zoneLabel(zone: string, at = Date.now() / 1000) {
  const offset = zoneOffset(zone, at);
  return offset
    ? `${zone.replaceAll("_", " ").replaceAll("/", " / ")} (${offset})`
    : zone;
}
export function scheduledTime(
  at: number | null | undefined,
  zone = localZone(),
) {
  if (at == null) return "Not scheduled";
  try {
    return new Intl.DateTimeFormat(undefined, {
      timeZone: zone,
      dateStyle: "medium",
      timeStyle: "short",
    }).format(new Date(at * 1000));
  } catch {
    return "Choose a valid time zone";
  }
}
export const SCHEDULE_PRESETS = [
  { value: "hourly", label: "Hourly" },
  { value: "daily", label: "Daily" },
  { value: "weekdays", label: "Weekdays" },
  { value: "weekly", label: "Weekly" },
] as const;
export type SchedulePreset = (typeof SCHEDULE_PRESETS)[number]["value"];
/** The preset a repeating trigger still matches; "custom" once its interval
 * or days were changed to something no preset names. */
export function presetOf(trigger: Trigger): SchedulePreset | "custom" {
  if (trigger.kind === "interval")
    return trigger.seconds === 3600 ? "hourly" : "custom";
  if (trigger.kind !== "calendar") return "custom";
  const days = [...new Set(trigger.weekdays)].sort().join();
  if (days === "0,1,2,3,4,5,6") return "daily";
  if (days === "0,1,2,3,4") return "weekdays";
  return days.length === 1 ? "weekly" : "custom";
}
export function schedulePreset(
  preset: SchedulePreset,
  timezone = localZone(),
): Trigger {
  const now = Math.floor(Date.now() / 1000);
  if (preset === "hourly")
    return { kind: "interval", seconds: 3600, anchor: now + 3600 };
  return {
    kind: "calendar",
    timezone,
    hour: 9,
    minute: 0,
    weekdays:
      preset === "daily"
        ? [0, 1, 2, 3, 4, 5, 6]
        : preset === "weekly"
          ? [0]
          : [0, 1, 2, 3, 4],
  };
}
export function intervalUnit(seconds: number) {
  return seconds % 86400 === 0 ? 86400 : seconds % 3600 === 0 ? 3600 : 60;
}
/** What an event schedule waits for, in a sentence, such as "After each
 * build in Port Harlan". */
export function eventDescription(on: EventMatch, projectName?: string | null) {
  const where = projectName ? `in ${projectName}` : "in its project";
  const each = (outcome: EventOutcome, noun: string) =>
    `After each ${{ any: "", succeeded: "successful ", failed: "failed " }[outcome]}${noun}`;
  switch (on.event) {
    case "build":
      return `${each(on.outcome, "build")} ${where}`;
    case "run":
      return `${each(
        on.outcome,
        on.profileName
          ? `run of “${on.profileName}”`
          : on.profileId
            ? "run of one command"
            : "run",
      )} ${where}`;
    case "files":
      return `When files matching ${on.pattern} change ${where}`;
    case "commits":
      return `When new commits arrive ${where}`;
  }
}

const DAYS = [
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
  "Sunday",
];
/** A list in prose: "Monday", "Monday and Friday", "Monday, Wednesday and
 * Friday". */
function prose(items: string[]) {
  return items.length < 2
    ? (items[0] ?? "")
    : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}
/** A time of day such as "9:00 AM", in the researcher's locale. */
function clock(hour: number, minute: number) {
  return new Date(2000, 0, 1, hour, minute).toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
}
function every(seconds: number) {
  const unit = intervalUnit(seconds);
  const amount = seconds / unit;
  const noun = { 60: "minute", 3600: "hour", 86400: "day" }[unit]!;
  return amount === 1 ? `Every ${noun}` : `Every ${amount} ${noun}s`;
}
function calendarDays(weekdays: number[]) {
  const days = [...new Set(weekdays)]
    .filter((day) => day >= 0 && day < 7)
    .sort();
  if (!days.length) return "No days chosen";
  if (days.length === 7) return "Every day";
  if (days.join() === "0,1,2,3,4") return "Every weekday";
  return `Every ${prose(days.map((day) => DAYS[day]))}`;
}

/**
 * The pattern a trigger repeats in, in one sentence: "Every weekday at 9:00
 * AM (America/New_York)", "Every 6 hours", "Once on Dec 21 at 9:00 AM", or
 * what an event schedule waits for. Lists, cards and the review screen show
 * it so the cadence never needs "Edit timing" to read.
 */
export function describeTrigger(
  trigger: Trigger,
  projectName?: string | null,
): string {
  switch (trigger.kind) {
    case "now":
      return "Once, when you start it";
    case "once": {
      const at = new Date(trigger.at * 1000);
      if (!Number.isFinite(at.getTime())) return "Once";
      const day = at.toLocaleDateString(undefined, {
        month: "short",
        day: "numeric",
        ...(at.getFullYear() === new Date().getFullYear()
          ? {}
          : { year: "numeric" }),
      });
      return `Once on ${day} at ${clock(at.getHours(), at.getMinutes())}`;
    }
    case "interval":
      return every(trigger.seconds);
    case "calendar":
      return `${calendarDays(trigger.weekdays)} at ${clock(trigger.hour, trigger.minute)} (${trigger.timezone})`;
    case "event":
      return eventDescription(trigger.on, projectName);
  }
}

/** Use the offset at this occurrence, including when two local times in
 * autumn have the same clock reading. The scheduler owns the actual instant. */
export function occurrenceTime(at: number, zone: string) {
  const offset = zoneOffset(zone, at);
  const suffix = offset && zone !== "UTC" ? ` (${offset})` : "";
  return `${scheduledTime(at, zone)} · ${zone}${suffix}`;
}

/** An active run prevents a manual start immediately. It holds up an
 * automatic run only when that run is due and, for events, has a match. */
export function scheduleTiming(schedule: Schedule, nowMs: number) {
  const { trigger, enabled, scope, nextDueAt, blockingRun } = schedule;
  const event = trigger.kind === "event";
  const pending = event && enabled ? schedule.pendingEvent : null;
  const due = enabled && (!event || pending) ? nextDueAt : null;
  const held = due != null && due * 1000 <= nowMs ? blockingRun : null;
  const zone = trigger.kind === "calendar" ? trigger.timezone : localZone();
  const cadence =
    trigger.kind === "calendar" && due != null && !held
      ? calendarDays(trigger.weekdays)
      : describeTrigger(trigger, scope.projectName);
  const watching = enabled && event && !pending;
  const description = watching
    ? null
    : !event && scope.projectName
      ? `${cadence} · ${scope.projectName}`
      : cadence;
  const next = !enabled
    ? "Paused"
    : watching
      ? cadence
      : held
        ? "Waiting for the previous run"
        : due == null
          ? "No next run scheduled"
          : `Next run ${occurrenceTime(due, zone)}`;
  return { description, next, held, pending, zone };
}
