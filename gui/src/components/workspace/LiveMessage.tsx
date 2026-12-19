// The answer as it streams in, in its own message. Only this message renders
// again as text arrives; the time each render takes tells the event bridge
// how often to flush.
import {
  Suspense,
  useDeferredValue,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
} from "react";
import { startTiming } from "../../lib/performanceTrace";
import type { StreamStore } from "../../hooks/workspace/streamStore";
import type { MessageMenuTarget } from "../MessageMenuItems";
import type { ContextMenuController } from "../../ui";
import { TranscriptMarkdown } from "../transcriptPreload";
import WorkspaceIcon from "../WorkspaceIcon";

type MessageMenu = ContextMenuController<MessageMenuTarget>["onContextMenu"];

/** The answer as it arrives. Flushes re-render this message and nothing else. */
export default function LiveMessage({
  store,
  assistantName,
  note,
  second = false,
  active,
  onMenu,
}: {
  store: StreamStore;
  assistantName: string;
  /** What follows the name: the model, or what a second model's answer is. */
  note?: string | null;
  /** Written by the conversation's second model. */
  second?: boolean;
  active: boolean;
  onMenu?: MessageMenu;
}) {
  const stream = useSyncExternalStore(store.subscribe, store.get);
  // Streamed Markdown may lag a frame behind so typing stays responsive.
  const deferredStream = useDeferredValue(stream);
  // Time each render of new text so the event bridge can flush less often
  // when re-parsing the answer gets slow.
  const rendered = useRef(deferredStream);
  const renderStart = useRef<number | undefined>(undefined);
  if (deferredStream !== rendered.current)
    renderStart.current ??= performance.now();
  useLayoutEffect(() => {
    rendered.current = deferredStream;
    if (renderStart.current === undefined) return;
    store.setRenderMs(performance.now() - renderStart.current);
    renderStart.current = undefined;
  }, [deferredStream, store]);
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
      data-second={second || undefined}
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
          <span
            aria-hidden="true"
            className="ml-1 h-1.5 w-1.5 rounded-full bg-current motion-safe:animate-pulse"
          />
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
