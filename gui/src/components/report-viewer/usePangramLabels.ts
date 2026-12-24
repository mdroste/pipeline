// Pangram's labels on the document a Deslopify review read, when the
// researcher has a finished Pangram Check of it. Looked for only once the paper
// is on screen, and never needed: without a check, or if one can't be read,
// there is nothing to show.
import { useEffect, useState } from "react";
import {
  pangramCheckOf,
  pangramLabels,
  type SecondLabel,
} from "../../lib/pangramLabels";
import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import type { EditReading } from "../../lib/reviewTypes";

export default function usePangramLabels(
  runId: string | null,
  reading: EditReading,
  wanted: boolean,
): ReadonlyMap<number, SecondLabel> | null {
  const [labels, setLabels] = useState<ReadonlyMap<number, SecondLabel> | null>(
    null,
  );
  useEffect(() => {
    if (!wanted || !runId) return;
    let live = true;
    const look = async () => {
      const check = pangramCheckOf(await reviewHistoryClient.list(), runId);
      if (!check) return;
      const { products } = await reviewHistoryClient.report({ runId: check });
      if (live && products?.pangram)
        setLabels(pangramLabels(products.pangram, reading.paragraphs));
    };
    look().catch(() => undefined);
    return () => {
      live = false;
    };
  }, [runId, reading, wanted]);
  return labels;
}
