import { useEffect, useRef, useState } from "react";
import { sessionName, type summarizeLogs } from "../../lib/consolePresentation";
import ResponseBody from "./ResponseBody";
import SavedResponses from "./SavedResponses";

type Session = ReturnType<typeof summarizeLogs>["sessions"][number];
export default function SessionOutput({
  sessions,
  selected,
  onSelect,
  active,
  runId,
  copyText,
}: {
  sessions: Session[];
  selected: number | "master";
  onSelect: (id: number) => void;
  active: boolean;
  runId?: string | null;
  copyText: (text: string) => Promise<boolean>;
}) {
  const [saved, setSaved] = useState(false);
  const [source, setSource] = useState(false);
  const [follow, setFollow] = useState(true);
  const [copied, setCopied] = useState(false);
  const reader = useRef<HTMLDivElement>(null);
  const session =
    sessions.find((s) => s.id === selected) ??
    [...sessions].reverse().find((s) => s.response) ??
    sessions[0];
  const response = session?.response;
  // Pin the initial choice so a different concurrent session cannot replace
  // the output the reader is studying when its next event arrives.
  useEffect(() => {
    if (selected === "master" && session) onSelect(session.id);
  }, [selected, session?.id, onSelect]);
  useEffect(() => {
    setFollow(true);
    setCopied(false);
    if (reader.current) reader.current.scrollTop = 0;
  }, [session?.id]);
  useEffect(() => {
    if (follow && response?.state === "streaming" && reader.current)
      reader.current.scrollTop = reader.current.scrollHeight;
  }, [response, follow]);
  const showSaved = saved || (sessions.length === 0 && !!runId && !active);
  return (
    <div className="console-output">
      {runId && !active && (
        <div className="console-output-toolbar">
          <button
            aria-pressed={!showSaved}
            onClick={() => setSaved(false)}
            disabled={sessions.length === 0}
          >
            Sessions
          </button>
          <button aria-pressed={showSaved} onClick={() => setSaved(true)}>
            Saved responses
          </button>
        </div>
      )}
      {showSaved && runId ? (
        <SavedResponses key={runId} runId={runId} copyText={copyText} />
      ) : (
        <>
          <div className="console-output-toolbar">
            <select
              aria-label="Output session"
              value={session?.id ?? ""}
              onChange={(e) => onSelect(Number(e.target.value))}
            >
              {sessions.map((s) => (
                <option key={s.id} value={s.id}>
                  {sessionName(s.label, s.request)} ·{" "}
                  {s.response?.state === "complete"
                    ? "Complete"
                    : s.response?.state === "error" || s.hasError
                      ? "Error"
                      : active
                        ? "In progress"
                        : "Ended"}
                </option>
              ))}
            </select>
            <button
              aria-pressed={source}
              onClick={() => setSource((value) => !value)}
            >
              Source
            </button>
            <button
              disabled={!response?.text}
              onClick={async () => {
                if (response && (await copyText(response.text)))
                  setCopied(true);
              }}
            >
              {copied ? "Copied" : "Copy output"}
            </button>
          </div>
          {!response ? (
            <p className="console-output-empty">
              {active
                ? "Waiting for model output. Responses appear here as the provider makes them available; some providers return text only when the session finishes. Activity shows progress in the meantime."
                : "No response was captured for this session. Check Activity for errors or open Saved responses for retained outputs."}
            </p>
          ) : (
            <>
              <div className="console-output-toolbar" role="status">
                <span>
                  {response.state === "complete"
                    ? "Response complete"
                    : response.state === "error"
                      ? "Session failed"
                      : active
                        ? "Live output"
                        : "Partial output · session ended"}
                </span>
                {response.truncated && (
                  <span>
                    Preview limited to 64 KiB. Full retained output is available
                    in Saved responses after the review.
                  </span>
                )}
                {response.state === "streaming" && active && (
                  <button
                    aria-pressed={follow}
                    onClick={() => setFollow((value) => !value)}
                  >
                    {follow ? "Following" : "Follow output"}
                  </button>
                )}
              </div>
              <div
                ref={reader}
                className="console-output-reader"
                onScroll={() => {
                  const el = reader.current;
                  if (el)
                    setFollow(
                      el.scrollHeight - el.scrollTop - el.clientHeight < 24,
                    );
                }}
              >
                <ResponseBody
                  key={session?.id}
                  text={
                    response.text || "The provider returned an empty response."
                  }
                  source={source}
                  followTail={
                    follow && response.state === "streaming" && active
                  }
                  onPause={() => setFollow(false)}
                />
              </div>
            </>
          )}
        </>
      )}
    </div>
  );
}
