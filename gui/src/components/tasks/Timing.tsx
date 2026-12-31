import useLoaded from "../../hooks/useLoaded";
import { useEffect, useId, useMemo, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import {
  describeTrigger,
  intervalUnit,
  localZone as zone,
  presetOf,
  SCHEDULE_PRESETS,
  scheduledTime,
  schedulePreset,
  zoneLabel,
  type SchedulePreset,
} from "./schedulePresentation";
import { type Trigger } from "../../lib/taskTypes";
import { localDateTime, readLocalDateTime } from "../../lib/localDateTime";
import Button from "../../ui/Button";
import Field from "../../ui/Field";
import NumberField from "../../ui/NumberField";
import Notice from "../../ui/Notice";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import Tag from "../../ui/Tag";
import TextField from "../../ui/TextField";
import { EventTiming, eventNote, startingEvent } from "./EventTiming";

/** The one choice under When. Repeat covers both saved forms of a repeating
 * trigger, a fixed interval and a calendar. */
type Start = "now" | "once" | "repeat" | "event";
const STARTS: { value: Start; label: string }[] = [
  { value: "now", label: "Now" },
  { value: "once", label: "Once" },
  { value: "repeat", label: "Repeat" },
  { value: "event", label: "After an event" },
];
const startOf = ({ kind }: Trigger): Start =>
  kind === "interval" || kind === "calendar" ? "repeat" : kind;

export function Timing({
  value,
  onChange,
  workspaceId,
  recurringOnly = false,
  legendHidden = false,
}: {
  value: Trigger;
  onChange: (trigger: Trigger) => void;
  /** The project of the chosen conversation, which event timing watches. */
  workspaceId?: string | null;
  recurringOnly?: boolean;
  /** Setup's When section already names the fieldset on screen. */
  legendHidden?: boolean;
}) {
  const [unit, setUnit] = useState(
    value.kind === "interval" ? intervalUnit(value.seconds) : 86400,
  );
  const zoneList = useId();
  const zones = useMemo(
    () =>
      [
        ...new Set([
          zone(),
          "UTC",
          ...((
            Intl as typeof Intl & {
              supportedValuesOf?: (key: string) => string[];
            }
          ).supportedValuesOf?.("timeZone") ?? []),
        ]),
      ].map((name) => ({
        name,
        label: `${zoneLabel(name)}${name === zone() ? " · This computer" : ""}`,
      })),
    [],
  );
  useEffect(() => {
    if (value.kind === "interval" && value.seconds % unit !== 0)
      setUnit(intervalUnit(value.seconds));
  }, [value, unit]);
  const {
    value: times,
    error,
    loading,
  } = useLoaded(
    // Event timing has no times to show.
    value.kind === "event" ? null : JSON.stringify(value),
    () => taskClient.times(value),
  );
  const start = startOf(value);
  const repeat = (preset: SchedulePreset) => {
    const next = schedulePreset(
      preset,
      value.kind === "calendar" ? value.timezone : zone(),
    );
    if (next.kind === "interval") setUnit(3600);
    // Another set of days keeps the time of day already chosen.
    onChange(
      next.kind === "calendar" && value.kind === "calendar"
        ? { ...next, hour: value.hour, minute: value.minute }
        : next,
    );
  };
  const choose = (next: Start) => {
    if (next === "repeat") repeat("weekdays");
    else if (next === "event") onChange(startingEvent);
    else if (next === "once")
      onChange({ kind: "once", at: Math.floor(Date.now() / 1000) + 3600 });
    else onChange({ kind: "now" });
  };
  return (
    <fieldset className="task-timing">
      <legend className={legendHidden ? "sr-only" : undefined}>When</legend>
      <div className="task-timing-choices">
        <SegmentedControl<Start>
          label="When it starts"
          value={start}
          onChange={choose}
          options={
            recurringOnly
              ? STARTS.filter(
                  ({ value }) => value !== "now" && value !== "once",
                )
              : STARTS
          }
        />
        {start === "repeat" && (
          <SegmentedControl<SchedulePreset | "custom">
            label="How often"
            value={presetOf(value)}
            onChange={(preset) => {
              if (preset !== "custom") repeat(preset);
            }}
            options={[...SCHEDULE_PRESETS]}
          />
        )}
      </div>
      <div className="task-timing-fields" hidden={start === "now"}>
        {value.kind === "event" && (
          <EventTiming
            value={value}
            workspaceId={workspaceId}
            onChange={onChange}
          />
        )}
        {value.kind === "once" && (
          <>
            <TextField
              label="Start date and time"
              hideLabel
              type="datetime-local"
              value={localDateTime(new Date(value.at * 1000))}
              onChange={(e) => {
                const at = readLocalDateTime(e.target);
                if (at !== null)
                  onChange({
                    ...value,
                    at,
                  });
              }}
            />
            <Button
              size="sm"
              onClick={() =>
                onChange({
                  kind: "once",
                  at: Math.floor(Date.now() / 1000) + 3600,
                })
              }
            >
              In one hour
            </Button>
          </>
        )}
        {value.kind === "interval" && (
          <>
            <Field label="Every">
              {(field) => (
                <NumberField
                  id={field.id}
                  className="w-24"
                  aria-label="Interval amount"
                  min={1}
                  max={31536000 / unit}
                  value={value.seconds / unit}
                  onChange={(amount) =>
                    onChange({ ...value, seconds: amount * unit })
                  }
                />
              )}
            </Field>
            <Select
              label="Interval unit"
              value={String(unit)}
              onChange={(choice) => {
                const next = Number(choice);
                onChange({
                  ...value,
                  seconds: Math.min(
                    31536000,
                    Math.max(next, Math.round(value.seconds / unit) * next),
                  ),
                });
                setUnit(next);
              }}
              options={[
                { value: "60", label: "minutes" },
                { value: "3600", label: "hours" },
                { value: "86400", label: "days" },
              ]}
            />
            <TextField
              label="First run"
              type="datetime-local"
              value={localDateTime(new Date(value.anchor * 1000))}
              onChange={(e) => {
                const anchor = readLocalDateTime(e.target);
                if (anchor !== null)
                  onChange({
                    ...value,
                    anchor,
                  });
              }}
            />
          </>
        )}
        {value.kind === "calendar" && (
          <>
            <TextField
              label="Time of day"
              hideLabel
              type="time"
              value={`${String(value.hour).padStart(2, "0")}:${String(value.minute).padStart(2, "0")}`}
              onChange={(e) => {
                const [hour, minute] = e.target.value.split(":").map(Number);
                if (Number.isFinite(hour + minute))
                  onChange({ ...value, hour, minute });
              }}
            />
            <TextField
              label="Time zone"
              hideLabel
              list={zoneList}
              value={value.timezone}
              onChange={(e) => onChange({ ...value, timezone: e.target.value })}
            />
            <datalist id={zoneList}>
              {zones.map(({ name, label }) => (
                <option key={name} value={name}>
                  {label}
                </option>
              ))}
            </datalist>
            <div
              className="flex flex-wrap gap-1"
              role="group"
              aria-label="Days of the week"
            >
              {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(
                (day, i) => (
                  <Tag
                    key={day}
                    pressed={value.weekdays.includes(i)}
                    onClick={() =>
                      onChange({
                        ...value,
                        weekdays: value.weekdays.includes(i)
                          ? value.weekdays.filter((v) => v !== i)
                          : [...value.weekdays, i],
                      })
                    }
                  >
                    {day}
                  </Tag>
                ),
              )}
            </div>
          </>
        )}
      </div>
      {error ? (
        <Notice variant="inline" tone="error" role="alert">
          {error}
        </Notice>
      ) : loading ? (
        <Spinner inline label="Checking upcoming times…" />
      ) : (
        times &&
        times.length > 0 && (
          <p className="ui-muted">
            {(value.kind === "interval" || value.kind === "calendar") && (
              <>
                <strong>{describeTrigger(value)}</strong>
                <br />
              </>
            )}
            Next:{" "}
            {times
              .map((at) =>
                scheduledTime(
                  at,
                  value.kind === "calendar" ? value.timezone : zone(),
                ),
              )
              .join(" · ")}
            {value.kind === "calendar" &&
              value.timezone !== zone() &&
              ` · ${value.timezone}`}
          </p>
        )
      )}
      {value.kind === "event" && (
        <p className="ui-muted">{eventNote(value.on)}</p>
      )}
    </fieldset>
  );
}
