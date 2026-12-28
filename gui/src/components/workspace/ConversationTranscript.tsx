// The conversation as one log of what happened: the saved messages, the answer
// arriving, what it is doing, and the approvals it waits on. It follows the
// latest message until the researcher scrolls away.
import {
  Fragment,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type MutableRefObject,
  type ReactNode,
  type RefObject,
} from "react";
import { useAppPreferences } from "../../lib/appPreferences";
import { markdownPlainText } from "../../lib/markdownPlainText";
import {
  answerModel,
  assistantLabel,
  secondNote,
  secondTurns,
} from "../../lib/secondModel";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../../lib/workbench/sessionTypes";
import { turnWork, workByMessage } from "../../lib/workspaceActivity";
import {
  fromResearcher,
  payloadText,
  quotedReply,
  roleFor,
} from "../../lib/workspaceTranscript";
import { newestTurn, turnFailures } from "../../lib/workspaceTurnLabels";
import type { StreamStore } from "../../hooks/workspace/streamStore";
import type { DraftWriter } from "../../hooks/workspace/useDraftWriter";
import useTranscriptFollow from "../../hooks/workspace/useTranscriptFollow";
import { ContextMenu, useContextMenu } from "../../ui";
import IconButton from "../../ui/IconButton";
import Spinner from "../../ui/Spinner";
import { Icon } from "../../ui/icons";
import type { MessageMenuTarget } from "../MessageMenuItems";
import {
  MessageMenuItems,
  preloadTranscript,
  TranscriptMessage,
} from "../transcriptPreload";
import { useWorkspacePaneVisible } from "../workspacePaneVisibility";
import ConversationAnnouncer from "./ConversationAnnouncer";
import ConversationEmptyState, {
  type SourceSummary,
} from "./ConversationEmptyState";
import ConversationReadingArea from "./ConversationReadingArea";
import type {
  ConversationNames,
  ConversationProgress,
} from "./conversationProgress";
import JumpToLatest from "./JumpToLatest";
import LiveMessage from "./LiveMessage";
import { MessageIcon } from "./MessageIcons";
import {
  ApprovalPill,
  ApprovalsBlock,
  revealApprovals,
  useOnScreen,
} from "./PendingApprovals";
import {
  SecondOpinionButton,
  type SecondModelView,
} from "./SecondModelControls";
import TranscriptPager from "./TranscriptPager";
import TurnFailureRow from "./TurnFailureRow";
import WorkspaceLiveActivity from "./WorkspaceLiveActivity";
import WorkspaceWorkSummary from "./WorkspaceWorkSummary";

/** The messages on screen, and the ways to reach the rest. */
export interface TranscriptReading {
  renderedItems: TranscriptItem[];
  /** Every message read so far, on screen or not. */
  loadedItems: TranscriptItem[];
  totalItems: number;
  hasEarlier?: boolean;
  transcriptStart: number;
  transcriptEnd: number;
  loadingEarlier: boolean;
  selectedMessage: string | null;
  transcriptRef: RefObject<HTMLDivElement | null>;
  /** Shared with the page: whether the latest message stays in view. */
  followLatestRef: MutableRefObject<boolean>;
  latest: () => void;
  loadEarlier: () => unknown;
  showNewer: () => void;
}

export interface PendingApprovals {
  /** How many are waiting, and the first one's question. */
  count: number;
  waitingFor?: string | null;
  /** The approval cards, shown in the transcript. */
  cards: ReactNode;
}

export interface ConversationInspector {
  open: boolean;
  title: string;
  content: ReactNode;
  onClose?: () => void;
}

/** What an empty conversation says it can work with. */
export interface ConversationStart {
  sources?: SourceSummary[];
  /** What the assistant may do, as the Access selector names it. */
  access?: string;
  /** Set only while no conversation is selected, when the message box cannot open. */
  onNewConversation?: () => void;
}

const NO_SOURCES: SourceSummary[] = [];

export default function ConversationTranscript({
  snapshot,
  names,
  second,
  transcript,
  lastPrompt,
  streamStore,
  pendingUser,
  progress,
  idle,
  approvals,
  inspector,
  start,
  taskCards,
  write,
  canEditDraft,
  onReply,
  onRetry,
  onStop,
}: {
  snapshot: ConversationSnapshot | null;
  names: ConversationNames;
  second?: SecondModelView;
  transcript: TranscriptReading;
  /** The researcher's newest message, which Edit and Retry work from. */
  lastPrompt: TranscriptItem | undefined;
  streamStore: StreamStore;
  pendingUser: string | null;
  progress: ConversationProgress;
  /** A message could be sent now. */
  idle: boolean;
  approvals: PendingApprovals;
  inspector?: ConversationInspector;
  start: ConversationStart;
  taskCards?: ReactNode;
  /** Absent where the draft cannot be written to. */
  write?: DraftWriter;
  canEditDraft: boolean;
  /** Addresses the next message to the second model. */
  onReply: () => void;
  /** Sends a prompt again, after a failure. */
  onRetry?: (text: string) => void;
  onStop: () => void;
}) {
  const {
    renderedItems,
    loadedItems,
    totalItems,
    transcriptStart,
    transcriptEnd,
    loadingEarlier,
    selectedMessage,
    transcriptRef,
    followLatestRef,
    latest: onLatest,
    loadEarlier: onEarlier,
    showNewer: onNewer,
  } = transcript;
  const { active, submitting, starting = false, stopping = false } = progress;
  const { sources = NO_SOURCES, access, onNewConversation } = start;
  const hasEarlier = transcript.hasEarlier ?? Boolean(snapshot?.olderCursor);
  const visible = useWorkspacePaneVisible();
  const { answerBubbles } = useAppPreferences();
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
  // messages do not render again while a response arrives.
  const messageMenu = useContextMenu<MessageMenuTarget>();
  // Stable identities for every message, so a change of state redraws none.
  const writer = useRef(write);
  writer.current = write;
  const quoteMessage = useCallback(
    (text: string) => writer.current?.append(quotedReply(text)),
    [],
  );
  const editPrompt = useCallback(
    (text: string) => writer.current?.append(text),
    [],
  );
  const askOpinion = useRef(second?.askOpinion);
  askOpinion.current = second?.askOpinion;
  const opinionFromMenu = useCallback(
    (id: string) => askOpinion.current?.(id),
    [],
  );
  // Which of the saved turns were the second model's, and what for.
  const secondKinds = useMemo(
    () => secondTurns(snapshot?.turns ?? []),
    [snapshot?.turns],
  );
  const atLatest = transcriptEnd >= totalItems;
  const newest = atLatest ? renderedItems[renderedItems.length - 1] : null;
  const lastTurn = newestTurn(snapshot?.turns);
  const retryFor = (turnId: string) => {
    if (!onRetry || !idle || turnId !== lastTurn?.id) return undefined;
    if (secondKinds.has(turnId)) return undefined;
    // A long answer can have pushed its own prompt off the screen.
    const prompt = loadedItems.find(
      (item) => item.turnId === turnId && fromResearcher(item),
    );
    const text = prompt && payloadText(prompt);
    return text ? () => onRetry(text) : undefined;
  };
  const firstName = second?.first ?? names.assistant;
  const liveName = second?.live && second.name ? second.name : names.assistant;
  // Approvals show at the end of the newest window; out of view, a pill
  // above the message box brings them back.
  const approvalsBlock = useRef<HTMLElement>(null);
  const showApprovals = approvals.count > 0 && atLatest;
  const approvalsOnScreen = useOnScreen(
    approvalsBlock,
    transcriptRef,
    showApprovals,
  );
  const approvalsHidden =
    approvals.count > 0 &&
    (!showApprovals ||
      (approvalsOnScreen === null ? !following : !approvalsOnScreen));
  // Review asks once; a later request never takes focus by itself.
  const [reviewRequested, setReviewRequested] = useState(false);
  useEffect(() => {
    if (!reviewRequested || !showApprovals) return;
    revealApprovals(approvalsBlock.current);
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
  /** Second opinion under the latest answer; replies under the second model's. */
  const messageActions = (
    kind: ReturnType<typeof secondKinds.get> | null,
    last: boolean,
  ) => {
    if (!second) return undefined;
    if (!kind)
      return last && !streaming && !pendingUser ? (
        <SecondOpinionButton second={second} disabled={!idle} iconOnly />
      ) : undefined;
    return (
      second.name && (
        <>
          <IconButton
            label={`Reply to ${second.name}`}
            size="sm"
            disabled={!canEditDraft}
            onClick={onReply}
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
              <Icon name="assistant" className="h-4 w-4" />
            </IconButton>
          )}
        </>
      )
    );
  };
  return (
    <>
      <ConversationAnnouncer
        sessionId={snapshot?.session.id}
        name={liveName}
        working={active || submitting}
        waitingFor={approvals.count ? (approvals.waitingFor ?? null) : null}
        failure={failureText}
        readReply={() => markdownPlainText(streamStore.get())}
      />
      <ConversationReadingArea
        inspector={inspector?.content}
        open={inspector?.open ?? false}
        title={inspector?.title ?? "Inspector"}
        onClose={inspector?.onClose}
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
                access={access}
                onStarter={write?.replace}
                onNewConversation={onNewConversation}
              />
            )}
            <Suspense fallback={<Spinner inline label="Loading messages…" />}>
              {/* Appears with the messages: above an empty transcript it would
                  be in view, and load more at once. */}
              {(transcriptStart > 0 || hasEarlier) && (
                <TranscriptPager
                  direction="earlier"
                  root={transcriptRef}
                  loading={loadingEarlier}
                  position={transcriptStart}
                  onLoad={() => {
                    beforePaging("earlier");
                    void onEarlier();
                  }}
                />
              )}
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
                              ? names.model(model)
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
                        onQuote={write ? quoteMessage : undefined}
                        onEdit={
                          write && idle && item.id === lastPrompt?.id
                            ? editPrompt
                            : undefined
                        }
                        onSecondOpinion={
                          second?.name && idle && !mine && !kind
                            ? opinionFromMenu
                            : undefined
                        }
                        actions={mine ? undefined : messageActions(kind, last)}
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
                    : names.live || undefined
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
              <ApprovalsBlock blockRef={approvalsBlock}>
                {approvals.cards}
              </ApprovalsBlock>
            )}
            <Suspense fallback={null}>
              <ContextMenu menu={messageMenu} label="Message actions">
                {messageMenu.target && (
                  <MessageMenuItems
                    target={messageMenu.target}
                    quote={write ? quoteMessage : undefined}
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
                loading={loadingEarlier}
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
          count={approvals.count}
          onReview={() => {
            if (!atLatest) {
              follow(true);
              onLatest();
            }
            setReviewRequested(true);
          }}
        />
      )}
    </>
  );
}
