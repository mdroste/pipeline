import { useEffect, useId, useState } from "react";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { studioClient } from "../../lib/studioClient";
import { quoteRanges, type MappedPassage } from "../../lib/passageReview";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { Button, Notice, TextField } from "../../ui";

export default function ChoosePassageSource({
  ws,
  checkpoint,
  quote,
  onMatches,
}: {
  ws: string;
  checkpoint: string | null;
  quote: string;
  onMatches: (matches: MappedPassage[]) => void;
}) {
  const [path, setPath] = useState("");
  const [paths, setPaths] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const list = useId();
  const directory = path.slice(0, Math.max(0, path.lastIndexOf("/")));
  useEffect(() => {
    let live = true;
    const adapter = workspaceFileAdapter({
      workspaceId: ws,
      checkpointId: checkpoint,
    });
    adapter
      .list?.(directory)
      .then((listing) => {
        if (live)
          setPaths(
            listing.entries
              .filter(
                (e) =>
                  e.kind === "folder" ||
                  /\.(tex|qmd|rmd|typ|md)$/i.test(e.name),
              )
              .map((e) => e.path + (e.kind === "folder" ? "/" : "")),
          );
      })
      .catch(() => {
        if (live) setPaths([]);
      });
    return () => {
      live = false;
    };
  }, [ws, checkpoint, directory]);
  const search = async () => {
    setError("");
    setBusy(true);
    try {
      const source = await studioClient.editor(ws, path.trim(), checkpoint);
      const matches = quoteRanges(source.content, quote);
      if (!matches.length) {
        setError("This phrase does not occur in the chosen source.");
        return;
      }
      onMatches(
        matches.map((anchor) => ({
          anchor,
          source,
          method: "Current source text",
        })),
      );
    } catch (e) {
      setError(`Couldn't search the source. ${workbenchErrorMessage(e)}`);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="review-match">
      <TextField
        label="Search a source file"
        list={list}
        placeholder="paper/main.qmd"
        value={path}
        onChange={(e) => setPath(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && path.trim() && !busy) void search();
        }}
      />
      <datalist id={list}>
        {paths.map((p) => (
          <option key={p} value={p} />
        ))}
      </datalist>
      <Button
        size="sm"
        className="justify-self-start"
        disabled={!path.trim() || busy}
        onClick={() => void search()}
      >
        {busy ? "Searching…" : "Find selected text"}
      </Button>
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
    </div>
  );
}
