/**
 * The card for an approval, permission, or question the assistant is waiting
 * on. It reads in one order: a question title, the assistant's reason, the
 * command, plain facts, then the decision. The card is neutral; only its small
 * leading icon carries color. Each button sends that request's own decision
 * once and never retries.
 */
import { displayPath } from "../lib/displayPath";
import { useId, useState, type ReactNode } from "react";
import type {
  ApprovalDetails as Approval,
  PermissionDetails as Permission,
  RequestQuestion,
  WorkbenchEvent,
} from "../lib/workbench/runtimeTypes";
import Button from "../ui/Button";
import Radio from "../ui/Radio";
import Tooltip from "../ui/Tooltip";
import { Icon, type IconName } from "../ui/icons";
import { input } from "../ui/classes";
import { formatBytes } from "./artifact-explorer/format";
import {
  describeAccess,
  describeAccessText,
  type AccessSummary,
} from "./workspaceRequestAccess";

/** Long diffs stay inspectable without letting one approval flood the page. */
const DIFF_PREVIEW_CHARACTERS = 20_000;
const FILE_LIST_LIMIT = 50;

const text = (value: unknown) =>
  typeof value === "string" && value.trim() ? value : null;

/** The select's value for the free-text choice. Options use their position. */
const OTHER_CHOICE = "other";

/** How a question was answered: a listed option, or the researcher's own words. */
interface Answer {
  choice: string;
  written: string;
}

/** What a question's answer says, or null while it has none. */
function answerText(question: RequestQuestion, answer: Answer | undefined) {
  if (!question.options.length || answer?.choice === OTHER_CHOICE)
    return text(answer?.written);
  return question.options[Number(answer?.choice || NaN)]?.label ?? null;
}

interface FileChange {
  path: string;
  action: string;
  diff: string | null;
  /** Said under the file: where a download came from, and what the diff can't
   * show. */
  notes?: string[];
}
function fileChanges(
  approval: Approval | null,
  item: unknown,
): FileChange[] | null {
  if (approval?.changes)
    return approval.changes.map(
      ({ path, created, diff, notes, source, bytes }) => ({
        path,
        action: created ? "Create" : "Edit",
        diff: text(diff),
        notes: [
          ...(source
            ? [
                `Downloaded from ${source}${bytes === null ? "" : ` (${formatBytes(bytes)})`}`,
              ]
            : []),
          ...notes,
        ],
      }),
    );
  const changes =
    item && typeof item === "object"
      ? (item as Record<string, unknown>).changes
      : null;
  if (!Array.isArray(changes)) return null;
  return changes.flatMap((change) => {
    if (!change || typeof change !== "object") return [];
    const { path, kind, diff } = change as Record<string, unknown>;
    if (typeof path !== "string") return [];
    const type =
      kind && typeof kind === "object"
        ? (kind as Record<string, unknown>).type
        : kind;
    const moveTo =
      kind && typeof kind === "object"
        ? text((kind as Record<string, unknown>).move_path)
        : null;
    const action =
      type === "add"
        ? "Create"
        : type === "delete"
          ? "Delete"
          : moveTo
            ? `Move to ${moveTo} and edit`
            : "Edit";
    return [{ path, action, diff: text(diff) }];
  });
}

/** The command and diff blocks: quiet, monospace, and bounded. */
const pre =
  "max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-ui-sm border border-line bg-sunken px-2.5 py-1.5 font-mono text-ui-meta leading-relaxed text-ink";
const disclosure = "cursor-pointer text-ink-muted hover:text-ink";

/** The assistant's own words, set apart from Pipeline's description. */
function Reason({ text }: { text: string }) {
  return (
    <p className="text-ink-muted">
      <span className="font-medium">Assistant’s explanation:</span> {text}
    </p>
  );
}

/** One plain fact, such as the folder a command runs in. */
function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <p className="break-all">
      <span className="text-ink-muted">{label}:</span> {children}
    </p>
  );
}

/** Readable access lines with the raw request behind Show details. The raw
 * request opens by itself when the lines can't describe all of it. */
function AccessLines({
  summary,
  raw,
}: {
  summary: AccessSummary | null;
  raw: string;
}) {
  if (!summary) return <pre className={pre}>{raw}</pre>;
  return (
    <>
      {summary.lines.length > 0 ? (
        <ul className="space-y-0.5">
          {summary.lines.map((line, index) => (
            <li key={`${line}-${index}`} className="break-all">
              {line}
            </li>
          ))}
        </ul>
      ) : (
        !summary.undescribed && <p>No additional access listed.</p>
      )}
      {summary.undescribed && (
        <p>
          Part of this request can’t be shown as a list. Read it in the details.
        </p>
      )}
      <details open={summary.undescribed || undefined}>
        <summary className={disclosure}>Show details</summary>
        <pre className={`${pre} mt-1`}>{raw}</pre>
      </details>
    </>
  );
}

/** What a command or file-change approval would allow, shown before any decision. */
function ApprovalDetails({
  approval,
  item,
}: {
  approval: Approval | null;
  item: unknown;
}) {
  const reason = approval?.reason;
  const command = approval?.command;
  const cwd = approval?.cwd;
  const network = approval?.network;
  const amendment = approval?.suggestedRule ?? [];
  const grantRoot = approval?.grantRoot;
  const permissions = approval?.extraPermissions ?? null;
  const rules = approval?.suggestedNetworkRules ?? [];
  const isFileChange = approval?.type === "fileChange";
  const changes = isFileChange ? fileChanges(approval, item) : null;
  if (
    !reason &&
    !command &&
    !cwd &&
    !network &&
    !amendment.length &&
    !grantRoot &&
    permissions === null &&
    !rules.length &&
    !isFileChange
  )
    return (
      <p className="mt-1 text-ink-muted">
        Review this request before continuing.
      </p>
    );
  return (
    <div className="mt-1 space-y-2">
      {reason && <Reason text={reason} />}
      {command && <pre className={pre}>{command}</pre>}
      {(cwd || network) && (
        <div>
          {cwd && <Fact label="Folder">{displayPath(cwd)}</Fact>}
          {network && <Fact label="Network">{network}</Fact>}
        </div>
      )}
      {permissions !== null && (
        <div className="space-y-1">
          <p className="font-medium">Allow once also grants</p>
          <AccessLines
            summary={describeAccessText(permissions)}
            raw={permissions}
          />
        </div>
      )}
      {amendment.length > 0 && (
        <div>
          <p className="text-ink-muted">
            Suggested command rule — not applied by Allow once
          </p>
          <pre className={`${pre} mt-1`}>{amendment.join(" ")}</pre>
        </div>
      )}
      {rules.length > 0 && (
        <div>
          <p className="text-ink-muted">
            Suggested network rules — not applied by Allow once
          </p>
          <pre className={`${pre} mt-1`}>{rules.join("\n")}</pre>
        </div>
      )}
      {isFileChange &&
        (changes?.length ? (
          <div>
            <ul className="space-y-0.5">
              {changes.slice(0, FILE_LIST_LIMIT).map((change, index) => (
                <li key={`${change.path}-${index}`} className="break-all">
                  {change.action}: <code>{change.path}</code>
                  {change.notes?.map((note) => (
                    <p
                      key={note}
                      className="text-ink-muted [overflow-wrap:anywhere] [word-break:normal]"
                    >
                      {note}
                    </p>
                  ))}
                </li>
              ))}
            </ul>
            {changes.length > FILE_LIST_LIMIT && (
              <p>and {changes.length - FILE_LIST_LIMIT} more files</p>
            )}
            {changes.some((change) => change.diff) && (
              <details className="mt-1">
                <summary className={disclosure}>Show changes</summary>
                <pre className={`${pre} mt-1`}>
                  {(() => {
                    const diff = changes
                      .filter((change) => change.diff)
                      .map((change) => `${change.path}\n${change.diff}`)
                      .join("\n\n");
                    return diff.length > DIFF_PREVIEW_CHARACTERS
                      ? `${diff.slice(0, DIFF_PREVIEW_CHARACTERS)}\n… (shortened)`
                      : diff;
                  })()}
                </pre>
              </details>
            )}
          </div>
        ) : (
          <p>Pipeline can’t show which files this change would edit.</p>
        ))}
      {grantRoot && (
        <div>
          <p className="font-medium">
            Also asks to write anywhere in this folder for the rest of this
            conversation
          </p>
          <pre className={`${pre} mt-1`}>{displayPath(grantRoot)}</pre>
        </div>
      )}
    </div>
  );
}

/** What a permission request would grant, as readable lines. */
function PermissionDetails({ permission }: { permission: Permission }) {
  return (
    <div className="mt-1 space-y-2">
      {permission.reason && <Reason text={permission.reason} />}
      <Fact label="Folder">
        {displayPath(permission.cwd) ?? "Not specified"}
      </Fact>
      <div className="space-y-1">
        <AccessLines
          summary={describeAccess(permission.permissions)}
          raw={JSON.stringify(permission.permissions ?? {}, null, 2)}
        />
      </div>
      <p className="text-ink-muted">Applies until this response finishes</p>
    </div>
  );
}

/** The question a request's card asks the researcher. */
export function requestTitle(event: WorkbenchEvent, item?: unknown): string {
  const details = event.details ?? null;
  switch (event.method) {
    case "item/tool/requestUserInput": {
      const count = details?.type === "question" ? details.questions.length : 0;
      return count > 1 ? `Answer ${count} questions?` : "Answer a question?";
    }
    case "item/permissions/requestApproval":
      return "Allow more access?";
    case "item/commandExecution/requestApproval":
    case "claude/bash/requestApproval":
      return "Run a command?";
    case "item/fileChange/requestApproval":
    case "pipeline/fileChange/requestApproval": {
      const approval = details?.type === "fileChange" ? details : null;
      const changes = fileChanges(approval, item) ?? [];
      if (!changes.length) return "Edit files?";
      const verb = changes.every((change) => change.action === "Create")
        ? "Create"
        : "Edit";
      return changes.length === 1
        ? `${verb} 1 file?`
        : `${verb} ${changes.length} files?`;
    }
    default:
      return "Allow this request?";
  }
}

/** The small leading mark, the card's only color. */
function requestIcon(event: WorkbenchEvent): IconName {
  switch (event.method) {
    case "item/tool/requestUserInput":
      return "help";
    case "item/permissions/requestApproval":
      return "lock";
    case "item/fileChange/requestApproval":
    case "pipeline/fileChange/requestApproval":
      return "file";
    case "item/commandExecution/requestApproval":
    case "claude/bash/requestApproval":
      return "code";
    default:
      return "warning";
  }
}

/** What a pending request asks, read-only, for lists outside its
 * conversation. Answering stays in the conversation's own card. */
export function RequestSummary({ event }: { event: WorkbenchEvent }) {
  const details = event.details ?? null;
  return (
    <div className="min-w-0 break-words">
      <p className="font-medium text-ink">{requestTitle(event)}</p>
      {details?.type === "command" && (
        <ApprovalDetails approval={details} item={null} />
      )}
      {(details?.type === "fileChange" || details?.type === "permission") &&
        details.reason && (
          <div className="mt-1">
            <Reason text={details.reason} />
          </div>
        )}
      {details?.type === "question" &&
        details.questions.map((question) => (
          <p key={question.id} className="mt-1 whitespace-pre-wrap">
            {question.question}
          </p>
        ))}
      <p className="mt-1">
        {details?.type === "question"
          ? "Open the conversation to answer."
          : details?.type === "fileChange"
            ? "Open the conversation to see the files and decide."
            : "Open the conversation to decide."}
      </p>
    </div>
  );
}

/** An approval, permission, or question the assistant is waiting on. */
export default function RequestCard({
  event,
  item = null,
  onResolve,
}: {
  event: WorkbenchEvent;
  /** The live or saved item the request refers to, such as a file change. */
  item?: unknown;
  onResolve: (
    event: WorkbenchEvent,
    result?: Record<string, unknown>,
  ) => void | Promise<void>;
}) {
  const group = useId();
  const [resolving, setResolving] = useState(false);
  const resolve = async (result?: Record<string, unknown>) => {
    setResolving(true);
    try {
      await onResolve(event, result);
    } finally {
      setResolving(false);
    }
  };
  const details = event.details ?? null;
  const questions = details?.type === "question" ? details.questions : [];
  const permission = details?.type === "permission" ? details : null;
  const approval =
    details?.type === "command" || details?.type === "fileChange"
      ? details
      : null;
  const [answers, setAnswers] = useState<Record<string, Answer>>({});
  const updateAnswer = (id: string, change: Partial<Answer>) =>
    setAnswers((old) => ({
      ...old,
      [id]: { ...(old[id] ?? { choice: "", written: "" }), ...change },
    }));
  const allAnswered =
    questions.length > 0 &&
    questions.every(
      (question) => answerText(question, answers[question.id]) !== null,
    );
  const isQuestion = event.method === "item/tool/requestUserInput";
  const isPermission = event.method === "item/permissions/requestApproval";
  const isApproval = !isQuestion && !isPermission;
  const unknownGrant = approval?.unknownGrant ?? false;
  // A request without Pipeline's record has nothing to show, so nothing to allow.
  const withheld =
    (isApproval && (unknownGrant || !approval?.allowOffered)) ||
    (isPermission && !permission);
  const title = useId();
  return (
    <div
      role="group"
      aria-labelledby={title}
      // The approval pill moves focus here; Tab then reaches the choices.
      tabIndex={-1}
      className="workspace-request-card mt-2 min-w-0 break-words rounded-ui-md border border-line bg-raised px-3.5 py-3 text-ui-label leading-relaxed text-ink shadow-ui-1 first:mt-0"
    >
      <div className="flex items-start gap-2.5">
        <span className="mt-0.5 flex-none text-warning">
          <Icon name={requestIcon(event)} className="h-4 w-4" />
        </span>
        <div className="min-w-0 flex-1">
          <h3 id={title} className="text-ui-body font-semibold">
            {requestTitle(event, item)}
          </h3>
          {isApproval && <ApprovalDetails approval={approval} item={item} />}
          {permission && <PermissionDetails permission={permission} />}
          {questions.map((question) => {
            const { id, header, options, question: prompt } = question;
            const answer = answers[id];
            const written = (label?: string) => (
              <input
                type={question.secret ? "password" : "text"}
                aria-label={label}
                value={answer?.written ?? ""}
                onChange={(e) => updateAnswer(id, { written: e.target.value })}
                className={`${input} mt-1`}
              />
            );
            const row = "rounded-ui-sm border border-line bg-surface p-2";
            return (
              <div key={id} className="mt-2">
                {header && header !== prompt && (
                  <div className="text-ui-meta font-medium text-ink-muted">
                    {header}
                  </div>
                )}
                {options.length ? (
                  <fieldset>
                    <legend className="font-medium">{prompt}</legend>
                    <div className="mt-1 space-y-1">
                      {options.map((option, index) => {
                        const description = option.description?.trim();
                        return (
                          <Radio
                            key={index}
                            name={`${group}-${id}`}
                            value={String(index)}
                            checked={answer?.choice === String(index)}
                            onChange={(choice) => updateAnswer(id, { choice })}
                            label={option.label}
                            description={
                              description && (
                                <span className="whitespace-pre-wrap">
                                  {description}
                                </span>
                              )
                            }
                            className={row}
                          />
                        );
                      })}
                      {question.allowsOther && (
                        <Radio
                          name={`${group}-${id}`}
                          value={OTHER_CHOICE}
                          checked={answer?.choice === OTHER_CHOICE}
                          onChange={(choice) => updateAnswer(id, { choice })}
                          label="Other…"
                          className={row}
                        />
                      )}
                    </div>
                    {answer?.choice === OTHER_CHOICE &&
                      written(`Your answer to: ${prompt}`)}
                  </fieldset>
                ) : (
                  <label className="block">
                    <span className="block font-medium">{prompt}</span>
                    {written()}
                  </label>
                )}
              </div>
            );
          })}
          {withheld && (
            <p className="mt-2">
              {unknownGrant
                ? "Allow once is unavailable: Pipeline cannot show the full access requested."
                : `${isPermission ? "Allow for this response" : "Allow once"} is not available for this request.`}
            </p>
          )}
          <div className="mt-3 flex flex-wrap gap-2">
            {!withheld && (
              <Button
                variant="primary"
                disabled={resolving || (isQuestion && !allAnswered)}
                onClick={() => {
                  if (isQuestion) {
                    void resolve({
                      answers: Object.fromEntries(
                        questions.map((question) => [
                          question.id,
                          {
                            answers: [
                              answerText(question, answers[question.id]),
                            ],
                          },
                        ]),
                      ),
                    });
                  } else if (isPermission) {
                    void resolve({
                      permissions: permission?.permissions,
                      scope: "turn",
                    });
                  } else {
                    void resolve({ decision: "accept" });
                  }
                }}
              >
                {isQuestion
                  ? "Submit"
                  : isPermission
                    ? "Allow for this response"
                    : "Allow once"}
              </Button>
            )}
            {isApproval && event.canRemember && !withheld && (
              <Tooltip label="Allows this exact command again later in this conversation">
                <Button
                  disabled={resolving}
                  onClick={() => void resolve({ decision: "alwaysAllow" })}
                >
                  Always allow in this conversation
                </Button>
              </Tooltip>
            )}
            <Button
              disabled={resolving}
              onClick={() => {
                if (isQuestion) void resolve();
                else if (isPermission)
                  void resolve({ permissions: {}, scope: "turn" });
                else
                  void resolve({
                    decision: approval?.declineDecision ?? "decline",
                  });
              }}
            >
              Decline
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}
