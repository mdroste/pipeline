// Thinking levels: their names, their menu, and which one a review sends.
import type { SelectOption } from "../ui/Select";

/** A thinking level as every model control names it. */
export const effortLabel = (value: string): string =>
  ({
    none: "None",
    minimal: "Minimal",
    low: "Low",
    medium: "Medium",
    high: "High",
    xhigh: "Extra high",
    max: "Maximum",
    ultra: "Ultra",
  })[value] ?? value.charAt(0).toUpperCase() + value.slice(1);

export interface ThinkingLevel {
  level: string;
  description?: string;
}

/** What a Thinking menu offers: what leaving it unset means, a saved level
 * the model does not list, then the levels it does. */
export function thinkingOptions({
  value,
  levels,
  unset,
  loaded = true,
}: {
  value: string;
  levels: readonly ThinkingLevel[];
  /** Null when a level has to be named. */
  unset: { label: string; description?: string } | null;
  /** False until the model's own levels are known. */
  loaded?: boolean;
}): SelectOption[] {
  const unlisted = value && !levels.some(({ level }) => level === value);
  return [
    ...(unset ? [{ value: "", ...unset }] : []),
    ...(unlisted
      ? [
          {
            value,
            label: `${effortLabel(value)}${loaded ? " · unavailable" : ""}`,
          },
        ]
      : []),
    ...levels.map(({ level, description }) => ({
      value: level,
      label: effortLabel(level),
      description: description === effortLabel(level) ? undefined : description,
    })),
  ];
}

const LADDER = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/** The level a review sends for the one chosen: itself when the model lists
 *  it, else the nearest one below. Mirrors `connections/thinking.rs`. */
export function nearestLevel(levels: string[], chosen: string): string {
  if (!chosen || !levels.length || levels.includes(chosen)) return chosen;
  const wanted = LADDER.indexOf(chosen);
  if (wanted < 0) return "";
  const listed = LADDER.filter(
    (level) => levels.includes(level) && level !== "none",
  );
  return (
    listed.filter((level) => LADDER.indexOf(level) <= wanted).pop() ??
    listed[0] ??
    ""
  );
}
