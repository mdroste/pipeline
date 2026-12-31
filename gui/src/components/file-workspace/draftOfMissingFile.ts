// A draft whose file was moved or deleted outside Pipeline. Save and Compare
// both need that file, so Files and the manuscript editor offer to save the
// draft as a new file, or to discard it. The backend never replaces a file that
// is there, and callers keep the draft until the new file holds it.
import { invalidEntryName } from "../../lib/fileTree";
import { promptDialog } from "../DialogService";

export const MISSING_FILE = "This file was moved or deleted.";
export const MISSING_WITH_DRAFT = `${MISSING_FILE} Your draft is still open.`;
/** Shown once a draft is held against a file that changed under it. */
export const COMPARED_WITH_DRAFT =
  "Your draft is now compared with the current file. Saving replaces the current file with your draft.";

export const isFileMissing = (cause: unknown) =>
  (cause as { code?: unknown } | null)?.code === "file_missing";

/** Asks where the draft of `path` goes. Null when the researcher cancels.
 * Throws, in words for the page, when the name can't be used. */
export async function askNewFilePath(path: string): Promise<string | null> {
  const answer = await promptDialog(
    `${path} was moved or deleted. Your draft will be saved as a new file.`,
    {
      title: "Save as a new file",
      label: "File name",
      defaultValue: path,
      confirmLabel: "Save",
    },
  );
  if (answer === null) return null;
  const target = answer.trim();
  const problem = target.split("/").map(invalidEntryName).find(Boolean);
  if (problem) throw new Error(`Couldn’t save your draft. ${problem}`);
  return target;
}

export const hasOwnDraft = (path: string) =>
  `${path} has an unsaved draft of its own. Choose another name.`;
export const alreadyExists = (path: string) =>
  `${path} already exists, so your draft was not saved there. Choose another name.`;
