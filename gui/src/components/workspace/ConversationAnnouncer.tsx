// What a screen reader hears about a response: when it starts, when it is
// waiting for the researcher's approval, and when it ends, with the start of
// the reply, or fails. Streamed text is never announced word by word; the
// whole answer is in the transcript's log for reading.
import { useEffect, useRef, useState } from "react";

/** Enough of a reply to know what it says; the log holds the rest. */
const REPLY_CHARACTERS = 280;
const shorten = (text: string) =>
  text.length > REPLY_CHARACTERS
    ? `${text.slice(0, REPLY_CHARACTERS).trimEnd()}…`
    : text;

export default function ConversationAnnouncer({
  sessionId,
  name,
  working,
  waitingFor,
  failure,
  readReply,
}: {
  sessionId: string | undefined;
  /** Who is answering, as the transcript names it. */
  name: string;
  working: boolean;
  /** The first pending approval's question, such as "Run a command?". */
  waitingFor: string | null;
  /** Why the newest response failed, once it has. */
  failure: string | null;
  /** The reply's text as plain words, read once when the response ends. */
  readReply?: () => string;
}) {
  const [ended, setEnded] = useState<string | null>(null);
  const wasWorking = useRef(false);
  const shownSession = useRef(sessionId);
  if (shownSession.current !== sessionId) {
    // Opening another conversation is not news about this one.
    shownSession.current = sessionId;
    wasWorking.current = working;
    if (ended) setEnded(null);
  }
  // Read when the response ends: the failure is saved a moment later, and the
  // name changes back once a second model's turn is over.
  const latest = useRef({ name, failure, readReply });
  latest.current = {
    name: working ? name : latest.current.name,
    failure,
    readReply,
  };
  useEffect(() => {
    if (working) {
      wasWorking.current = true;
      setEnded(null);
      return;
    }
    if (!wasWorking.current) return;
    wasWorking.current = false;
    const answered = latest.current.name;
    // The streamed reply is still on screen as the response ends.
    const reply = (latest.current.readReply?.() ?? "").replace(/\s+/g, " ");
    const timer = window.setTimeout(
      () =>
        setEnded(
          latest.current.failure ??
            (reply.trim()
              ? `${answered} replied: ${shorten(reply.trim())}`
              : `${answered} finished responding.`),
        ),
      250,
    );
    return () => window.clearTimeout(timer);
  }, [working]);
  const message = waitingFor
    ? `${name} is waiting for your approval: ${waitingFor}`
    : working
      ? `${name} is responding…`
      : (ended ?? "");
  return (
    <p role="status" className="sr-only">
      {message}
    </p>
  );
}
