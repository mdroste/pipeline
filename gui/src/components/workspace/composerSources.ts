// A conversation's sources in words: what each is used as, and its title.
import { useEffect, useRef, useState } from "react";
import {
  deskClient,
  type ContextItem,
  type OpenResearchObject,
} from "../../lib/deskClient";
import { plainLabel } from "../research-panel/format";

/** How a source is used, in the words a researcher would use. */
export const SOURCE_ROLES: Record<ContextItem["role"], string> = {
  main: "Main paper",
  source: "Source",
  data_dictionary: "Data dictionary",
  prior_draft: "Earlier draft",
  referee_report: "Referee report",
  result: "Result",
  supporting: "Supporting material",
};

export const sourceKey = (object: OpenResearchObject) =>
  `${object.kind}:${object.id}:${object.revision}:${object.start ?? ""}:${object.end ?? ""}`;

/**
 * Names sources by title. Reading a title loads the source's full text, so
 * only a dialog that lists them asks. Until a title is read, a source goes by
 * its kind.
 */
export function useSourceTitles(
  workspaceId: string | null | undefined,
  items: readonly ContextItem[],
) {
  const [titles, setTitles] = useState<Record<string, string>>({});
  const latest = useRef(items);
  latest.current = items;
  const wanted = [...new Set(items.map((item) => sourceKey(item.object)))].join(
    "\n",
  );
  useEffect(() => {
    if (!workspaceId || !wanted) return;
    let live = true;
    const objects = new Map(
      latest.current.map((item) => [sourceKey(item.object), item.object]),
    );
    void Promise.all(
      [...objects].map(async ([key, object]) => {
        const title = await deskClient.read(workspaceId, object).then(
          (source) => source.title,
          () => `${plainLabel(object.kind)} (couldn’t be read)`,
        );
        return [key, title] as const;
      }),
    ).then((read) => {
      if (live) setTitles(Object.fromEntries(read));
    });
    return () => {
      live = false;
    };
  }, [workspaceId, wanted]);
  return (item: ContextItem) =>
    titles[sourceKey(item.object)] ?? plainLabel(item.object.kind);
}
