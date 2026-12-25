// The words the Changes page uses for an edit's files, and which saves were the
// researcher's own.
import type { Application } from "../../../lib/projectClient";

/** What happened to each file of an acceptance, in plain words. */
const FILE_STATES: Record<string, string> = {
  pending: "Not copied",
  applied: "Copied to your folder",
  restored: "Original restored",
};
export const ownSave = ({ origin, state }: Application) =>
  state !== "imported" && (origin === "researcher" || origin === "unknown");
export const fileState = (state: string) =>
  FILE_STATES[state] ?? state.replaceAll("_", " ");

/** Why a file is not in an edit's copy. */
export const LEFT_OUT = {
  link: "a link",
  large: "over 32 MB",
  space: "the copy is full",
  online: "online only",
  unreadable: "couldn't be read",
};
export const fileList = (files: string[]) =>
  files.length > 20
    ? `${files.slice(0, 20).join(", ")}, and ${files.length - 20} more`
    : files.join(", ");
