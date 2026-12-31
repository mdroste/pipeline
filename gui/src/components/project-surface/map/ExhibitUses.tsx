import { useEffect, useRef, useState } from "react";
import { projectMapClient } from "../../../lib/project-map/client";
import type { MapExhibit, ProjectMap } from "../../../lib/project-map/types";
import type { FileLocation } from "../../../lib/fileLinks";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import Button from "../../../ui/Button";
import EmptyState from "../../../ui/EmptyState";

interface Use {
  output: string;
  location: FileLocation;
}

export default function ExhibitUses({
  workspaceId,
  asset,
  exhibit,
  map,
  roots,
  onOpen,
}: {
  workspaceId: string;
  asset: string;
  exhibit: MapExhibit;
  map: ProjectMap;
  roots: string[];
  onOpen: (location: FileLocation) => void;
}) {
  const uses: Use[] = [
    {
      output: map.paper?.root ?? exhibit.path,
      location: { path: exhibit.path, line: exhibit.line },
    },
  ];
  for (const deck of map.decks ?? []) {
    const found = deck.files.find((f) => f.path === asset);
    if (found && deck.path !== map.paper?.root)
      uses.push({
        output: deck.path,
        location: { path: found.source, line: found.line },
      });
  }
  const covered = new Set([
    map.paper?.root,
    ...(map.decks ?? []).map((d) => d.path),
  ]);
  const remaining = roots.filter((p) => !covered.has(p));
  const token = useRef(0);
  const [extra, setExtra] = useState<Use[]>([]);
  const [notes, setNotes] = useState<string[]>([]);
  const [state, setState] = useState<"ready" | "reading" | "done">("ready");
  useEffect(() => {
    setExtra([]);
    setNotes([]);
    setState("ready");
    return () => {
      token.current++;
    };
  }, [workspaceId, map, asset, roots.join("\n")]);
  async function find() {
    const request = ++token.current;
    setState("reading");
    const found: Use[] = [],
      partial: string[] = [];
    for (const output of remaining) {
      try {
        const other = await projectMapClient.read(workspaceId, output);
        const match = other.exhibits.find((e) =>
          e.files.some((f) => f.path === asset),
        );
        const slide = other.decks
          ?.find((d) => d.path === output)
          ?.files.find((f) => f.path === asset);
        if (match)
          found.push({
            output,
            location: { path: match.path, line: match.line },
          });
        else if (slide)
          found.push({
            output,
            location: { path: slide.source, line: slide.line },
          });
        if (!other.coverage.complete)
          partial.push(output + " was only partly read.");
      } catch (e) {
        partial.push(`${output}: ${workbenchErrorMessage(e)}`);
      }
      if (request !== token.current) return;
    }
    setExtra(found);
    setNotes(partial);
    setState("done");
  }
  return (
    <div className="space-y-1">
      {[...uses, ...extra].map((u) => (
        <button
          key={u.output}
          type="button"
          className="map-path block text-left"
          onClick={() => onOpen(u.location)}
        >
          {u.output}
        </button>
      ))}
      {remaining.length > 0 && state !== "done" && (
        <Button
          variant="quiet"
          disabled={state === "reading"}
          onClick={() => void find()}
        >
          {state === "reading"
            ? "Reading outputs…"
            : "Check remaining outputs (" + remaining.length + ")"}
        </Button>
      )}
      {state === "done" && extra.length === 0 && (
        <EmptyState compact title="No other outputs refer to this file." />
      )}
      {notes.map((note) => (
        <p key={note} className="text-ink-muted">
          {note}
        </p>
      ))}
    </div>
  );
}
