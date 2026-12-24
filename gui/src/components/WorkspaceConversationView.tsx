// The open conversation: the transcript as one log of what happened, then
// the strip of notices and the message box. Approvals the response waits on
// sit at the end of the transcript; messages written while it runs wait in
// a queue above the message box.
import { startTiming } from "../lib/performanceTrace";
import ConversationReadingArea from "./workspace/ConversationReadingArea";
import { useWorkspacePaneVisible } from "./workspacePaneVisibility";
import { useAppPreferences } from "../lib/appPreferences";
import { isMac } from "../lib/platform";
import {
  fromResearcher,
  payloadText,
  roleFor,
  quotedReply,
} from "../lib/workspaceTranscript";
import {
  addressMatches,
  answerModel,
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
import WorkspaceLiveActivity from "./workspace/WorkspaceLiveActivity";
import WorkspaceWorkSummary from "./workspace/WorkspaceWorkSummary";
import LiveMessage from "./workspace/LiveMessage";
import TurnFailureRow from "./workspace/TurnFailureRow";
import ConversationNotices from "./workspace/ConversationNotices";
import ConversationAnnouncer from "./workspace/ConversationAnnouncer";
import ConversationEmptyState, {
  type SourceSummary,
} from "./workspace/ConversationEmptyState";
import TranscriptPager from "./workspace/TranscriptPager";
import JumpToLatest from "./workspace/JumpToLatest";
import QueuedMessages from "./workspace/QueuedMessages";
import {
  ApprovalPill,
  ApprovalsBlock,
  revealApprovals,
  useOnScreen,
} from "./workspace/PendingApprovals";
import { MessageIcon } from "./workspace/MessageIcons";
import { handleComposerKey } from "./workspace/composerKeys";
import { holdsOnlyPicture, PICTURE_PASTED } from "./workspace/pastedPicture";
import useQueuedMessages, {
  type QueueOptions,
} from "../hooks/workspace/useQueuedMessages";
import { turnWork, workByMessage } from "../lib/workspaceActivity";
import { markdownPlainText } from "../lib/markdownPlainText";
import {
  Fragment,
  Suspense,
  useEffect,
  useCallback,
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
import { newestTurn, turnFailures } from "../lib/workspaceTurnLabels";
import type { MutableRefObject, ReactNode, RefObject } from "react";
import {
  TranscriptMessage,
  MessageMenuItems,
  preloadTranscript,
} from "./transcriptPreload";
import type { MessageMenuTarget } from "./MessageMenuItems";
import { ContextMenu, useContextMenu } from "../ui";
import useTranscriptFollow from "../hooks/workspace/useTranscriptFollow";
import type { StreamStore } from "../hooks/workspace/streamStore";
import Button from "../ui/Button";
import Spinner from "../ui/Spinner";
import IconButton from "../ui/IconButton";
import Tooltip from "../ui/Tooltip";
import { Icon } from "../ui/icons";
import type { FileDropState } from "../hooks/useComposerFileDrop";
import "./WorkspaceTranscript.css";
import "./WorkspaceComposer.css";
import "./workspace/ConversationFlow.css";
import "../ui/page.css";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../lib/workbench/sessionTypes";
interface Props {
  assistantName?: string;
  /** The display name of the model answering now, for the streaming note. */
  liveModel?: string;
  /** A saved answer's model ID, as the note after its author shows it. */
  modelName?: (id: string) => string;
  /** The conversation's second model. Absent where one cannot be used. */
  second?: SecondModelView;
  taskCards?: ReactNode;
  inspector?: ReactNode;
  inspectorOpen?: boolean;
  inspectorTitle?: string;
  onCloseInspector?: () => void;
  composerControls?: ReactNode;
  voiceChat?: ReactNode;
  /** A file drag is over the conversation, or dropped files are importing. */
  dropState?: FileDropState;
  header: ReactNode;
  onOpenFile?: (location: FileLocation) => void;
  /** Approval cards the response is waiting on, shown in the transcript. */
  requests: ReactNode;
  /** How many approvals are waiting, and the first one's question. */
  requestCount?: number;
  waitingFor?: string | null;
  /** Responses in other conversations, shown above the message box. */
  background?: ReactNode;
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
  onDismissError?: () => void;
  /** A neutral update, such as a response the researcher stopped. */
  notice?: string | null;
  /** Something the researcher should check, though the response may have finished. */
  warnings?: string[];
  /** The conversation's sources, for the empty conversation. */
  sources?: SourceSummary[];
  /** What the assistant may do, as the Access selector names it. */
  accessLabel?: string;
  draft: string;
  disabled: boolean;
  /** Draft editing is independent of whether a turn can be submitted. */
  canEditDraft?: boolean;
  active: boolean;
  submitting: boolean;
  contextBusy: boolean;
  onDraft: (text: string) => void;
  onSend: () => void;
  /** Sends a prompt again, after a failure. */
  onRetry?: (text: string) => void;
  onStop: () => void;
  /** A queued message is going out, so there is no response to stop yet. */
  starting?: boolean;
  stopping?: boolean;
  /** Messages written while a response runs wait in this queue. */
  queue?: QueueOptions;
  /** Set only while no conversation is selected, when the composer cannot open. */
  onNewConversation?: () => void;
  onLatest: () => void;
  onEarlier: () => void;
  onNewer: () => void;
  /** Shared with the controller: whether the latest message stays in view. */
  followLatestRef: MutableRefObject<boolean>;
}

export default function WorkspaceConversationView({
  assistantName = "ChatGPT",
  liveModel,
  modelName = (id) => id,
  second,
  taskCards,
  inspector,
  inspectorOpen = Boolean(inspector),
  inspectorTitle = "Inspector",
  onCloseInspector,
  composerControls,
  voiceChat,
  dropState = "idle",
  header,
  onOpenFile,
  requests,
  requestCount = 0,
  waitingFor = null,
  background,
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
  onDismissError,
  notice = null,
  warnings = [],
  sources = [],
  accessLabel,
  draft,
  disabled,
  canEditDraft = !disabled,
  active,
  submitting,
  contextBusy,
  onDraft,
  onSend: sendMessage,
  onRetry,
  onStop: stopMessage,
  stopping = false,
  starting = false,
  queue,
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
  // What each finished answer did, derived once per loaded transcript.
  const work = useMemo(
    () =>
      workByMessage(
        turnWork(
          snapshot?.items ?? [],
          snapshot?.turns ?? [],
          !snapshot?.olderCursor,
          [snapshot?.folder?.root, snapshot?.workspace?.root].filter(
            (root): root is string => Boolean(root),
          ),
        ),
      ),
    [
      snapshot?.items,
      snapshot?.turns,
      snapshot?.olderCursor,
      snapshot?.folder?.root,
      snapshot?.workspace?.root,
    ],
  );
  // One menu for every message. Its handlers keep their identity, so saved
  // messages do not render again while the researcher types.
  const messageMenu = useContextMenu<MessageMenuTarget>();
  const focusDraftEnd = () =>
    // After the menu has handed focus back to the message.
    requestAnimationFrame(() => {
      const field = messageRef.current;
      if (!field) return;
      field.focus();
      field.setSelectionRange(field.value.length, field.value.length);
    });
  const appendToDraft = (text: string) => {
    onDraft(draft.trim() ? `${draft.trimEnd()}\n\n${text}` : text);
    focusDraftEnd();
  };
  const canWrite = canEditDraft && !onNewConversation;
  const quote = canWrite
    ? (text: string) => appendToDraft(quotedReply(text))
    : undefined;
  // Stable identities for every message, so typing re-renders none of them.
  const writer = useRef({ quote, appendToDraft, draft, sessionId: "" });
  writer.current = {
    quote,
    appendToDraft,
    draft,
    sessionId: snapshot?.session.id ?? "",
  };
  const quoteMessage = useCallback(
    (text: string) => writer.current.quote?.(text),
    [],
  );
  const editPrompt = useCallback(
    (text: string) => writer.current.appendToDraft(text),
    [],
  );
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
  const atLatest = transcriptEnd >= totalItems;
  const newest = atLatest ? renderedItems[renderedItems.length - 1] : null;
  // The prompt Edit and Retry work from: the researcher's newest message.
  const lastPrompt = atLatest
    ? [...renderedItems].reverse().find((item) => fromResearcher(item))
    : undefined;
  const lastPromptText = lastPrompt ? payloadText(lastPrompt) : "";
  const lastTurn = newestTurn(snapshot?.turns);
  const promptOf = (turnId: string) =>
    renderedItems.find(
      (item) => item.turnId === turnId && fromResearcher(item),
    );
  const retryFor = (turnId: string) => {
    if (!onRetry || !idle || turnId !== lastTurn?.id) return undefined;
    if (secondKinds.has(turnId)) return undefined;
    const prompt = promptOf(turnId);
    const text = prompt && payloadText(prompt);
    return text ? () => onRetry(text) : undefined;
  };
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
  const [picturePasted, setPicturePasted] = useState(false);
  const editDraft = (next: string) => {
    setPicturePasted(false);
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
  const [queueing, setQueueing] = useState(false);
  const canQueue =
    Boolean(queue) && active && canWrite && !second?.recipient && !queueing;
  const queueDraft = async () => {
    const text = draft.trim();
    if (!text) return;
    const { sessionId } = writer.current;
    setQueueing(true);
    try {
      if (!(await queued.enqueue(text))) return;
      // Keep what was typed while the message was being saved.
      const now = writer.current;
      if (now.sessionId !== sessionId || now.draft === draft) onDraft("");
      else if (now.draft.startsWith(draft))
        onDraft(now.draft.slice(draft.length).trimStart());
    } finally {
      setQueueing(false);
    }
  };
  // WebKit ends an input-method composition before the Enter keydown that
  // confirms it, so that keydown alone does not report isComposing.
  const composing = useRef(false);
  const fileNavigation = useMemo(() => {
    const sessionId = snapshot?.session.id;
    if (!sessionId) return null;
    const checkpointId = snapshot.session.overrides?.projectCheckpointId;
    return {
      path: "conversation.md",
      root: checkpointId
        ? undefined
        : ((snapshot.folder ?? snapshot.workspace)?.root ?? undefined),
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
    snapshot?.folder?.root,
    snapshot?.session.overrides?.projectCheckpointId,
    onOpenFile,
  ]);
  const { sendShortcut, answerBubbles } = useAppPreferences();
  const shortcut =
    sendShortcut === "enter" ? "Enter" : `${isMac ? "⌘" : "Ctrl+"}Enter`;
  // Shown beside Send while typing: the key Enter does not cover.
  const lineHint =
    sendShortcut === "enter"
      ? `${isMac ? "⇧↵" : "Shift+Enter"} new line`
      : `${isMac ? "⌘↵" : "Ctrl+Enter"} send`;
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
  // Approvals show at the end of the newest window; out of view, a pill
  // above the message box brings them back.
  const approvals = useRef<HTMLElement>(null);
  const showApprovals = requestCount > 0 && atLatest;
  const approvalsOnScreen = useOnScreen(
    approvals,
    transcriptRef,
    showApprovals,
  );
  const approvalsHidden =
    requestCount > 0 &&
    (!showApprovals ||
      (approvalsOnScreen === null ? !following : !approvalsOnScreen));
  // Review asks once; a later request never takes focus by itself.
  const [reviewRequested, setReviewRequested] = useState(false);
  useEffect(() => {
    if (!reviewRequested || !showApprovals) return;
    revealApprovals(approvals.current);
    setReviewRequested(false);
  }, [reviewRequested, showApprovals]);
  const failureText = lastTurn
    ? ((failures.atEnd?.turnId === lastTurn.id
        ? failures.atEnd.text
        : [...failures.afterItem.values()].find(
            (failure) => failure.turnId === lastTurn.id,
          )?.text) ?? null)
    : null;
  const empty =
    !snapshot || (!totalItems && !hasEarlier && !pendingUser && !streaming);
  const roles = useMemo(
    () => new Set(sources.map((source) => source.role)),
    [sources],
  );
  return (
    <FileNavigationContext.Provider value={fileNavigation}>
      {header}
      {snapshot?.session.overrides?.automaticWorkingCopy === true &&
        snapshot.workspace && (
          <div className="border-b border-line px-4 py-2 text-ui-meta">
            Changes stay in a separate copy until you accept them.{" "}
            <Button
              variant="link"
              size="sm"
              onClick={() =>
                appEvents.emit("workspace-destination", {
                  workspaceId: snapshot.workspace!.id,
                  tab: "edits",
                })
              }
            >
              Assistant edits
            </Button>
          </div>
        )}
      <ConversationAnnouncer
        sessionId={snapshot?.session.id}
        name={liveName}
        working={active || submitting}
        waitingFor={requestCount ? waitingFor : null}
        failure={failureText}
        readReply={() => markdownPlainText(streamStore.get())}
      />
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
            // A log for reading and navigation; the announcer says when a
            // reply starts and ends instead of reading every streamed word.
            role="log"
            aria-label="Messages"
            aria-live="off"
          >
            {empty && (
              <ConversationEmptyState
                started={Boolean(snapshot)}
                projectName={snapshot?.workspace?.name}
                sources={sources}
                roles={roles}
                access={accessLabel}
                onStarter={
                  canWrite
                    ? (prompt) => {
                        onDraft(prompt);
                        focusDraftEnd();
                      }
                    : undefined
                }
                onNewConversation={onNewConversation}
              />
            )}
            {(transcriptStart > 0 || hasEarlier) && (
              <TranscriptPager
                direction="earlier"
                root={transcriptRef}
                loading={loadingEarlier}
                position={transcriptStart}
                onLoad={() => {
                  beforePaging("earlier");
                  onEarlier();
                }}
              />
            )}
            <Suspense fallback={<Spinner inline label="Loading messages…" />}>
              {renderedItems.map((item) => {
                const text = payloadText(item);
                const failure = failures.afterItem.get(item.id);
                const kind = item.turnId ? secondKinds.get(item.turnId) : null;
                const mine = fromResearcher(item);
                const last = item.id === newest?.id;
                const done = work.get(item.id);
                const model = mine ? "" : answerModel(item.payload);
                return (
                  <Fragment key={item.id}>
                    {text && (
                      <TranscriptMessage
                        id={item.id}
                        text={text}
                        role={roleFor(item)}
                        note={
                          kind
                            ? mine
                              ? `to ${assistantLabel(item.payload?.runtime)}`
                              : secondNote(kind)
                            : model
                              ? modelName(model)
                              : null
                        }
                        second={Boolean(kind) && !mine}
                        latest={last && !mine}
                        work={done && !done.after ? done : undefined}
                        selected={selectedMessage === item.id}
                        workspaceId={snapshot?.session.workspaceId ?? undefined}
                        conversationId={snapshot?.session.id}
                        conversationTitle={snapshot?.session.title}
                        onMenu={messageMenu.onContextMenu}
                        onMenuKey={messageMenu.onMenuKey}
                        onQuote={canWrite ? quoteMessage : undefined}
                        onEdit={
                          canWrite && idle && item.id === lastPrompt?.id
                            ? editPrompt
                            : undefined
                        }
                        onSecondOpinion={
                          second?.name && idle && !mine && !kind
                            ? opinionFromMenu
                            : undefined
                        }
                        actions={
                          !second || mine ? undefined : kind ? (
                            second.name && (
                              <>
                                <IconButton
                                  label={`Reply to ${second.name}`}
                                  size="sm"
                                  disabled={!canEditDraft}
                                  onClick={() => {
                                    second.setRecipient("second");
                                    messageRef.current?.focus();
                                  }}
                                >
                                  <MessageIcon name="reply" />
                                </IconButton>
                                {kind === "opinion" && last && (
                                  <IconButton
                                    label={`Have ${firstName} respond`}
                                    tooltip={`Ask ${firstName} to answer these points`}
                                    size="sm"
                                    disabled={!idle}
                                    onClick={second.respond}
                                  >
                                    <Icon
                                      name="assistant"
                                      className="h-4 w-4"
                                    />
                                  </IconButton>
                                )}
                              </>
                            )
                          ) : last && !streaming && !pendingUser ? (
                            <SecondOpinionButton
                              second={second}
                              disabled={!idle}
                              iconOnly
                            />
                          ) : undefined
                        }
                      />
                    )}
                    {text && done?.after && (
                      <WorkspaceWorkSummary work={done} />
                    )}
                    {failure && (
                      <TurnFailureRow
                        failure={failure}
                        onRetry={retryFor(failure.turnId)}
                        onMenu={messageMenu.onContextMenu}
                      />
                    )}
                  </Fragment>
                );
              })}
            </Suspense>
            {failures.atEnd && atLatest && (
              <TurnFailureRow
                failure={failures.atEnd}
                onRetry={retryFor(failures.atEnd.turnId)}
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
                note={
                  second?.live
                    ? secondNote(second.live)
                    : liveModel || undefined
                }
                second={Boolean(second?.live)}
                active={active}
                onMenu={messageMenu.onContextMenu}
              />
            )}
            {visible && (active || submitting) && (
              <WorkspaceLiveActivity
                stream={streamStore}
                sessionId={snapshot?.session.id}
                streaming={streaming}
              />
            )}
            {showApprovals && (
              <ApprovalsBlock blockRef={approvals}>{requests}</ApprovalsBlock>
            )}
            <Suspense fallback={null}>
              <ContextMenu menu={messageMenu} label="Message actions">
                {messageMenu.target && (
                  <MessageMenuItems
                    target={messageMenu.target}
                    quote={quote}
                    stop={
                      active && !starting
                        ? { run: onStop, stopping }
                        : undefined
                    }
                  />
                )}
              </ContextMenu>
            </Suspense>
            {taskCards}
            {!atLatest && (
              <TranscriptPager
                direction="newer"
                root={transcriptRef}
                position={transcriptEnd}
                onLoad={() => {
                  beforePaging("newer");
                  onNewer();
                }}
              />
            )}
          </div>
        </div>
        {(!following || !atLatest) && (
          <JumpToLatest
            stream={streamStore}
            total={totalItems}
            onJump={() => {
              follow(true);
              onLatest();
            }}
          />
        )}
      </ConversationReadingArea>
      {approvalsHidden && (
        <ApprovalPill
          count={requestCount}
          onReview={() => {
            if (!atLatest) {
              follow(true);
              onLatest();
            }
            setReviewRequested(true);
          }}
        />
      )}
      <ConversationNotices
        background={background}
        notice={picturePasted ? PICTURE_PASTED : notice}
        warnings={warnings}
        error={error}
        onDismissError={onDismissError}
      />
      <div className="workspace-composer-dock" aria-busy={contextBusy}>
        <div className="workspace-composer-column">
          <QueuedMessages
            rows={queued.rows}
            added={queued.added}
            name={firstName}
            busy={active || submitting}
            working={queued.working}
            sendable={queued.sendable}
            onEdit={(row) => {
              const { sessionId } = writer.current;
              void queued.cancel(row).then((removed) => {
                if (!removed) return;
                const now = writer.current;
                const append =
                  now.sessionId === sessionId
                    ? now.appendToDraft
                    : appendToDraft;
                append(row.request.text);
              });
            }}
            onCancel={(row) => void queued.cancel(row)}
            onSendNow={(row) => void queued.sendNow(row)}
            onDismiss={(row) => void queued.dismiss(row)}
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
              onPaste={(event) =>
                setPicturePasted(
                  canWrite && holdsOnlyPicture(event.clipboardData),
                )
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
                  onPickSuggestion: () =>
                    pickAddress(suggestions[suggested].id),
                  onCloseSuggestions: () => setAddressClosed(true),
                  addressed: Boolean(second?.recipient),
                  onClearAddress: () => second?.setRecipient(null),
                  sendShortcut,
                  onSend:
                    !disabled && !active && !submitting && draft.trim()
                      ? onSend
                      : undefined,
                  onQueue:
                    canQueue && draft.trim()
                      ? () => void queueDraft()
                      : undefined,
                  // An open inspector takes Escape first.
                  onStop:
                    active && !starting && !stopping && !inspectorOpen
                      ? onStop
                      : undefined,
                  onRecall:
                    canWrite && !draft && lastPromptText
                      ? () => editPrompt(lastPromptText)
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
                {composerMenu}
                {composerControls}
                {second?.name && !onNewConversation && (
                  <AddressButton second={second} disabled={!canEditDraft} />
                )}
              </div>
              {visible &&
                !contextBusy &&
                !draft &&
                !second?.recipient &&
                dropState === "idle" &&
                voiceChat}
              {draft && !active && (
                <span className="workspace-composer-hint">{lineHint}</span>
              )}
              {/* One control in one place: Send when idle, Stop while working. */}
              <Tooltip
                label={
                  starting
                    ? "Sending…"
                    : active
                      ? canQueue
                        ? `Stop the response (Esc). ${shortcut} queues your next message.`
                        : "Stop the response (Esc)"
                      : `Send · ${shortcut}. Shift+Enter adds a line.`
                }
              >
                <button
                  type="button"
                  disabled={
                    active ? starting || stopping : disabled || !draft.trim()
                  }
                  onClick={() => (active ? onStop() : onSend())}
                  className="workspace-send-button"
                  aria-label={
                    active && !starting
                      ? stopping
                        ? "Stopping…"
                        : "Stop response"
                      : starting || submitting
                        ? "Sending…"
                        : "Send"
                  }
                >
                  <Icon
                    name={active && !starting ? "stop" : "arrow-up"}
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
