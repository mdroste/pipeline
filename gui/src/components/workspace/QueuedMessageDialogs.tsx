// What a queued message goes out with. QueuedMessageDetails shows what is
// saved with one. QueuedMessageReview compares that with the conversation as
// it is now, for a message that has waited; Update message saves the current
// state with it and sends nothing.
import type { ReactNode } from "react";
import { copyText } from "../../lib/clipboard";
import type { ContextItem } from "../../lib/deskClient";
import { displayPath } from "../../lib/displayPath";
import type { Followup, FollowupContextReview } from "../../lib/programClient";
import { effortLabel } from "../../lib/thinkingLevels";
import { turnFailureReason } from "../../lib/workspaceTurnLabels";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import { Fact, Facts } from "../../ui/Facts";
import Notice from "../../ui/Notice";
import { SOURCE_ROLES, sourceKey, useSourceTitles } from "./composerSources";

/** Why the last attempt to send a message was refused, if it was. */
export function refusal(row: Followup): string | null {
  const attempt = (
    row.result as {
      lastAttempt?: { notSent?: boolean; error?: { message?: unknown } };
    } | null
  )?.lastAttempt;
  const message = attempt?.notSent ? attempt.error?.message : null;
  return typeof message === "string"
    ? message.replace(/^task_busy: /, "")
    : null;
}

/** Why a message was not sent, or why its answer failed. */
function reason(row: Followup): string | null {
  const result = row.result as {
    receipt?: { error?: unknown } | null;
    transport?: { error?: unknown } | null;
  } | null;
  return (
    turnFailureReason(result?.receipt?.error) ??
    turnFailureReason(result?.transport?.error) ??
    refusal(row)
  );
}

/** What commands may do under a saved access profile. */
const commandAccess = (profile: string) =>
  [
    profile.includes("edit") ? "Can change files" : "Read only",
    profile.endsWith("-network") ? "internet access" : "no internet access",
  ].join(" · ");

function Sources({
  items,
  title,
}: {
  items: readonly ContextItem[];
  title: (item: ContextItem) => string;
}) {
  if (!items.length) return "None";
  return (
    <ul>
      {items.map((item) => (
        <li key={sourceKey(item.object)}>
          {title(item)}
          {item.role !== "source" && (
            <span className="text-ink-muted">
              {" "}
              · {SOURCE_ROLES[item.role] ?? item.role}
            </span>
          )}
        </li>
      ))}
    </ul>
  );
}

function ModelFacts({
  request,
  modelName,
}: {
  request: Followup["request"];
  modelName: (id: string) => string;
}) {
  return (
    <>
      <Fact label="Model">
        {request.model ? modelName(request.model) : "The conversation’s model"}
      </Fact>
      <Fact label="Thinking">
        {request.effort ? effortLabel(request.effort) : "Default"}
      </Fact>
    </>
  );
}

/** Everything saved, for a problem report. */
function CopyDetails({ record }: { record: unknown }) {
  return (
    <Button
      variant="quiet"
      className="mr-auto"
      onClick={() => void copyText(JSON.stringify(record, null, 2), "details")}
    >
      Copy details
    </Button>
  );
}

const MessageText = ({ children }: { children: ReactNode }) => (
  <p className="max-h-60 overflow-y-auto whitespace-pre-wrap break-words">
    {children}
  </p>
);

export function QueuedMessageDetails({
  row,
  status,
  workspaceId,
  modelName,
  onClose,
}: {
  row: Followup;
  /** Where the message stands, in the words of the list that opened this. */
  status: string;
  workspaceId: string | null | undefined;
  modelName: (id: string) => string;
  onClose: () => void;
}) {
  const { request } = row;
  const items = request.context?.items ?? [];
  const title = useSourceTitles(workspaceId, items);
  const why = reason(row);
  return (
    <Dialog
      open
      onClose={onClose}
      title="Queued message"
      bodyClassName="space-y-4"
      footer={
        <>
          <CopyDetails record={row} />
          <Button data-autofocus onClick={onClose}>
            Close
          </Button>
        </>
      }
    >
      <MessageText>{request.text}</MessageText>
      <Facts>
        <Fact label="Status">{status}</Fact>
        {why && <Fact label="Reason">{why}</Fact>}
        <ModelFacts request={request} modelName={modelName} />
        {request.binding && (
          <Fact label="Working folder">
            {displayPath(request.binding.runtimeRoot)}
          </Fact>
        )}
        <Fact label="Sources">
          <Sources items={items} title={title} />
        </Fact>
      </Facts>
    </Dialog>
  );
}

const sameSources = (a: readonly ContextItem[], b: readonly ContextItem[]) =>
  a.length === b.length &&
  a.every(
    (item, index) =>
      item.role === b[index].role &&
      sourceKey(item.object) === sourceKey(b[index].object),
  );

export function QueuedMessageReview({
  row,
  review,
  workspaceId,
  modelName,
  disabled,
  onUpdate,
  onClose,
}: {
  row: Followup;
  review: FollowupContextReview;
  workspaceId: string | null | undefined;
  modelName: (id: string) => string;
  /** An answer is running or the queue is changing. */
  disabled: boolean;
  onUpdate: () => void;
  onClose: () => void;
}) {
  const { request, settings } = review;
  const saved = row.request.binding;
  const before = review.previousContext.items;
  const now = request.context.items;
  const title = useSourceTitles(workspaceId, [...before, ...now]);
  const sourcesChanged = !sameSources(before, now);
  const folderChanged = review.previousRoot !== request.binding.runtimeRoot;
  const accessBefore =
    saved.permissionProfile && saved.permissionProfile !== settings.permissions
      ? commandAccess(saved.permissionProfile)
      : null;
  const profileChanged = Boolean(
    saved.presetId &&
    request.binding.presetId &&
    saved.presetId !== request.binding.presetId,
  );
  const changes = [
    review.conversationChanged && "The conversation has newer messages.",
    sourcesChanged && "The sources are different.",
    folderChanged && "The working folder is different.",
    profileChanged && "The assistant profile is different.",
    accessBefore && "What commands may do is different.",
    review.settingsChanged &&
      !profileChanged &&
      !accessBefore &&
      "The assistant settings are different.",
    review.modelReset &&
      `The conversation uses another connection, so its own model answers${
        review.previousModel
          ? ` instead of ${modelName(review.previousModel)}`
          : ""
      }.`,
  ].filter((change): change is string => Boolean(change));
  return (
    <Dialog
      open
      onClose={onClose}
      title="Review sources before sending"
      bodyClassName="space-y-4"
      footer={
        <>
          <CopyDetails record={{ saved: row, review }} />
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            data-autofocus
            disabled={disabled}
            onClick={onUpdate}
          >
            Update message
          </Button>
        </>
      }
    >
      <MessageText>{request.text}</MessageText>
      {changes.length ? (
        <Notice title="Changed since you queued this message">
          <ul className="list-disc pl-4">
            {changes.map((change) => (
              <li key={change}>{change}</li>
            ))}
          </ul>
        </Notice>
      ) : (
        <p className="text-ink-muted">
          Nothing has changed since you queued this message.
        </p>
      )}
      <Facts>
        <Fact label="Sources">
          <Sources items={now} title={title} />
        </Fact>
        {sourcesChanged && (
          <Fact label="Sources when queued">
            <Sources items={before} title={title} />
          </Fact>
        )}
        <ModelFacts request={request} modelName={modelName} />
        <Fact label="Assistant profile">{settings.preset}</Fact>
        <Fact label="Commands">{commandAccess(settings.permissions)}</Fact>
        {accessBefore && (
          <Fact label="Commands when queued">{accessBefore}</Fact>
        )}
        <Fact label="Project">{review.workspaceName ?? "Unfiled"}</Fact>
        <Fact label="Working folder">
          {displayPath(request.binding.runtimeRoot)}
        </Fact>
        {folderChanged && (
          <Fact label="Folder when queued">
            {displayPath(review.previousRoot)}
          </Fact>
        )}
      </Facts>
    </Dialog>
  );
}
