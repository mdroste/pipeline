// One image of a figure or table. A crop of a saved page is that page's image
// behind a window the size of the exhibit.
import { useEffect, useRef, useState } from "react";
import type { RunExhibitPart } from "../../lib/artifactTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { ExhibitPicture as Picture, LoadPicture } from "./useExhibits";

/** True once the element has come near the viewport. */
function useSeen(lazy: boolean) {
  const element = useRef<HTMLDivElement>(null);
  const [seen, setSeen] = useState(
    !lazy || typeof IntersectionObserver === "undefined",
  );
  useEffect(() => {
    const node = element.current;
    if (seen || !node) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setSeen(true);
      },
      { rootMargin: "300px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [seen]);
  return [element, seen] as const;
}

export default function ExhibitPicture({
  part,
  alt,
  load,
  thumbnail = false,
}: {
  part: RunExhibitPart;
  alt: string;
  load: LoadPicture;
  /** Fit a fixed frame, and read the image only when it scrolls into view. */
  thumbnail?: boolean;
}) {
  const [element, seen] = useSeen(thumbnail);
  const [picture, setPicture] = useState<Picture | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!seen) return;
    let live = true;
    setPicture(null);
    setError("");
    load(part)
      .then((next) => live && setPicture(next))
      .catch((cause) => live && setError(workbenchErrorMessage(cause)));
    return () => {
      live = false;
    };
  }, [load, part, seen]);

  const crop = picture?.crop;
  const [width, height] = part.page_size ?? [1, 1];
  const shape = crop
    ? ((crop[2] - crop[0]) * width) / ((crop[3] - crop[1]) * height)
    : 1;
  return (
    <div
      ref={element}
      className={
        thumbnail
          ? "flex h-full w-full items-center justify-center"
          : "flex min-h-24 justify-center"
      }
    >
      {picture &&
        (crop ? (
          <div
            role="img"
            aria-label={alt}
            className="relative overflow-hidden"
            style={{
              aspectRatio: shape,
              // A frame is 4 by 3; the longer side fills it.
              ...(thumbnail && shape < 4 / 3
                ? { height: "100%" }
                : { width: "100%" }),
            }}
          >
            <img
              src={picture.src}
              alt=""
              className="absolute max-w-none"
              style={{
                width: `${100 / (crop[2] - crop[0])}%`,
                left: `${(-100 * crop[0]) / (crop[2] - crop[0])}%`,
                top: `${(-100 * crop[1]) / (crop[3] - crop[1])}%`,
              }}
            />
          </div>
        ) : (
          <img
            src={picture.src}
            alt={alt}
            className={`h-auto max-w-full object-contain ${thumbnail ? "max-h-full" : ""}`}
          />
        ))}
      {error && (
        <p className="self-center p-2 text-center text-ui-meta">{error}</p>
      )}
    </div>
  );
}
