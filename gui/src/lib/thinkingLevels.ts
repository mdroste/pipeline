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
