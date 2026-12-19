/**
 * The conversation's second model: another connection that gives a second
 * opinion or answers a message addressed to it. The host runs its turns
 * read-only (`workbench/second.rs`).
 */
import { newOperation } from "./workspaceSessionState";
import {
  conversationProvider,
  conversationProviders,
  providerName,
  type ConversationProvider,
} from "./workspaceProviders";
import type { ConversationTurn } from "./workbench/sessionTypes";

/** What the second model was asked for. */
export type SecondKind = "opinion" | "independent" | "reply";

/** Who the next message is for, besides the conversation's own model. */
export type Recipient = "second" | "both";

/**
 * The name an assistant's messages carry, while streaming and once saved: the
 * model family, as the native history names each speaker for the models
 * (`workbench/second.rs`, `speaker`). The connection is a setting, not an
 * author.
 */
export function assistantLabel(runtime: unknown): string {
  switch (runtime) {
    case "claude":
    case "claude-code-api":
    case "anthropic-api":
      return "Claude";
    case "openai-api":
      return "OpenAI";
    case "google-api":
      return "Gemini";
    case "local":
      return "Local model";
    default:
      return "ChatGPT";
  }
}

/**
 * The model that wrote a saved answer, for the note after its author, such as
 * "Opus" in "Claude · Opus". Empty when the answer did not record one.
 */
export function answerModel(payload: Record<string, unknown> | null) {
  const model = payload?.model;
  return typeof model === "string" ? model.trim() : "";
}

/** A connection as a choice: where two connections share a family. */
function connectionChoiceLabel(runtime: ConversationProvider): string {
  return runtime === "claude" ? "Claude" : providerName(runtime);
}

/** The second model: its connection, and its model and thinking level. */
export interface SecondChoice {
  runtime: ConversationProvider;
  /** Empty for the connection's automatic model. */
  model: string;
  /** Empty for the model's default thinking. */
  effort: string;
}

/** The saved second model, when it is a different connection from the first. */
export function secondModelSetting(
  overrides: Record<string, unknown> | null | undefined,
): SecondChoice | null {
  const saved = overrides?.secondModel;
  if (!saved || typeof saved !== "object") return null;
  const { runtime, model, effort } = saved as Record<string, unknown>;
  const known = conversationProviders.find((p) => p.value === runtime)?.value;
  if (!known || known === conversationProvider(overrides?.runtime)) return null;
  const text = (value: unknown) => (typeof value === "string" ? value : "");
  return { runtime: known, model: text(model), effort: text(effort) };
}

/** The saved second model's connection. */
export function secondModel(
  overrides: Record<string, unknown> | null | undefined,
): ConversationProvider | null {
  return secondModelSetting(overrides)?.runtime ?? null;
}

/** What is saved under `secondModel`: only the choices that were made. */
export function savedSecondModel(choice: SecondChoice | null) {
  if (!choice) return null;
  return {
    runtime: choice.runtime,
    ...(choice.model ? { model: choice.model } : {}),
    ...(choice.model && choice.effort ? { effort: choice.effort } : {}),
  };
}

/** The connections that can be second to `first`. */
export function secondModelChoices(first: ConversationProvider) {
  return conversationProviders
    .filter((provider) => provider.value !== first)
    .map((provider) => ({
      value: provider.value,
      label: connectionChoiceLabel(provider.value),
    }));
}

/** The host reads the kind back from this ID, and so does every device. */
export function secondSubmissionId(kind: SecondKind) {
  return newOperation(`second-${kind}`);
}

export function secondKind(
  submissionId: string | null | undefined,
): SecondKind | null {
  const match = /^second-(opinion|independent|reply)-/.exec(submissionId ?? "");
  return match ? (match[1] as SecondKind) : null;
}

/** The second model's turns among `turns`, by turn ID. */
export function secondTurns(turns: readonly ConversationTurn[]) {
  const kinds = new Map<string, SecondKind>();
  for (const turn of turns) {
    const kind = secondKind(turn.clientSubmissionId);
    if (kind) kinds.set(turn.id, kind);
  }
  return kinds;
}

/** What follows the second model's name above one of its messages. */
export function secondNote(kind: SecondKind | null | undefined) {
  return kind === "opinion"
    ? "second opinion"
    : kind === "independent"
      ? "answered independently"
      : null;
}

/** Saved as the request for a second opinion. The transcript does not show it. */
export const OPINION_REQUEST = "Second opinion on the answer above.";

/**
 * Saved as the request for a second opinion on a selected passage. Unlike the
 * plain request, the transcript shows it, so readers see what was checked.
 */
export function passageRequest(passage: string) {
  const quote = passage
    .trim()
    .split("\n")
    .map((line) => (line.trim() ? `> ${line}` : ">"))
    .join("\n");
  return `Second opinion on this passage:\n\n${quote}`;
}

/** Sent to the first model, as the researcher's message, after a second opinion. */
export function respondRequest(second: string) {
  return `Respond to ${second}'s second opinion above. Say which points you accept and which you dispute, with the evidence, then give your revised answer.`;
}

/**
 * The model a message that starts with `@` is addressed to. `partial` is the
 * name still being typed, for the menu; `done` is a finished name followed by
 * the message, which is returned without it.
 */
export function parseAddress(
  draft: string,
  choices: readonly { id: string; label: string }[],
): { partial: string } | { done: string; rest: string } | null {
  const match = /^@(\S*)(\s+)?/.exec(draft);
  if (!match) return null;
  const typed = match[1].toLowerCase();
  if (match[2] === undefined) return { partial: typed };
  const hit = addressMatches(typed, choices);
  return typed && hit.length === 1
    ? { done: hit[0].id, rest: draft.slice(match[0].length) }
    : null;
}

export function addressMatches<T extends { label: string }>(
  typed: string,
  choices: readonly T[],
): T[] {
  return choices.filter((choice) =>
    choice.label.toLowerCase().replace(/\s+/g, "").startsWith(typed),
  );
}
