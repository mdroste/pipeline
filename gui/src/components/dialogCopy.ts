// Wording for DialogService's confirm and prompt dialogs when a caller leaves
// out the title or the button label. Every caller should pass both: a
// specific title ("Discard unsaved changes?") and a button that names the
// action ("Discard changes"). These fallbacks only keep an older call from
// reading like a system prompt ("Please confirm", a red "Continue").

export interface DialogCopyRequest {
  kind: "confirm" | "prompt";
  message: string;
  title?: string;
  confirmLabel?: string;
  destructive?: boolean;
  acknowledgeOnly?: boolean;
}

export interface DialogCopy {
  title: string;
  /** The body under the title; empty when the title already says it all. */
  message: string;
  confirmLabel: string;
}

const MAX_TITLE = 120;

/** The question the message asks, as a title, and the rest as its body. */
function splitQuestion(
  message: string,
): { title: string; body: string } | null {
  const text = message.trim();
  // An opening paragraph that is a question: "Import step “Methods”?\n\n…".
  const [opening, ...rest] = text.split(/\n\s*\n/);
  const first = opening.trim();
  if (
    rest.length &&
    first.endsWith("?") &&
    !/[.!:]\s/.test(first) &&
    first.length <= MAX_TITLE
  )
    return { title: first, body: rest.join("\n\n").trim() };
  // Otherwise the last sentence when it is a question: "You have unsaved
  // changes. Leave and discard them?"
  const match = /([^.!?:\n]+\?)\s*$/.exec(text);
  if (!match) return null;
  const title = match[1].trim();
  const body = text.slice(0, match.index).trim();
  // A question cut out of the middle of a sentence is no title.
  if (title.length > MAX_TITLE || (body && !/[.!:]$/.test(body))) return null;
  return { title, body };
}

// The first verb that names what the button does; checked in this order.
const ACTIONS: [RegExp, string][] = [
  [/\bdiscard\b/i, "Discard changes"],
  [/\bdelete\b/i, "Delete"],
  [/\bremove\b/i, "Remove"],
  [/\bimport\b/i, "Import"],
  [/\bexport\b/i, "Export"],
  [/\bswitch\b/i, "Switch"],
  [/\bleave\b/i, "Leave"],
  [/\bsave\b/i, "Save"],
];

function actionLabel(text: string): string | null {
  return ACTIONS.find(([pattern]) => pattern.test(text))?.[1] ?? null;
}

export function dialogCopy(request: DialogCopyRequest): DialogCopy {
  const question =
    request.kind === "confirm" && !request.title
      ? splitQuestion(request.message)
      : null;
  const title =
    request.title ||
    question?.title ||
    (request.kind === "prompt"
      ? "Enter a value"
      : request.acknowledgeOnly
        ? "Notice"
        : "Are you sure?");
  const message = question ? question.body : request.message;
  const confirmLabel =
    request.confirmLabel ||
    (request.kind === "prompt"
      ? "Save"
      : request.acknowledgeOnly
        ? "Close"
        : (actionLabel(question?.title ?? request.message) ?? "Continue"));
  return { title, message, confirmLabel };
}

/**
 * Logs, in development builds only, a dialog that relies on these fallbacks,
 * so the caller can be given its own wording.
 */
export function warnGenericDialog(request: DialogCopyRequest) {
  if (!import.meta.env.DEV || import.meta.env.MODE === "test") return;
  const missing = [
    !request.title && "title",
    !request.confirmLabel && "confirmLabel",
  ].filter(Boolean);
  if (missing.length)
    console.warn(
      `${request.kind} dialog without ${missing.join(" or ")}: give it specific wording.`,
      request.message,
    );
}
