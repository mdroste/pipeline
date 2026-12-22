// The document's figures and tables, and their images. The list is one read;
// each image is read when it comes into view and kept for the page's lifetime.
import { useCallback, useEffect, useRef, useState } from "react";
import { artifactClient } from "../../lib/artifactClient";
import type {
  RunExhibit,
  RunExhibitPart,
  RunManifest,
} from "../../lib/artifactTypes";
import { IMAGE_MIME, ext } from "./format";

export interface ExhibitPicture {
  src: string;
  /** Left, top, right, bottom shares to show of a whole page's image. */
  crop: [number, number, number, number] | null;
}
export type LoadPicture = (part: RunExhibitPart) => Promise<ExhibitPicture>;

/** Null until the list is read; empty when the document has none. */
export function useExhibits(runId: string, enabled: boolean) {
  const [loaded, setLoaded] = useState<{
    runId: string;
    exhibits: RunExhibit[];
  } | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    artifactClient
      .exhibits(runId)
      .then((exhibits) => live && setLoaded({ runId, exhibits }))
      .catch((error) => {
        // Every saved image is still listed under Files.
        console.error("Failed to list figures and tables:", error);
        if (live) setLoaded({ runId, exhibits: [] });
      });
    return () => {
      live = false;
    };
  }, [enabled, runId]);
  return loaded?.runId === runId ? loaded.exhibits : null;
}

export function usePictures(runId: string, manifest: RunManifest | null) {
  const pictures = useRef(new Map<string, Promise<ExhibitPicture>>());
  useEffect(() => {
    const cache = pictures.current;
    return () => cache.clear();
  }, [runId]);
  return useCallback<LoadPicture>(
    (part) => {
      const key = part.rel_path ?? `${part.page}:${part.region?.join() ?? ""}`;
      const known = pictures.current.get(key);
      if (known) return known;
      const picture = readPicture(runId, manifest, part);
      pictures.current.set(key, picture);
      // A failed read is not kept, so opening the figure tries again.
      picture.catch(() => pictures.current.delete(key));
      return picture;
    },
    [manifest, runId],
  );
}

async function readPicture(
  runId: string,
  manifest: RunManifest | null,
  part: RunExhibitPart,
): Promise<ExhibitPicture> {
  const image = async (path: string) => {
    const mime = IMAGE_MIME[ext(path)];
    const { base64 } = await artifactClient.read(runId, path);
    if (!mime || !base64) throw new Error("This image can’t be shown here.");
    return { src: `data:${mime};base64,${base64}`, crop: null };
  };
  if (part.rel_path && ext(part.rel_path) === "pdf") {
    const { base64 } = await artifactClient.pdfPage(runId, part.rel_path, 1);
    return { src: `data:image/jpeg;base64,${base64}`, crop: null };
  }
  if (part.rel_path) return image(part.rel_path);
  if (!part.page) throw new Error("No image was saved.");
  if (part.region && part.page_size) {
    const { mime, base64, crop } = await artifactClient.pageRegion(
      runId,
      part.page,
      part.region,
      part.page_size,
    );
    return { src: `data:${mime};base64,${base64}`, crop };
  }
  if (manifest?.page_artifacts) {
    const { base64 } = await artifactClient.page(runId, part.page);
    const mime = IMAGE_MIME[manifest.page_artifacts.extension] ?? "image/jpeg";
    if (!base64) throw new Error("The page image is too large to show.");
    return { src: `data:${mime};base64,${base64}`, crop: null };
  }
  const page = manifest?.artifacts.find(
    ({ group, label }) => group === "pages" && label === `Page ${part.page}`,
  );
  if (!page) throw new Error(`Page ${part.page} has no saved image.`);
  return image(page.rel_path);
}

/** Whether there is anything to draw for an exhibit. */
export const hasPicture = ({ parts }: RunExhibit) =>
  parts.some((part) => part.rel_path || part.page);
