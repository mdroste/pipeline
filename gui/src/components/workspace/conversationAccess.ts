// One name for what the assistant may do in a conversation. It joins two saved
// settings: the access mode (read only or edits) and how tool requests are
// approved. The composer's Access selector, the approval cards and the guides
// use these words; the saved values stay as they are.
import type { ChatApprovalMode } from "../../lib/workbench/runtimeTypes";
import {
  isApiProvider,
  type ConversationProvider,
} from "../../lib/workspaceProviders";

export type AccessLevel = "read" | "ask" | "review" | "free";
export type AccessMode = "inspect" | "edit";

export interface AccessOption {
  level: AccessLevel;
  label: string;
  /** The first word, for a narrow message box. */
  short: string;
  description: string;
}

/**
 * The choices a connection offers. API and local connections have no approval
 * prompts, so they only choose between reading and editing.
 */
export function accessOptions(
  assistant: string,
  approvals: boolean,
): AccessOption[] {
  const read: AccessOption = {
    level: "read",
    label: "Read only",
    short: "Read",
    description: approvals
      ? "Reads project files and asks before anything else."
      : "Reads project files and explains what it finds.",
  };
  const free: AccessOption = {
    level: "free",
    label: "Work freely",
    short: "Work",
    description: "Edits files and runs allowed commands without asking.",
  };
  if (!approvals) return [read, free];
  return [
    read,
    {
      level: "ask",
      label: "Ask before changes",
      short: "Ask",
      description:
        "Asks before changing project files or running commands you haven’t tested. Edits to a review copy aren’t asked about, because you review them afterwards.",
    },
    {
      level: "review",
      label: "Automatic review",
      short: "Review",
      description: `Edits files without asking. ${assistant} reviews requests to run commands and allows the ones it judges safe.`,
    },
    free,
  ];
}

/**
 * What the conversation may do now. `mode` is its saved access mode or the one
 * it inherits. Approvals say how edits are approved, not whether they are
 * allowed, so without a mode the level is unknown and null.
 */
export function accessLevel(
  mode: AccessMode,
  approvalMode: ChatApprovalMode,
  approvals: boolean,
): AccessLevel;
export function accessLevel(
  mode: AccessMode | null,
  approvalMode: ChatApprovalMode,
  approvals: boolean,
): AccessLevel | null;
export function accessLevel(
  mode: AccessMode | null,
  approvalMode: ChatApprovalMode,
  approvals: boolean,
): AccessLevel | null {
  if (!mode) return null;
  if (mode === "inspect") return "read";
  if (!approvals) return "free";
  return approvalMode === "sandbox"
    ? "free"
    : approvalMode === "auto"
      ? "review"
      : "ask";
}

/** The saved settings behind a choice. */
export function accessSettings(level: AccessLevel): {
  mode: AccessMode;
  approvalMode: ChatApprovalMode;
} {
  switch (level) {
    case "read":
      return { mode: "inspect", approvalMode: "ask" };
    case "review":
      return { mode: "edit", approvalMode: "auto" };
    case "free":
      return { mode: "edit", approvalMode: "sandbox" };
    default:
      return { mode: "edit", approvalMode: "ask" };
  }
}

/** The conversation's own access mode, when it set one. */
export function savedAccessMode(
  overrides: Record<string, unknown> | null | undefined,
): AccessMode | null {
  const mode = overrides?.mode;
  return mode === "inspect" || mode === "edit" ? mode : null;
}

/**
 * The approval setting the backend applies while a conversation has not chosen
 * one (`workbench/runtime/submission.rs`). Both Claude Code connections run
 * sandboxed commands without prompts; ChatGPT asks.
 */
export function defaultApprovalMode(
  runtime: ConversationProvider | undefined,
): ChatApprovalMode {
  return runtime === "claude" || runtime === "claude-code-api"
    ? "sandbox"
    : "ask";
}

/** The saved approval setting, or the connection's default. */
export function savedApprovalMode(
  saved: unknown,
  runtime: ConversationProvider | undefined,
): ChatApprovalMode {
  return saved === "ask" || saved === "auto" || saved === "sandbox"
    ? saved
    : defaultApprovalMode(runtime);
}

/**
 * The Access label for a conversation: its own access mode, or the one it
 * inherits, with its approvals. Undefined when neither mode is known.
 */
export function accessLabel(
  overrides: Record<string, unknown> | null | undefined,
  runtime: ConversationProvider,
  assistant: string,
  inheritedMode?: AccessMode | null,
): string | undefined {
  const approvals = !isApiProvider(runtime);
  const level = accessLevel(
    savedAccessMode(overrides) ?? inheritedMode ?? null,
    savedApprovalMode(overrides?.approvalMode, runtime),
    approvals,
  );
  return accessOptions(assistant, approvals).find(
    (option) => option.level === level,
  )?.label;
}
