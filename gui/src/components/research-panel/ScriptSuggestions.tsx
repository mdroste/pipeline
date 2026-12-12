import { useEffect, useState } from "react";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { guessPlatform } from "../../lib/workbench/toolchains";

// Only propose literal, relative outputs. Adding one changes the reviewed
// profile, so never silently change the list or evaluate project code.
export function suggestOutputs(path: string, text: string) {
  const stata = /\.do$/i.test(path);
  const found = new Set<string>();
  for (const line of text.split(/\r\n?|\n/)) {
    if (/^\s*(?:#|\/\/|\*)/.test(line)) continue;
    const match = stata
      ? line.match(
          /^\s*(?:(?:qui(?:etly)?|cap(?:ture)?|noisily)\s+)*(?:graph\s+export|export\s+(?:delimited|excel)(?:\s+using)?|save(?:old)?)\s+(?:"([^"]+)"|([^\s,]+))/i,
        )
      : line.match(
          /(?:^|[.\s;])(?:savefig|ggsave|write\.csv|to_csv|to_parquet|to_excel|to_stata|to_latex)\s*\(\s*(?:(?:filename|fname)\s*=\s*)?["']([^"']+)["']\s*(?=[,)])/,
        );
    const name = match?.[1] ?? match?.[2];
    if (
      !name ||
      name.trim() !== name ||
      /[\u0000-\u001f$`{}:~*?<>|\\]/.test(name) ||
      name.split("/").some((p) => !p || p === "." || p === "..")
    )
      continue;
    if (
      /\.(?:pdf|png|jpg|jpeg|svg|eps|tiff?|webp|gif|csv|tsv|dta|parquet|xlsx?|tex)$/i.test(
        name,
      ) &&
      name !== path
    )
      found.add(name);
    if (found.size >= 50) break;
  }
  return [...found];
}

export default function ScriptSuggestions({
  workspaceId,
  path,
  outputs,
  onAdd,
  onAlias,
}: {
  workspaceId: string;
  path: string;
  outputs: string[];
  onAdd: (file: string) => void;
  onAlias?: () => void;
}) {
  const [items, setItems] = useState<string[]>([]);
  useEffect(() => {
    let live = true;
    setItems([]);
    void workspaceFileAdapter({ workspaceId })
      .readInline?.(path)
      .then((file) => {
        if (live && file.text) setItems(suggestOutputs(path, file.text));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [workspaceId, path]);
  const remaining = items.filter((item) => !outputs.includes(item));
  return (
    <>
      {onAlias &&
        guessPlatform() === "macos" &&
        /^[\w ./-]+\.do$/i.test(path) && (
          <button type="button" className="ui-button" onClick={onAlias}>
            Use the stata login shell alias
          </button>
        )}
      {!!remaining.length && (
        <div className="space-y-1 text-xs">
          <p>
            Possible outputs in the saved script. Check paths relative to the
            working folder.
          </p>
          {remaining.map((item) => (
            <button
              className="mr-1 rounded border border-line px-2 py-1"
              type="button"
              key={item}
              onClick={() => onAdd(item)}
            >
              Add {item}
            </button>
          ))}
        </div>
      )}
    </>
  );
}
