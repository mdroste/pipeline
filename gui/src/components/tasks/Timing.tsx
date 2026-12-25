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
import {
  localDateTime,
  localDateTimeHint,
  readLocalDateTime,
} from "../../lib/localDateTime";
import { NumberField } from "./NumberField";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import { EventTiming, eventNote, startingEvent } from "./EventTiming";
import { workbenchErrorMessage } from "../../lib/workbenchError";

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
  const [times, setTimes] = useState<number[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [unit, setUnit] = useState(
    value.kind === "interval" ? intervalUnit(value.seconds) : 86400,
  );
  const zoneList = useId();
  const hintId = useId();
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
  useEffect(() => {
    let current = true;
    setError("");
    setTimes([]);
    // Event timing has no times to show.
    if (value.kind === "event") {
      setLoading(false);
      return;
    }
    setLoading(true);
    void taskClient
      .times(value)
      .then((v) => {
        if (current) {
          setTimes(v);
          setLoading(false);
        }
      })
      .catch((e) => {
        if (current) {
          setError(workbenchErrorMessage(e));
          setLoading(false);
        }
      });
    return () => {
      current = false;
    };
  }, [value]);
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
            <input
              className="ui-input"
              aria-label="Start date and time"
              aria-describedby={hintId}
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
            <button
              type="button"
              className="ui-button ui-button--sm"
              onClick={() =>
                onChange({
                  kind: "once",
                  at: Math.floor(Date.now() / 1000) + 3600,
                })
              }
            >
              In one hour
            </button>
          </>
        )}
        {value.kind === "interval" && (
          <>
            <label className="task-field">
              Every{" "}
              <NumberField
                aria-label="Interval amount"
                min={1}
                max={31536000 / unit}
                value={value.seconds / unit}
                onChange={(amount) =>
                  onChange({ ...value, seconds: amount * unit })
                }
              />{" "}
            </label>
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
            <label className="task-field">
              First run{" "}
              <input
                className="ui-input"
                aria-label="First run"
                aria-describedby={hintId}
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
            </label>
          </>
        )}
        {value.kind === "calendar" && (
          <>
            <input
              className="ui-input"
              aria-label="Time of day"
              type="time"
              value={`${String(value.hour).padStart(2, "0")}:${String(value.minute).padStart(2, "0")}`}
              onChange={(e) => {
                const [hour, minute] = e.target.value.split(":").map(Number);
                if (Number.isFinite(hour + minute))
                  onChange({ ...value, hour, minute });
              }}
            />
            <input
              className="ui-input"
              aria-label="Time zone"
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
            <p className="task-muted">
              {zoneLabel(value.timezone)}
              {value.timezone === zone() ? " · This computer’s time zone" : ""}
            </p>
            <div className="task-weekdays" aria-label="Days of the week">
              {["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(
                (day, i) => (
                  <button
                    key={day}
                    type="button"
                    className="ui-button ui-button--sm"
                    aria-pressed={value.weekdays.includes(i)}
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
                  </button>
                ),
              )}
            </div>
          </>
        )}
      </div>
      {(value.kind === "once" || value.kind === "interval") && (
        <p className="task-muted" id={hintId}>
          {localDateTimeHint}
        </p>
      )}
      {error ? (
        <p role="alert">{error}</p>
      ) : loading ? (
        <p className="task-muted" role="status">
          Checking upcoming times…
        </p>
      ) : (
        times.length > 0 && (
          <p className="task-muted">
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
              .join(" · ")}{" "}
            · {value.kind === "calendar" ? value.timezone : zone()}
          </p>
        )
      )}
      {value.kind === "event" ? (
        <p className="task-muted">{eventNote(value.on)}</p>
      ) : (
        value.kind !== "now" && (
          <p className="task-muted">
            Requires Pipeline to be running and this computer awake. Missed runs
            combine into one; runs never overlap.
          </p>
        )
      )}
    </fieldset>
  );
}
