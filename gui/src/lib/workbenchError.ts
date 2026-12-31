interface StructuredWorkbenchError {
  message?: unknown;
  recovery?: unknown;
}

function nonEmptyString(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const text = value.trim();
  // An earlier String(error) leaves this text behind; it tells a reader nothing.
  return text && text !== "[object Object]" ? text : null;
}

/** Storage refusals that reach researchers, in the app's own words. */
const PLAIN_TEXT: [RegExp, string][] = [
  [
    /Cannot (?:create a session for|move a conversation into) an archived workspace\.?/g,
    "This project is in Trash. Restore it to continue.",
  ],
];

/** Rewrite a known internal refusal in plain language; other text is kept. */
export function plainErrorText(text: string): string {
  return PLAIN_TEXT.reduce(
    (current, [pattern, plain]) => current.replace(pattern, plain),
    text,
  );
}

/** The same record with its reason in plain language (unchanged when plain). */
export function withPlainReason<T extends { reason?: string | null }>(
  value: T,
): T {
  const reason = value?.reason;
  if (!reason) return value;
  const plain = plainErrorText(reason);
  return plain === reason ? value : { ...value, reason: plain };
}

/** The same event with its detail in plain language (unchanged when plain). */
function withPlainDetail<T extends { detail: string }>(value: T): T {
  if (typeof value?.detail !== "string") return value;
  const plain = plainErrorText(value.detail);
  return plain === value.detail ? value : { ...value, detail: plain };
}

/** Records read for display, with their reasons in plain language. */
export function withPlainReasons<T extends { reason?: string | null }>(
  values: T[],
): T[] {
  return Array.isArray(values) ? values.map(withPlainReason) : values;
}

/** Events read for display, with their details in plain language. */
export function withPlainDetails<T extends { detail: string }>(
  values: T[],
): T[] {
  return Array.isArray(values) ? values.map(withPlainDetail) : values;
}

/** Nothing in the error says what went wrong, so this says where to take it. */
const UNEXPLAINED =
  "Pipeline couldn’t complete this action. If it keeps happening, choose Report a problem in Help.";

function rawWorkbenchErrorMessage(cause: unknown): string {
  if (cause instanceof Error) {
    return nonEmptyString(cause.message) ?? UNEXPLAINED;
  }

  const direct = nonEmptyString(cause);
  if (direct) return direct;

  if (cause && typeof cause === "object") {
    const structured = cause as StructuredWorkbenchError;
    const message = nonEmptyString(structured.message);
    const recovery = nonEmptyString(structured.recovery);
    if (message && recovery && recovery !== message)
      return `${message} ${recovery}`;
    if (message) return message;
    if (recovery) return recovery;
  }

  return UNEXPLAINED;
}

/**
 * Tauri preserves serializable Rust command errors as objects. Coercing one
 * with String(error) hides its useful message behind "[object Object]".
 */
export function workbenchErrorMessage(cause: unknown): string {
  return plainErrorText(rawWorkbenchErrorMessage(cause));
}

/**
 * The one shape for "this didn't work": what failed, then why. Pass the act
 * without a full stop, such as `couldnt("open this file", error)`.
 */
export function couldnt(act: string, cause: unknown): string {
  return `Couldn’t ${act}. ${workbenchErrorMessage(cause)}`;
}
