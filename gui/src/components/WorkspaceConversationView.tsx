import { startTiming } from "../lib/performanceTrace";
import ConversationReadingArea from "./workspace/ConversationReadingArea";
import { useWorkspacePaneVisible } from "./workspacePaneVisibility";
import { useAppPreferences, shouldSendMessage } from "../lib/appPreferences";
import { isMac } from "../lib/platform";
import {
  fromResearcher,
  payloadText,
  roleFor,
  quotedReply,
  TRANSCRIPT_WINDOW,
} from "../lib/workspaceTranscript";
import {
  addressMatches,
  assistantLabel,
  parseAddress,
  secondNote,
  secondTurns,
} from "../lib/secondModel";
import {
  address,
  addressChoices,
  AddressButton,
  AddressSuggestions,
  RecipientChip,
  SecondOpinionButton,
  type SecondModelView,
} from "./workspace/SecondModelControls";
import PassageOpinion from "./workspace/PassageOpinion";
import {
  Fragment,
  Suspense,
  useEffect,
  useCallback,
  useDeferredValue,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { FileNavigationContext } from "./file-workspace/FileNavigation";
import { appEvents } from "../lib/appEvents";
import { conversationClient } from "../lib/workbench/conversationClient";
import type { FileLocation } from "../lib/fileLinks";
import { turnFailures } from "../lib/workspaceTurnLabels";
import type { MutableRefObject, ReactNode, RefObject } from "react";
import {
  TranscriptMessage,
  MessageMenuItems,
  TranscriptMarkdown,
  preloadTranscript,
} from "./transcriptPreload";
import type { MessageMenuTarget } from "./MessageMenuItems";
import { ContextMenu, useContextMenu, type ContextMenuController } from "../ui";
import useTranscriptFollow from "../hooks/workspace/useTranscriptFollow";
import type { StreamStore } from "../hooks/workspace/streamStore";
import WorkspaceIcon from "./WorkspaceIcon";
import Tooltip from "../ui/Tooltip";
import { Icon } from "../ui/icons";
import type { FileDropState } from "../hooks/useComposerFileDrop";
import "./WorkspaceTranscript.css";
import "./WorkspaceComposer.css";
import "../ui/page.css";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../lib/workbench/sessionTypes";
import ReportIssueLink from "./ReportIssueLink";
interface Props {
  assistantName?: string;
  /** The conversation's second model. Absent where one cannot be used. */
  second?: SecondModelView;
  taskCards?: ReactNode;
  inspector?: ReactNode;
  inspectorOpen?: boolean;
  inspectorTitle?: string;
  onCloseInspector?: () => void;
  composerControls?: ReactNode;
  composerSetup?: ReactNode;
  voiceChat?: ReactNode;
  /** A file drag is over the conversation, or dropped files are importing. */
  dropState?: FileDropState;
  header: ReactNode;
  onOpenFile?: (location: FileLocation) => void;
  requests: ReactNode;
  composerMenu: ReactNode;
  contextTray: ReactNode;
  snapshot: ConversationSnapshot | null;
  renderedItems: TranscriptItem[];
  totalItems: number;
  hasEarlier?: boolean;
  loadingEarlier?: boolean;
  pendingUser: string | null;
  streamStore: StreamStore;
  selectedMessage: string | null;
  transcriptStart: number;
  transcriptEnd: number;
  transcriptRef: RefObject<HTMLDivElement | null>;
  messageRef: RefObject<HTMLTextAreaElement | null>;
  error: string | null;
  /** A neutral update, such as a response the researcher stopped. */
  notice?: string | null;
  /** Something the researcher should check, though the response may have finished. */
  warnings?: string[];
  draft: string;
  disabled: boolean;
  /** Draft editing is independent of whether a turn can be submitted. */
  canEditDraft?: boolean;
  active: boolean;
  submitting: boolean;
  contextBusy: boolean;
  onDraft: (text: string) => void;
  onSend: () => void;
  onStop: () => void;
  stopping?: boolean;
  /** Set only while no conversation is selected, when the composer cannot open. */
  onNewConversation?: () => void;
  onLatest: () => void;
  onEarlier: () => void;
  onNewer: () => void;
  /** Shared with the controller: whether the latest message stays in view. */
  followLatestRef: MutableRefObject<boolean>;
}
type MessageMenu = ContextMenuController<MessageMenuTarget>["onContextMenu"];
/** Why a turn did not finish. Saved with the turn, so it stays in the transcript. */
function TurnFailure({ text, onMenu }: { text: string; onMenu?: MessageMenu }) {
  return (
    <p
      className="my-2 text-sm text-danger"
      onContextMenu={onMenu?.({ kind: "failure", text })}
    >
      {text}
    </p>
  );
}
/** The answer as it arrives. Flushes re-render this message and nothing else. */
function LiveMessage({
  store,
  assistantName,
  note,
  active,
  onMenu,
}: {
  store: StreamStore;
  assistantName: string;
  /** What a second model's answer is, after its name. */
  note?: string | null;
  active: boolean;
  onMenu?: MessageMenu;
}) {
  const stream = useSyncExternalStore(store.subscribe, store.get);
  // Streamed Markdown may lag a frame behind so typing stays responsive.
  const deferredStream = useDeferredValue(stream);
  const paint = useRef<ReturnType<typeof startTiming>>(undefined);
  useLayoutEffect(() => {
    if (!stream) paint.current = undefined;
    else paint.current ??= startTiming("stream-paint");
  }, [stream]);
  useLayoutEffect(() => {
    if (!paint.current || !deferredStream) return;
    const frame = requestAnimationFrame(() => {
      paint.current?.();
      paint.current = undefined;
    });
    return () => cancelAnimationFrame(frame);
  }, [deferredStream]);
  if (!stream) return null;
  return (
    <article
      className="workspace-message workspace-message--assistant"
      data-second={note !== undefined || undefined}
      onContextMenu={onMenu?.({ kind: "streaming", text: stream })}
    >
      <div className="workspace-message-author">
        <span className="workspace-assistant-mark">
          <WorkspaceIcon name="message" size={14} />
        </span>
        {assistantName}
        {note && <span className="workspace-message-note">· {note}</span>}
        {/* A finished answer stays here until the transcript reloads. */}
        {active && (
          <span className="ml-1 h-1.5 w-1.5 rounded-full bg-current motion-safe:animate-pulse" />
        )}
      </div>
      <div className="workspace-message-body">
        <Suspense
          fallback={
            <span className="whitespace-pre-wrap">{deferredStream}</span>
          }
        >
          <TranscriptMarkdown text={deferredStream} />
        </Suspense>
      </div>
    </article>
  );
}

export default function WorkspaceConversationView({
  assistantName = "ChatGPT",
  second,
  taskCards,
  inspector,
  inspectorOpen = Boolean(inspector),
  inspectorTitle = "Inspector",
  onCloseInspector,
  composerControls,
  composerSetup,
  voiceChat,
  dropState = "idle",
  header,
  onOpenFile,
  requests,
  composerMenu,
  contextTray,
  snapshot,
  renderedItems,
  totalItems,
  hasEarlier = false,
  loadingEarlier = false,
  pendingUser,
  streamStore,
  selectedMessage,
  transcriptStart,
  transcriptEnd,
  transcriptRef,
  messageRef,
  error,
  notice = null,
  warnings = [],
  draft,
  disabled,
  canEditDraft = !disabled,
  active,
  submitting,
  contextBusy,
  onDraft,
  onSend: sendMessage,
  onStop: stopMessage,
  stopping = false,
  onNewConversation,
  onLatest,
  onEarlier,
  onNewer,
  followLatestRef,
}: Props) {
  const visible = useWorkspacePaneVisible();
  const sendTiming = useRef<ReturnType<typeof startTiming>>(undefined);
  const stopTiming = useRef<ReturnType<typeof startTiming>>(undefined);
  const onSend = () => {
    sendTiming.current = startTiming("send-pending");
    sendMessage();
  };
  const onStop = () => {
    stopTiming.current = startTiming("stop-pending");
    stopMessage();
  };
  // Measure local acknowledgement separately from any model wait.
  useLayoutEffect(() => {
    const send = (pendingUser || submitting || active) && sendTiming.current;
    const stop = (stopping || !active) && stopTiming.current;
    if (!send && !stop) return;
    const frame = requestAnimationFrame(() => {
      if (send && send === sendTiming.current) {
        send();
        sendTiming.current = undefined;
      }
      if (stop && stop === stopTiming.current) {
        stop();
        stopTiming.current = undefined;
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [pendingUser, submitting, active, stopping]);
  useEffect(
    () => () => {
      sendTiming.current = stopTiming.current = undefined;
    },
    [snapshot?.session.id],
  );
  const streaming = useSyncExternalStore(streamStore.subscribe, () =>
    Boolean(streamStore.get()),
  );
  const showMessages = Boolean(
    renderedItems.length || pendingUser || streaming,
  );
  useEffect(() => {
    if (visible && showMessages) void preloadTranscript();
  }, [visible, showMessages]);
  const { following, follow, beforePaging, scrollHandlers } =
    useTranscriptFollow({
      transcriptRef,
      followLatestRef,
      sessionId: snapshot?.session.id,
      streaming,
      pendingUser,
      items: renderedItems,
      start: transcriptStart,
      end: transcriptEnd,
      total: totalItems,
      loadingEarlier,
    });
  const failures = useMemo(
    () => turnFailures(snapshot?.turns ?? [], renderedItems),
    [snapshot?.turns, renderedItems],
  );
  // One menu for every message. Its handlers keep their identity, so saved
  // messages do not render again while the researcher types.
  const messageMenu = useContextMenu<MessageMenuTarget>();
  const quote =
    canEditDraft && !onNewConversation
      ? (text: string) => {
          onDraft(
            draft.trim()
              ? `${draft.trimEnd()}\n\n${quotedReply(text)}`
              : quotedReply(text),
          );
          // After the menu has handed focus back to the message.
          requestAnimationFrame(() => {
            const field = messageRef.current;
            if (!field) return;
            field.focus();
            field.setSelectionRange(field.value.length, field.value.length);
          });
        }
      : undefined;
  // Which of the saved turns were the second model's, and what for.
  const secondKinds = useMemo(
    () => secondTurns(snapshot?.turns ?? []),
    [snapshot?.turns],
  );
  const idle = !disabled && !active && !submitting;
  // One identity for every message, so asking from the menu re-renders none.
  const askOpinion = useRef(second?.askOpinion);
  askOpinion.current = second?.askOpinion;
  const opinionFromMenu = useCallback(
    (id: string) => askOpinion.current?.(id),
    [],
  );
  const newest =
    transcriptEnd >= totalItems
      ? renderedItems[renderedItems.length - 1]
      : null;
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
    second && !second.recipient && canEditDraft && !onNewConversation
      ? parseAddress(draft, choices)
      : null;
  const suggestions =
    addressing && "partial" in addressing && !addressClosed && fieldFocused
      ? addressMatches(addressing.partial, choices)
      : [];
  const suggested = Math.min(addressIndex, suggestions.length - 1);
  const editDraft = (next: string) => {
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
  const liveName = second?.live && second.name ? second.name : assistantName;
  const asked =
    second?.name && second.recipient === "second"
      ? second.name
      : second?.name && second.recipient === "both"
        ? `${firstName} and ${second.name}`
        : firstName;
  // WebKit ends an input-method composition before the Enter keydown that
  // confirms it, so that keydown alone does not report isComposing.
  const composing = useRef(false);
  const fileNavigation = useMemo(() => {
    const sessionId = snapshot?.session.id;
    if (!sessionId) return null;
    const checkpointId = snapshot.session.overrides?.projectCheckpointId;
    return {
      path: "conversation.md",
      root: checkpointId ? undefined : (snapshot.workspace?.root ?? undefined),
      open: onOpenFile ?? (() => {}),
      openAbsolute: onOpenFile ?? (() => {}),
      image: async (path: string) => {
        const file = await conversationClient.readConversationFile(
          sessionId,
          path,
        );
        if (!file.base64 || !file.mime.startsWith("image/"))
          throw new Error("Image unavailable");
        return `data:${file.mime};base64,${file.base64}`;
      },
    };
  }, [
    snapshot?.session.id,
    snapshot?.workspace?.root,
    snapshot?.session.overrides?.projectCheckpointId,
    onOpenFile,
  ]);
  const { sendShortcut, answerBubbles } = useAppPreferences();
  const shortcut =
    sendShortcut === "enter" ? "Enter" : `${isMac ? "⌘" : "Ctrl+"}Enter`;
  // The field grows with its content; CSS caps the height and scrolls past it.
  const fitComposer = useCallback(() => {
    const field = messageRef.current;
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
  }, [messageRef, transcriptRef]);
  useLayoutEffect(fitComposer, [draft, fitComposer]);
  useLayoutEffect(() => {
    const field = messageRef.current;
    if (!field || typeof ResizeObserver === "undefined") return;
    let width = field.clientWidth;
    const observer = new ResizeObserver(() => {
      if (field.clientWidth === width) return;
      width = field.clientWidth;
      fitComposer();
    });
    observer.observe(field);
    return () => observer.disconnect();
  }, [fitComposer, messageRef]);
  return (
    <FileNavigationContext.Provider value={fileNavigation}>
      {header}
      {snapshot?.session.overrides?.automaticWorkingCopy === true &&
        snapshot.workspace && (
          <div className="border-b border-line px-4 py-2 text-ui-meta">
            Changes stay in a separate copy until you accept them.{" "}
            <button
              className="underline"
              onClick={() =>
                appEvents.emit("workspace-destination", {
                  workspaceId: snapshot.workspace!.id,
                  tab: "edits",
                })
              }
            >
              Review edits
            </button>
          </div>
        )}
      <ConversationReadingArea
        inspector={inspector}
        open={inspectorOpen}
        title={inspectorTitle}
        onClose={onCloseInspector}
      >
        <div
          ref={transcriptRef}
          {...scrollHandlers}
          className="workspace-transcript min-h-0 flex-1 overflow-auto"
        >
          <div
            className="workspace-transcript-content"
            data-answer-bubbles={answerBubbles}
          >
            {(!snapshot ||
              (!totalItems && !hasEarlier && !pendingUser && !streaming)) && (
              <div className="workspace-chat-empty">
                <WorkspaceIcon
                  name="message"
                  size={30}
                  style={{ margin: "0 auto" }}
                />
                <h2>
                  {snapshot
                    ? "What are you working on?"
                    : "Start a conversation"}
                </h2>
                {snapshot && <p>Ask a question or add files.</p>}
                {onNewConversation && (
                  <button
                    type="button"
                    className="ui-page-button primary"
                    onClick={onNewConversation}
                  >
                    New conversation
                  </button>
                )}
              </div>
            )}
            {(transcriptStart > 0 || hasEarlier) && (
              <button
                type="button"
                onClick={() => {
                  beforePaging("earlier");
                  onEarlier();
                }}
                disabled={loadingEarlier}
                className="mx-auto block rounded border px-3 py-2 text-ui-label text-ink-muted"
              >
                {loadingEarlier
                  ? "Loading earlier messages…"
                  : "Show earlier messages"}
              </button>
            )}
            <Suspense
              fallback={
                <span role="status" className="text-ui-label text-ink-muted">
                  Loading messages…
                </span>
              }
            >
              {renderedItems.map((item) => {
                const text = payloadText(item);
                const failure = failures.afterItem.get(item.id);
                const kind = item.turnId ? secondKinds.get(item.turnId) : null;
                const mine = fromResearcher(item);
                const last = item.id === newest?.id;
                return (
                  <Fragment key={item.id}>
                    {text && (
                      <TranscriptMessage
                        id={item.id}
                        text={text}
                        role={roleFor(item)}
                        note={
                          !kind
                            ? null
                            : mine
                              ? `to ${assistantLabel(item.payload?.runtime)}`
                              : secondNote(kind)
                        }
                        second={Boolean(kind) && !mine}
                        selected={selectedMessage === item.id}
                        workspaceId={snapshot?.session.workspaceId ?? undefined}
                        conversationId={snapshot?.session.id}
                        onMenu={messageMenu.onContextMenu}
                        onMenuKey={messageMenu.onMenuKey}
                        onSecondOpinion={
                          second?.name && idle && !mine && !kind
                            ? opinionFromMenu
                            : undefined
                        }
                        actions={
                          !second || mine ? undefined : kind ? (
                            second.name && (
                              <>
                                <button
                                  type="button"
                                  className="workspace-copy-button"
                                  disabled={!canEditDraft}
                                  title={`Write to ${second.name}`}
                                  onClick={() => {
                                    second.setRecipient("second");
                                    messageRef.current?.focus();
                                  }}
                                >
                                  Reply
                                </button>
                                {kind === "opinion" && last && (
                                  <button
                                    type="button"
                                    className="workspace-copy-button"
                                    disabled={!idle}
                                    title={`Ask ${firstName} to answer these points`}
                                    onClick={second.respond}
                                  >
                                    Have {firstName} respond
                                  </button>
                                )}
                              </>
                            )
                          ) : last && !streaming && !pendingUser ? (
                            <SecondOpinionButton
                              second={second}
                              disabled={!idle}
                            />
                          ) : undefined
                        }
                      />
                    )}
                    {failure && (
                      <TurnFailure
                        text={failure}
                        onMenu={messageMenu.onContextMenu}
                      />
                    )}
                  </Fragment>
                );
              })}
            </Suspense>
            {failures.atEnd && transcriptEnd >= totalItems && (
              <TurnFailure
                text={failures.atEnd}
                onMenu={messageMenu.onContextMenu}
              />
            )}
            {pendingUser && (
              <article
                className="workspace-message workspace-message--user"
                onContextMenu={messageMenu.onContextMenu({
                  kind: "pending",
                  text: pendingUser,
                })}
              >
                <div className="workspace-message-author">You</div>
                <div className="workspace-message-body whitespace-pre-wrap">
                  {pendingUser}
                </div>
              </article>
            )}
            {visible && (
              <LiveMessage
                store={streamStore}
                assistantName={liveName}
                note={second?.live ? secondNote(second.live) : undefined}
                active={active}
                onMenu={messageMenu.onContextMenu}
              />
            )}
            <Suspense fallback={null}>
              <ContextMenu menu={messageMenu} label="Message actions">
                {messageMenu.target && (
                  <MessageMenuItems
                    target={messageMenu.target}
                    quote={quote}
                    stop={active ? { run: onStop, stopping } : undefined}
                  />
                )}
              </ContextMenu>
            </Suspense>
            {taskCards}
            {transcriptEnd < totalItems && (
              <button
                type="button"
                onClick={() => {
                  beforePaging("newer");
                  onNewer();
                }}
                className="mx-auto block rounded border px-3 py-2 text-ui-label text-ink-muted"
              >
                Show {TRANSCRIPT_WINDOW} newer messages
              </button>
            )}
          </div>
        </div>
      </ConversationReadingArea>
      {(!following || transcriptEnd < totalItems) && (
        <div className="workspace-latest-control">
          <button
            type="button"
            onClick={() => {
              follow(true);
              onLatest();
            }}
            className="ui-button ui-button--link ui-button--sm"
          >
            ↓ Latest
          </button>
        </div>
      )}

      <div className="workspace-conversation-notices">
        {requests}
        {notice && (
          <div
            role="status"
            className="border-t border-line py-2 text-ui-label text-ink-muted"
          >
            {notice}
          </div>
        )}
        {warnings.map((warning) => (
          <div
            key={warning}
            role="status"
            className="rounded-lg border border-warning bg-warning-soft p-3 text-sm text-warning"
          >
            {warning}
          </div>
        ))}
        {error && (
          <div
            role="alert"
            className="rounded-lg border border-danger bg-danger-soft p-3 text-sm text-danger"
          >
            {error}
            <ReportIssueLink />
          </div>
        )}
      </div>
      <div className="workspace-composer-dock" aria-busy={contextBusy}>
        <div className="mx-auto max-w-3xl">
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
                anchorRef={messageRef}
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
              ref={messageRef}
              aria-label="Message"
              value={draft}
              disabled={Boolean(onNewConversation)}
              readOnly={!canEditDraft}
              onChange={(event) => editDraft(event.target.value)}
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
              onKeyDown={(event) => {
                const typing = !(
                  event.nativeEvent.isComposing || composing.current
                );
                if (suggestions.length && typing) {
                  const step =
                    event.key === "ArrowDown"
                      ? 1
                      : event.key === "ArrowUp"
                        ? -1
                        : 0;
                  if (step) {
                    event.preventDefault();
                    setAddressIndex(
                      (suggested + step + suggestions.length) %
                        suggestions.length,
                    );
                    return;
                  }
                  if (event.key === "Enter" || event.key === "Tab") {
                    event.preventDefault();
                    pickAddress(suggestions[suggested].id);
                    return;
                  }
                  if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    setAddressClosed(true);
                    return;
                  }
                }
                // Backspace at the start removes who the message is for.
                if (
                  second?.recipient &&
                  event.key === "Backspace" &&
                  typing &&
                  event.currentTarget.selectionStart === 0 &&
                  event.currentTarget.selectionEnd === 0
                ) {
                  event.preventDefault();
                  second.setRecipient(null);
                  return;
                }
                if (
                  !disabled &&
                  !active &&
                  !submitting &&
                  draft.trim() &&
                  shouldSendMessage(
                    {
                      key: event.key,
                      shiftKey: event.shiftKey,
                      metaKey: event.metaKey,
                      ctrlKey: event.ctrlKey,
                      altKey: event.altKey,
                      isComposing:
                        event.nativeEvent.isComposing ||
                        event.keyCode === 229 ||
                        composing.current,
                    },
                    sendShortcut,
                  )
                ) {
                  event.preventDefault();
                  onSend();
                }
              }}
              placeholder={
                second?.name && !second.recipient
                  ? `Ask ${firstName}… @ for ${second.name}`
                  : `Ask ${asked}… ${shortcut} to send`
              }
              rows={1}
              className="workspace-composer-input"
            />
            <div className="workspace-composer-actions">
              <div className="workspace-composer-leading">
                {composerMenu}
                {composerControls}
                {composerSetup}
                {second && !onNewConversation && (
                  <AddressButton second={second} disabled={!canEditDraft} />
                )}
              </div>
              {visible &&
                !contextBusy &&
                !draft &&
                !second?.recipient &&
                dropState === "idle" &&
                voiceChat}
              {/* One control in one place: Send when idle, Stop while working. */}
              <Tooltip
                label={
                  active
                    ? "Stop the response"
                    : `Send · ${shortcut}. Shift+Enter adds a line.`
                }
              >
                <button
                  type="button"
                  disabled={active ? stopping : disabled || !draft.trim()}
                  onClick={() => (active ? onStop() : onSend())}
                  className="workspace-send-button"
                  aria-label={
                    active
                      ? stopping
                        ? "Stopping…"
                        : "Stop response"
                      : submitting
                        ? "Sending…"
                        : "Send"
                  }
                >
                  <Icon
                    name={active ? "stop" : "arrow-up"}
                    className="h-3.5 w-3.5"
                  />
                </button>
              </Tooltip>
            </div>
          </div>
        </div>
      </div>
    </FileNavigationContext.Provider>
  );
}
