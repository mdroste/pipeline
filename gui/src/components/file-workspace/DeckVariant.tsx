import type { FilePassage } from "./FileWorkspace";
import { useMemo, useState } from "react";
import { createTwoFilesPatch } from "diff";
import FrameRefresh from "./FrameRefresh";
import { deckParent, recordOrigins } from "../../lib/deckOrigins";
import {
  Button,
  Checkbox,
  IconButton,
  Notice,
  Select,
  Sheet,
  TextField,
} from "../../ui";
import { Icon } from "../../ui/icons";
import { assembleDeck, deckFrames } from "../../lib/deckVariant";
import { studioClient, type EditorFile } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function DeckVariant({
  workspaceId,
  source,
  onAskFrame,
  onClose,
  onCreated,
  onReview,
}: {
  workspaceId: string;
  onReview?: (id: string) => void;
  source: EditorFile;
  onAskFrame?: (passage: FilePassage) => void;
  onClose: () => void;
  onCreated: (path: string) => void;
}) {
  const outline = useMemo(() => {
    try {
      return { frames: deckFrames(source.content), error: "" };
    } catch (e) {
      return {
        frames: [],
        error: `Couldn't read the frames in this source. ${workbenchErrorMessage(e)}`,
      };
    }
  }, [source]);
  const [promptFrame, setPromptFrame] = useState(0);
  const frames = outline.frames;
  const parent = deckParent(source);
  const [order, setOrder] = useState(() => frames.map((_, i) => i));
  const [included, setIncluded] = useState(() => new Set(order));
  const [name, setName] = useState(
    source.path
      .split("/")
      .pop()!
      .replace(/\.tex$/i, "-short.tex"),
  );
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const path = source.path.slice(0, source.path.lastIndexOf("/") + 1) + name;
  const validName = /^[\p{L}\p{N} _-][\p{L}\p{N} ._-]*\.tex$/iu.test(name);
  const content = useMemo(
    () =>
      included.size
        ? assembleDeck(source.content, frames, order, included)
        : "",
    [source, frames, order, included],
  );
  const [showDiff, setShowDiff] = useState(false);
  const cleanGap = (i: number) =>
    i >= 0 &&
    i + 1 < frames.length &&
    !source.content.slice(frames[i].end, frames[i + 1].start).trim();
  const move = (i: number, j: number) => {
    const next = [...order];
    [next[i], next[j]] = [next[j], next[i]];
    setOrder(next);
  };
  async function create() {
    setBusy(true);
    try {
      if (
        (await studioClient.editor(workspaceId, source.path, null)).hash !==
        source.hash
      )
        throw new Error(
          "The seminar source changed. Reopen its outline before creating a variant.",
        );
      const annotated = await recordOrigins(
        content,
        source,
        order.filter((i) => included.has(i)).map((i) => frames[i]),
      );
      const bytes = new TextEncoder().encode(annotated);
      let binary = "";
      for (let i = 0; i < bytes.length; i += 8192)
        binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
      await studioClient.mutate(workspaceId, {
        action: "createFile",
        checkpointId: null,
        path,
        base64: btoa(binary),
      });
      onCreated(path);
    } catch (e) {
      setError(`Couldn't create the variant. ${workbenchErrorMessage(e)}`);
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet
      open
      width={520}
      title="Create talk variant"
      onClose={() => {
        if (!busy) onClose();
      }}
    >
      <div className="space-y-4 p-4 text-ui-label">
        <p className="break-all font-mono">{source.path}</p>
        {parent && onReview && (
          <FrameRefresh
            workspaceId={workspaceId}
            source={source}
            parentPath={parent.path}
            onReview={onReview}
          />
        )}
        {outline.error ? (
          <Notice tone="error" role="alert">
            {outline.error}
          </Notice>
        ) : (
          <fieldset disabled={busy} className="space-y-3">
            <legend>Frames in this source</legend>
            <p className="text-ink-muted">
              Included files stay linked. Frames can move across adjacent frames
              in the same section.
            </p>
            <ol>
              {order.map((id, i) => (
                <li
                  key={id}
                  className="flex items-center gap-2 border-b border-line py-1"
                >
                  <Checkbox
                    className="flex-1"
                    label={frames[id].title}
                    checked={included.has(id)}
                    onChange={(checked) => {
                      const next = new Set(included);
                      if (checked) next.add(id);
                      else next.delete(id);
                      setIncluded(next);
                    }}
                  />
                  <IconButton
                    size="sm"
                    label={"Move " + frames[id].title + " earlier"}
                    disabled={!cleanGap(i - 1)}
                    onClick={() => move(i, i - 1)}
                  >
                    <Icon name="arrow-up" className="h-4 w-4" />
                  </IconButton>
                  <IconButton
                    size="sm"
                    label={"Move " + frames[id].title + " later"}
                    disabled={!cleanGap(i)}
                    onClick={() => move(i, i + 1)}
                  >
                    <Icon name="arrow-down" className="h-4 w-4" />
                  </IconButton>
                </li>
              ))}
            </ol>
            {onAskFrame && (
              <details>
                <summary>Draft a shorter frame</summary>
                <div className="flex flex-wrap items-center gap-2 py-2">
                  <Select
                    label="Frame to shorten"
                    value={String(promptFrame)}
                    onChange={(value) => setPromptFrame(Number(value))}
                    options={frames.map((f, i) => ({
                      value: String(i),
                      label: `${f.title} · line ${f.line}`,
                    }))}
                  />
                  <Button
                    onClick={() => {
                      const frame = frames[promptFrame];
                      const encoder = new TextEncoder();
                      const quote = source.content.slice(
                        frame.start,
                        frame.end,
                      );
                      const start = encoder.encode(
                        source.content.slice(0, frame.start),
                      ).length;
                      onAskFrame({
                        path: source.path,
                        hash: source.hash,
                        quote,
                        start,
                        end: start + encoder.encode(quote).length,
                        line: frame.line,
                        draft: false,
                      });
                    }}
                  >
                    Ask about this frame
                  </Button>
                </div>
              </details>
            )}
            <TextField
              label="New file name"
              error={
                validName
                  ? undefined
                  : "Use letters, numbers, spaces, dots, dashes or underscores, and end with .tex."
              }
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
            <details onToggle={(e) => setShowDiff(e.currentTarget.open)}>
              <summary>Preview source changes</summary>
              {showDiff && content && (
                <pre className="overflow-auto p-2">
                  {createTwoFilesPatch(
                    source.path,
                    path,
                    source.content,
                    content,
                  )}
                </pre>
              )}
            </details>
            <Button
              variant="primary"
              disabled={
                !included.size ||
                !validName ||
                path.toLowerCase() === source.path.toLowerCase()
              }
              onClick={() => void create()}
            >
              {busy ? "Creating…" : "Create variant"}
            </Button>
          </fieldset>
        )}
        {error && (
          <Notice tone="error" role="alert">
            {error}
          </Notice>
        )}
      </div>
    </Sheet>
  );
}
