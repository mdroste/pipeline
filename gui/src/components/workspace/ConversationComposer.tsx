// The message box, the queue above it, and the control that sends or stops.
// Only this part reads the draft, so a key typed draws nothing else again.
import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { useAppPreferences } from "../../lib/appPreferences";
import { addressMatches, parseAddress } from "../../lib/secondModel";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import type { FileDropState } from "../../hooks/useComposerFileDrop";
import { useDraft, type DraftStore } from "../../hooks/workspace/draftStore";
import {
  addParagraph,
  focusDraftEnd,
} from "../../hooks/workspace/useDraftWriter";
import useQueuedMessages, {
  type QueueOptions,
} from "../../hooks/workspace/useQueuedMessages";
import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import Tooltip from "../../ui/Tooltip";
import { comboLabel } from "../app/shortcuts";
import { useWorkspacePaneVisible } from "../workspacePaneVisibility";
import { handleComposerKey } from "./composerKeys";
import type { ConversationProgress } from "./conversationProgress";
import PassageOpinion from "./PassageOpinion";
import { holdsOnlyPicture } from "./pastedPicture";
import QueuedMessages from "./QueuedMessages";
import {
  address,
  addressChoices,
  AddressButton,
  AddressSuggestions,
  RecipientChip,
  type SecondModelView,
} from "./SecondModelControls";

/** The open conversation's draft and what may be done with it. */
export interface ConversationDraft {
  store: DraftStore;
  onChange: (text: string) => void;
  beginQueue?: (sent: string) => ((accepted: boolean) => void) | undefined;
  /** Editing is independent of whether a turn can be submitted. */
  editable: boolean;
  /** A message can be sent now. */
  sendable: boolean;
  fieldRef: RefObject<HTMLTextAreaElement | null>;
}

/** Controls the page puts around the message box. */
export interface ComposerParts {
  /** The + menu. As a function, it is given what queues the draft without
   *  sending it, or nothing while that is not possible. */
  menu: ReactNode | ((onQueueDraft?: () => void) => ReactNode);
  contextTray: ReactNode;
  controls?: ReactNode;
  voiceChat?: ReactNode;
  /** A file drag is over the conversation, or dropped files are importing. */
  dropState?: FileDropState;
}

export default function ConversationComposer({
  sessionId,
  snapshot,
  draft: { store, onChange: onDraft, beginQueue, editable, sendable, fieldRef },
  parts: { menu, contextTray, controls, voiceChat, dropState = "idle" },
  progress,
  assistantName,
  modelName,
  second,
  queue,
  busy,
  closed,
  recall,
  stopOnEscape,
  transcriptRef,
  onPicture,
  onSend,
  onStop,
}: {
  sessionId: string | null;
  snapshot: ConversationSnapshot | null;
  draft: ConversationDraft;
  parts: ComposerParts;
  progress: ConversationProgress;
  assistantName: string;
  /** A model ID as the transcript names it. */
  modelName: (id: string) => string;
  second?: SecondModelView;
  /** Messages written while a response runs wait in this queue. */
  queue?: QueueOptions;
  /** Files or sources are being added. */
  busy: boolean;
  /** No conversation is selected, so there is nothing to write in. */
  closed: boolean;
  /** The researcher's last message, which Up brings back to an empty box. */
  recall: string;
  /** An open inspector takes Escape first. */
  stopOnEscape: boolean;
  transcriptRef: RefObject<HTMLDivElement | null>;
  /** Told whether the last thing pasted was a picture, which can't be sent. */
  onPicture: (pasted: boolean) => void;
  onSend: () => void;
  onStop: () => void;
}) {
  const { active, submitting, starting = false, stopping = false } = progress;
  const visible = useWorkspacePaneVisible();
  const draft = useDraft(store, sessionId);
  const canWrite = editable && !closed;
  // The response can finish while a follow-up is being saved. Don't offer
  // Send for the same draft until the queue has acknowledged it.
  const [queueingIn, setQueueingIn] = useState<string | null>(null);
  const queueing = queueingIn !== null && queueingIn === sessionId;
  const idle = sendable && !active && !submitting && !queueing;
  const appendToDraft = (text: string) => {
    onDraft(addParagraph(draft, text));
    focusDraftEnd(fieldRef);
  };
  // What a queued action started here finds when it finishes.
  const writer = useRef({ appendToDraft, draft, sessionId });
  writer.current = { appendToDraft, draft, sessionId };
  // A message that starts with `@` is being addressed. The menu follows the
  // name as it is typed; Escape leaves the text as it is.
  const choices = useMemo(
    () => (second ? addressChoices(second) : []),
    [second?.name, second?.choices],
  );
  const [addressClosed, setAddressClosed] = useState(false);
  // A saved draft that starts with `@` must not open the list on its own.
  const [fieldFocused, setFieldFocused] = useState(false);
  const [addressIndex, setAddressIndex] = useState(0);
  const addressing =
    second && !second.recipient && canWrite
      ? parseAddress(draft, choices)
      : null;
  const suggestions =
    addressing && "partial" in addressing && !addressClosed && fieldFocused
      ? addressMatches(addressing.partial, choices)
      : [];
  const suggested = Math.min(addressIndex, suggestions.length - 1);
  const editDraft = (next: string) => {
    onPicture(false);
    if (!next.startsWith("@")) setAddressClosed(false);
    // A typed name addresses the second model only once one is chosen:
    // choosing a model is a setting, and is always an explicit pick.
    const parsed =
      second?.name && !second.recipient ? parseAddress(next, choices) : null;
    if (parsed && "done" in parsed) {
      address(second!, parsed.done);
      onDraft(parsed.rest);
    } else onDraft(next);
  };
  const pickAddress = (id: string) => {
    if (!second) return;
    address(second, id);
    setAddressIndex(0);
    onDraft(draft.replace(/^@\S*\s*/, ""));
  };
  const firstName = second?.first ?? assistantName;
  const asked =
    second?.name && second.recipient === "second"
      ? second.name
      : second?.name && second.recipient === "both"
        ? `${firstName} and ${second.name}`
        : firstName;
  // Messages written while a response runs go to the conversation's model.
  const queued = useQueuedMessages({
    sessionId: snapshot?.session.id,
    busy: active || submitting,
    turns: snapshot?.turns ?? [],
    items: snapshot?.items ?? [],
    options: queue && {
      ...queue,
      // The queue holds messages for the conversation's own model.
      joinable: queue.joinable && !second?.live,
    },
  });
  const queueable =
    Boolean(queue) &&
    snapshot?.session.id === sessionId &&
    canWrite &&
    !second?.recipient &&
    !queueing &&
    !queued.working;
  const canQueue = queueable && active;
  const queueDraft = async (whenDone: boolean) => {
    const text = draft.trim();
    if (!queueable || !text) return;
    setQueueingIn(sessionId);
    try {
      const finish = beginQueue?.(draft);
      const accepted = await queued.enqueue(text, whenDone);
      if (finish) return finish(accepted);
      if (!accepted) return;
      // Keep what was typed while the message was being saved.
      const now = writer.current;
      if (now.sessionId !== sessionId) return;
      if (now.draft === draft) onDraft("");
      else if (now.draft.startsWith(draft))
        onDraft(now.draft.slice(draft.length).trimStart());
    } finally {
      setQueueingIn(null);
    }
  };
  const enqueue =
    canQueue && draft.trim() ? () => void queueDraft(true) : undefined;
  // With nothing running, the + menu can queue the draft without sending it.
  // The menu keeps its identity, so typing draws it again only when that
  // becomes possible or stops being so.
  const canHold = queueable && idle && Boolean(draft.trim());
  const holdDraft = useRef(() => {});
  holdDraft.current = () => {
    void queueDraft(false);
    focusDraftEnd(fieldRef);
  };
  const menuNode = useMemo(
    () =>
      typeof menu === "function"
        ? menu(canHold ? () => holdDraft.current() : undefined)
        : menu,
    [menu, canHold],
  );
  // WebKit ends an input-method composition before the Enter keydown that
  // confirms it, so that keydown alone does not report isComposing.
  const composing = useRef(false);
  const { sendShortcut } = useAppPreferences();
  const shortcut =
    sendShortcut === "enter" ? "Enter" : comboLabel(["mod", "enter"]);
  // The field grows with its content; CSS caps the height and scrolls past it.
  const fitComposer = useCallback(() => {
    const field = fieldRef.current;
    if (!field) return;
    // Collapsing the field to measure it lets the transcript grow for a
    // moment, which can clamp its scroll position; put the position back so
    // the change does not read as the researcher scrolling up.
    const transcript = transcriptRef.current;
    const top = transcript?.scrollTop;
    field.style.height = "auto";
    // A hidden pane measures zero; leave the stylesheet's minimum in charge.
    field.style.height = field.scrollHeight ? `${field.scrollHeight}px` : "";
    if (transcript && top !== undefined) transcript.scrollTop = top;
  }, [fieldRef, transcriptRef]);
  useLayoutEffect(fitComposer, [draft, fitComposer]);
  useLayoutEffect(() => {
    const field = fieldRef.current;
    if (!field || typeof ResizeObserver === "undefined") return;
    let width = field.clientWidth;
    const observer = new ResizeObserver(() => {
      if (field.clientWidth === width) return;
      width = field.clientWidth;
      fitComposer();
    });
    observer.observe(field);
    return () => observer.disconnect();
  }, [fitComposer, fieldRef]);
  return (
    <div className="workspace-composer-dock" aria-busy={busy}>
      <div className="workspace-composer-column">
        <QueuedMessages
          queue={queued}
          name={firstName}
          busy={active || submitting}
          workspaceId={snapshot?.session.workspaceId}
          modelName={modelName}
          onEdit={(row) =>
            void queued.cancel(row).then((removed) => {
              if (!removed) return;
              const now = writer.current;
              const append =
                now.sessionId === sessionId ? now.appendToDraft : appendToDraft;
              append(row.request.text);
            })
          }
          onCopyToDraft={(row) => appendToDraft(row.request.text)}
        />
        <div
          className="workspace-composer"
          data-drop={dropState === "idle" ? undefined : dropState}
        >
          {dropState !== "idle" && (
            <div className="workspace-composer-drop" role="status">
              <Icon name="import" />
              {dropState === "over"
                ? "Drop to add these files to the conversation"
                : "Adding files…"}
            </div>
          )}
          {contextTray}
          {second && <RecipientChip second={second} />}
          {second && (
            <PassageOpinion
              second={second}
              container={transcriptRef}
              disabled={!idle}
            />
          )}
          {second && (
            <AddressSuggestions
              anchorRef={fieldRef}
              heading={
                second.name ? "Send this message to" : "Add a second model"
              }
              choices={suggestions}
              index={suggested}
              onPick={pickAddress}
              onClose={() => setAddressClosed(true)}
            />
          )}
          <textarea
            ref={fieldRef}
            aria-label="Message"
            value={draft}
            disabled={closed}
            readOnly={!editable}
            onChange={(event) => editDraft(event.target.value)}
            onPaste={(event) =>
              onPicture(canWrite && holdsOnlyPicture(event.clipboardData))
            }
            onFocus={() => setFieldFocused(true)}
            onBlur={() => setFieldFocused(false)}
            onCompositionStart={() => {
              composing.current = true;
            }}
            onCompositionEnd={() => {
              window.setTimeout(() => {
                composing.current = false;
              });
            }}
            onKeyDown={(event) =>
              handleComposerKey(event, {
                composing: composing.current,
                suggestions: suggestions.length,
                suggested,
                onSuggest: setAddressIndex,
                onPickSuggestion: () => pickAddress(suggestions[suggested].id),
                onCloseSuggestions: () => setAddressClosed(true),
                addressed: Boolean(second?.recipient),
                onClearAddress: () => second?.setRecipient(null),
                sendShortcut,
                onSend: idle && draft.trim() ? onSend : undefined,
                onQueue: enqueue,
                onStop:
                  active && !starting && !stopping && stopOnEscape
                    ? onStop
                    : undefined,
                onRecall:
                  canWrite && !draft && recall
                    ? () => appendToDraft(recall)
                    : undefined,
              })
            }
            placeholder={
              active && canQueue
                ? `Write your next message. It sends when ${firstName} finishes.`
                : second?.name && !second.recipient
                  ? `Ask ${firstName}… @ for ${second.name}`
                  : snapshot?.session.workspaceId
                    ? `Ask ${asked} about this project…`
                    : `Ask ${asked}…`
            }
            rows={1}
            className="workspace-composer-input"
          />
          <div className="workspace-composer-actions">
            <div className="workspace-composer-leading">
              {menuNode}
              {controls}
              {second?.name && !closed && (
                <AddressButton second={second} disabled={!editable} />
              )}
            </div>
            {visible &&
              !busy &&
              !draft &&
              !second?.recipient &&
              dropState === "idle" &&
              voiceChat}
            {enqueue && (
              <Button
                size="sm"
                className="workspace-queue-button"
                tooltip={`Queue for ${firstName} after this answer (${shortcut})`}
                onClick={() => {
                  fieldRef.current?.focus({ preventScroll: true });
                  enqueue();
                }}
              >
                Queue
              </Button>
            )}
            {/* One control in one place: Send when idle, Stop while working. */}
            <Tooltip
              label={
                starting
                  ? "Sending…"
                  : active
                    ? "Stop (Esc)"
                    : `Send (${shortcut})`
              }
            >
              <button
                type="button"
                disabled={
                  active ? starting || stopping : !idle || !draft.trim()
                }
                onClick={() => (active ? onStop() : onSend())}
                className="workspace-send-button"
                aria-label={
                  active && !starting
                    ? stopping
                      ? "Stopping…"
                      : "Stop answer"
                    : starting || submitting
                      ? "Sending…"
                      : "Send"
                }
              >
                <Icon
                  size="sm"
                  name={active && !starting ? "stop" : "arrow-up"}
                />
              </button>
            </Tooltip>
          </div>
        </div>
      </div>
    </div>
  );
}
