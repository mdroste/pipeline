// What the assistant may do, in the words every page uses. The Access menu by
// the message box offers four levels. Projects, guided tasks and assistant
// profiles save only whether project files may change, because each
// conversation decides how requests are approved. The saved values are not
// these words, and stay as they are.

/** A level of the Access menu (`components/workspace/conversationAccess.ts`). */
export type AccessLevel = "read" | "ask" | "review" | "free";
/** The saved access mode behind a level. */
export type AccessMode = "inspect" | "edit";

export const ACCESS_LEVELS: Readonly<Record<AccessLevel, string>> = {
  read: "Read only",
  ask: "Ask before changes",
  review: "Automatic review",
  free: "Work freely",
};

/** What Read only means, for a sentence or a description. */
export const READ_ONLY_MEANING =
  "Assistants can read project files but not change them.";

/** The setting where only reading or editing can be chosen, and its choices. */
export const FILE_CHANGES_ALLOWED = "File changes allowed";
export const FILE_CHANGES_CHOICES: { value: AccessMode; label: string }[] = [
  { value: "inspect", label: "No" },
  { value: "edit", label: "Yes" },
];
