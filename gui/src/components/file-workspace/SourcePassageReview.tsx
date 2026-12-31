import { useState, useEffect } from "react";
import type { PassageRequest } from "./PassageReview";
import { notify } from "../DialogService";
import {
  locatePassage,
  sourceAnchor,
  sourceKey,
  type SourceAnchor,
} from "../../lib/passageReview";
import PassageReview from "./PassageReview";

export function useSourceReviewRequest(key: string) {
  const [request, setRequest] = useState<{
    key: string;
    passage: PassageRequest<SourceAnchor>;
  } | null>(null);
  useEffect(() => setRequest(null), [key]);
  return {
    requested: request?.key === key ? request.passage : null,
    open: (passage: PassageRequest<SourceAnchor>) =>
      setRequest({ key, passage }),
    clearRequest: () => setRequest(null),
  };
}

export default function SourcePassageReview({
  workspaceId,
  checkpointId,
  path,
  text,
  selection,
  onApply,
  onReveal,
  menu,
  size,
}: {
  size?: "xs" | "sm";
  menu: ReturnType<typeof useSourceReviewRequest>;
  workspaceId: string;
  checkpointId?: string | null;
  path: string;
  text: string;
  selection: { start: number; end: number; quote: string } | null;
  onApply?: (text: string) => void;
  onReveal: (anchor: SourceAnchor) => void;
}) {
  const anchor =
    selection?.quote &&
    selection.end - selection.start <= 16000 &&
    text.slice(selection.start, selection.end) === selection.quote
      ? sourceAnchor(text, selection.start, selection.end)
      : null;
  const key = sourceKey(path, checkpointId);
  return (
    <PassageReview
      key={workspaceId + key}
      size={size}
      document={{ workspaceId, key, title: path }}
      text={text}
      selection={anchor}
      requested={menu.requested}
      clearRequest={menu.clearRequest}
      onApply={onApply}
      onReveal={(a) => {
        if ("page" in a) return;
        const start = locatePassage(text, a);
        if (start === null) {
          notify(
            "The passage changed or occurs more than once. Its original wording is saved in Comments.",
            "info",
          );
          return;
        }
        onReveal(sourceAnchor(text, start, start + a.quote.length));
      }}
    />
  );
}
