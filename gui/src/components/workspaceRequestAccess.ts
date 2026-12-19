/**
 * Readable lines for the access a request asks for, such as "Write to
 * ~/data" or "Network: allowed". Presentation only: the request card still
 * sends the request's own grant back unchanged, and the raw request stays one
 * click away. A part these lines cannot name is reported, never dropped, so
 * the card can open the raw request instead of implying the list is complete.
 */
import { displayPath } from "../lib/displayPath";

export interface AccessSummary {
  lines: string[];
  /** Part of the request has no readable line. */
  undescribed: boolean;
}

type Fields = Record<string, unknown>;

const fields = (value: unknown): Fields | null =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Fields)
    : null;

const filled = (value: unknown): value is string =>
  typeof value === "string" && value.trim() !== "";

/** Where an entry applies, in words, or null for a shape this can't name. */
function place(path: unknown): string | null {
  const entry = fields(path);
  if (entry?.type === "path" && filled(entry.path))
    return displayPath(entry.path);
  if (entry?.type === "glob_pattern" && filled(entry.pattern))
    return `files matching ${entry.pattern}`;
  if (entry?.type !== "special") return null;
  const special = fields(entry.value);
  const subpath = filled(special?.subpath) ? special.subpath : null;
  switch (special?.kind) {
    case "root":
      return "every folder on this computer";
    case "minimal":
      return "the system files commands need";
    case "project_roots":
      return subpath
        ? `${subpath} in the project folder`
        : "the project folder";
    case "tmpdir":
      return "the temporary folder";
    case "slash_tmp":
      return "/tmp";
    case "unknown":
      return filled(special.path)
        ? [displayPath(special.path), subpath].filter(Boolean).join("/")
        : null;
    default:
      return null;
  }
}

const VERB: Record<string, string> = {
  read: "Read",
  write: "Write to",
  deny: "No access to",
};

/** Describes a permission profile: `fileSystem` and `network`, by the pinned protocol. */
export function describeAccess(profile: unknown): AccessSummary {
  const lines: string[] = [];
  let undescribed = false;
  if (profile == null) return { lines, undescribed };
  const request = fields(profile);
  if (!request) return { lines, undescribed: true };
  for (const [key, value] of Object.entries(request)) {
    if (value == null) continue;
    const group = fields(value);
    if (key === "network" && group) {
      for (const [field, setting] of Object.entries(group)) {
        if (setting == null) continue;
        if (field === "enabled" && typeof setting === "boolean")
          lines.push(setting ? "Network: allowed" : "Network: none");
        else undescribed = true;
      }
    } else if (key === "fileSystem" && group) {
      for (const [field, setting] of Object.entries(group)) {
        if (setting == null) continue;
        if ((field === "read" || field === "write") && Array.isArray(setting)) {
          for (const path of setting) {
            if (filled(path)) lines.push(`${VERB[field]} ${displayPath(path)}`);
            else undescribed = true;
          }
        } else if (field === "entries" && Array.isArray(setting)) {
          for (const entry of setting) {
            const { access, path } = fields(entry) ?? {};
            const where = place(path);
            if (typeof access === "string" && VERB[access] && where)
              lines.push(`${VERB[access]} ${where}`);
            else undescribed = true;
          }
        } else if (
          field === "globScanMaxDepth" &&
          typeof setting === "number"
        ) {
          lines.push(
            `Patterns search up to ${setting} folder ${setting === 1 ? "level" : "levels"} deep`,
          );
        } else undescribed = true;
      }
    } else undescribed = true;
  }
  return { lines, undescribed };
}

/** The same description for a grant Pipeline recorded as JSON text, or null when it doesn't parse. */
export function describeAccessText(json: string): AccessSummary | null {
  try {
    return describeAccess(JSON.parse(json));
  } catch {
    return null;
  }
}
