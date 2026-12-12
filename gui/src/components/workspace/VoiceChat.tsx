/** The open conversation owns a hands-free exchange. Only a final
 * transcription can send, and only its own saved answer can restart input.
 * Removing this control on navigation tears down both kinds of audio. */
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { newOperation } from "../../lib/workspaceSessionState";
import { payloadText } from "../../lib/workspaceTranscript";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import { startVoice } from "../../lib/workbench/voiceClient";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";

type Phase =
  | { kind: "closed" | "intro" | "paused" | "listen" }
  | { kind: "waiting"; id: string; accepted: boolean }
  | { kind: "speaking"; reply: string }
  | { kind: "error"; message: string };

interface Props {
  snapshot: ConversationSnapshot;
  assistant: string;
  busy: boolean;
  onSend: (text: string, id: string) => Promise<boolean>;
}

function answer(snapshot: ConversationSnapshot, id: string) {
  const turn = snapshot.turns.find((turn) => turn.clientSubmissionId === id);
  if (!turn?.terminalAt) return null;
  if (turn.state !== "completed") return "";
  for (let i = snapshot.items.length - 1; i >= 0; i--) {
    const item = snapshot.items[i];
    const phase = item.payload?.phase;
    if (
      item.turnId === turn.id &&
      item.isFinal &&
      item.itemKind === "agentMessage" &&
      (phase == null || phase === "final_answer")
    )
      return payloadText(item).trim();
  }
  return "";
}

// Keep Markdown parsing out of an empty conversation and bound long readings.
async function reading(reply: string) {
  const { markdownPlainText } = await import("../../lib/markdownPlainText");
  const limit = 10000;
  const text = markdownPlainText(reply.slice(0, limit));
  if (reply.length <= limit) return text;
  const sentence = text.lastIndexOf(". ");
  return (
    (sentence > limit / 2 ? text.slice(0, sentence + 1) : text) +
    " The rest of the answer is in the conversation."
  );
}

export default function VoiceChat({
  snapshot,
  assistant,
  busy,
  onSend,
}: Props) {
  const [phase, setPhase] = useState<Phase>({ kind: "closed" });
  const [listening, setListening] = useState(false);
  const [partial, setPartial] = useState("");
  const caption = useRef<HTMLParagraphElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const start = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);
  const open = phase.kind !== "closed";
  const close = () => setPhase({ kind: "closed" });
  const fail = (message: string) => setPhase({ kind: "error", message });
  const listen = () => {
    setPartial("");
    setListening(false);
    setPhase({ kind: "listen" });
  };

  useLayoutEffect(() => {
    if (partial && caption.current)
      caption.current.scrollTop = caption.current.scrollHeight;
  }, [partial]);

  useLayoutEffect(() => {
    if (!open) {
      if (restoreFocus.current) trigger.current?.focus({ preventScroll: true });
      restoreFocus.current = false;
      return;
    }
    restoreFocus.current = true;
    start.current?.focus({ preventScroll: true });
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      close();
    };
    const hide = () => {
      if (document.hidden) close();
    };
    document.addEventListener("keydown", escape);
    document.addEventListener("visibilitychange", hide);
    window.addEventListener("pagehide", close);
    return () => {
      document.removeEventListener("keydown", escape);
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("pagehide", close);
    };
  }, [open]);

  // Permission sheets can take focus before the microphone starts.
  useLayoutEffect(() => {
    if (!open || (phase.kind === "listen" && !listening)) return;
    window.addEventListener("blur", close);
    return () => window.removeEventListener("blur", close);
  }, [open, phase.kind, listening]);

  const submit = useEffectEvent((text: string) => {
    if (document.hidden || busy || phase.kind !== "listen") return close();
    if (!text.trim()) return fail("No speech detected. Try again.");
    const id = newOperation("submission");
    setPhase({ kind: "waiting", id, accepted: false });
    const settle = (accepted: boolean) =>
      setPhase((previous) =>
        previous.kind === "waiting" && previous.id === id
          ? accepted
            ? { ...previous, accepted }
            : { kind: "closed" }
          : previous,
      );
    void onSend(text.trim(), id).then(settle, () => settle(false));
  });

  useLayoutEffect(() => {
    if (phase.kind !== "listen") setPartial("");
    if (!open || phase.kind === "waiting") return;
    if (busy) {
      close();
      return;
    }
    if (phase.kind === "listen") {
      return startVoice(null, ({ kind, text }) => {
        if (kind === "listening") setListening(true);
        else if (kind === "partial") setPartial(text);
        else if (kind === "final") submit(text);
        else if (kind === "error") fail(text);
        else close();
      });
    }
    if (phase.kind === "speaking") {
      return startVoice(phase.reply, ({ kind, text }) => {
        if (kind === "spoken") listen();
        else if (kind === "error") fail(text);
        else close();
      });
    }
  }, [phase, busy, open]);

  useEffect(() => {
    if (phase.kind !== "waiting" || !phase.accepted || busy) return;
    const reply = answer(snapshot, phase.id);
    if (reply === null) {
      // The terminal event precedes the refreshed transcript.
      const timer = window.setTimeout(
        () => fail("Could not load the reply. Check the conversation."),
        15000,
      );
      return () => window.clearTimeout(timer);
    }
    if (!reply) {
      close();
      return;
    }
    let cancelled = false;
    void reading(reply).then(
      (text) => {
        if (cancelled) return;
        if (text) setPhase({ kind: "speaking", reply: text });
        else close();
      },
      () => {
        if (!cancelled) fail("Could not read this reply aloud.");
      },
    );
    return () => {
      cancelled = true;
    };
  }, [phase, snapshot, busy]);

  if (phase.kind === "closed") {
    return (
      <IconButton
        ref={trigger}
        label="Voice chat"
        className="workspace-voice-trigger"
        size="sm"
        disabled={busy}
        onClick={() => setPhase({ kind: "intro" })}
      >
        <Icon name="microphone" />
      </IconButton>
    );
  }

  const live = phase.kind === "listen" && listening;
  const status = {
    intro: "Voice chat",
    listen: live ? "Listening…" : "Starting microphone…",
    waiting: "Waiting for " + assistant + "…",
    speaking: "Reading reply aloud",
    paused: "Microphone muted",
    error: "Voice chat stopped",
  }[phase.kind];
  return (
    <div className="workspace-voice" role="group" aria-label="Voice chat">
      <div className="workspace-voice-row">
        <span
          className="workspace-voice-status"
          data-live={live || undefined}
          role="status"
        >
          <Icon name="microphone" />
          {status}
        </span>
        {phase.kind === "intro" && (
          <Button ref={start} size="sm" variant="primary" onClick={listen}>
            Start talking
          </Button>
        )}
        {phase.kind === "listen" && (
          <Button size="sm" onClick={() => setPhase({ kind: "paused" })}>
            Mute mic
          </Button>
        )}
        {phase.kind === "paused" && (
          <Button size="sm" onClick={listen}>
            Resume
          </Button>
        )}
        {phase.kind === "error" && (
          <Button size="sm" onClick={listen}>
            Try again
          </Button>
        )}
        {phase.kind === "speaking" && (
          <Button size="sm" onClick={listen}>
            Skip reply
          </Button>
        )}
        <IconButton label="End voice chat" size="sm" onClick={close}>
          <Icon name="close" />
        </IconButton>
      </div>
      {phase.kind === "intro" && (
        <p>
          This Mac transcribes your speech. After a short silence, Pipeline
          sends the text to {assistant}, reads the reply aloud, then listens
          again.
        </p>
      )}
      {phase.kind === "listen" && (
        <p ref={caption}>
          {partial ||
            "Pause briefly to send. Mute the microphone to discard this question."}
        </p>
      )}
      {phase.kind === "waiting" && (
        <p>Ending voice chat leaves the response running.</p>
      )}
      {phase.kind === "error" && <p role="alert">{phase.message}</p>}
    </div>
  );
}
