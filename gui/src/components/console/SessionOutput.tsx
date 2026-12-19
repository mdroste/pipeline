import { useEffect, useRef, useState } from "react";
import { sessionName, type summarizeLogs } from "../../lib/consolePresentation";
import ResponseBody from "./ResponseBody";
import Button from "../../ui/Button";
import Select from "../../ui/Select";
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
          <Button
            size="sm"
            variant="quiet"
            aria-pressed={!showSaved}
            onClick={() => setSaved(false)}
            disabled={sessions.length === 0}
          >
            Model calls
          </Button>
          <Button
            size="sm"
            variant="quiet"
            aria-pressed={showSaved}
            onClick={() => setSaved(true)}
          >
            Saved outputs
          </Button>
        </div>
      )}
      {showSaved && runId ? (
        <SavedResponses key={runId} runId={runId} copyText={copyText} />
      ) : (
        <>
          <div className="console-output-toolbar">
            <Select
              label="Model call"
              size="sm"
              className="min-w-0 max-w-full"
              value={session ? String(session.id) : ""}
              onChange={(value) => onSelect(Number(value))}
              options={sessions.map((s) => ({
                value: String(s.id),
                label: `${sessionName(s.label, s.request)} · ${
                  s.response?.state === "complete"
                    ? "Complete"
                    : s.response?.state === "error" || s.hasError
                      ? "Error"
                      : active
                        ? "In progress"
                        : "Ended"
                }`,
              }))}
            />
            <Button
              size="sm"
              variant="quiet"
              aria-pressed={source}
              onClick={() => setSource((value) => !value)}
            >
              Source
            </Button>
            <Button
              size="sm"
              disabled={!response?.text}
              onClick={async () => {
                if (response && (await copyText(response.text)))
                  setCopied(true);
              }}
            >
              {copied ? "Copied" : "Copy output"}
            </Button>
          </div>
          {!response ? (
            <p className="console-output-empty">
              {active
                ? "Waiting for model output. Responses appear here as the model service sends them; some send text only when the call finishes. Activity shows progress in the meantime."
                : "No response was captured for this model call. Check Activity for errors, or open Saved outputs for the outputs the review kept."}
            </p>
          ) : (
            <>
              <div className="console-output-toolbar" role="status">
                <span>
                  {response.state === "complete"
                    ? "Response complete"
                    : response.state === "error"
                      ? "Model call failed"
                      : active
                        ? "Live output"
                        : "Partial output · the call ended"}
                </span>
                {response.truncated && (
                  <span>
                    Preview limited to 64 KiB. Full retained output is available
                    in Saved outputs after the review.
                  </span>
                )}
                {response.state === "streaming" && active && (
                  <Button
                    size="sm"
                    variant="quiet"
                    aria-pressed={follow}
                    onClick={() => setFollow((value) => !value)}
                  >
                    {follow ? "Following" : "Follow output"}
                  </Button>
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
                    response.text || "The model returned an empty response."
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
