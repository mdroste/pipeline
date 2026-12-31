// Zoom, pan and rotate for one image. Rotation changes this view only.
import { useEffect, useRef, useState } from "react";
import type {
  FileAdapter,
  FilePreview,
  ImagePreview,
} from "../../../lib/fileWorkspaceClient";
import { formatBytes } from "../../../lib/format";
import { couldnt } from "../../../lib/workbenchError";
import { copyImage } from "../../../lib/clipboard";
import { notify } from "../../DialogService";
import { ContextMenu, useContextMenu } from "../../../ui/ContextMenu";
import { MenuGroups, MenuItem, MenuLabel } from "../../../ui/Menu";
import Notice from "../../../ui/Notice";
import Spinner from "../../../ui/Spinner";
import { ViewerToolbar } from "../PaneTools";
import ZoomControls from "../ZoomControls";

const MIN_ZOOM = 0.05;
const MAX_ZOOM = 16;
const clamp = (value: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value));
const percent = (scale: number) => `${Math.round(scale * 100)}%`;
/** The fixed sizes in the zoom menu, beside Fit and Actual size. */
const SIZES = [0.5, 0.75, 1.5, 2, 4];

interface ImageProps {
  src: string;
  alt: string;
  bytes: number;
  note?: string;
  onFailed?: () => void;
}
/** Each image starts fresh: a reset effect could run after `load` has fired. */
export default function ImageViewer(props: ImageProps) {
  return <ImageFrame key={props.src} {...props} />;
}
function ImageFrame({ src, alt, bytes, note, onFailed }: ImageProps) {
  const frame = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState<number | null>(null);
  const [rotation, setRotation] = useState(0);
  const [natural, setNatural] = useState<{ w: number; h: number } | null>(null);
  const [failed, setFailed] = useState(false);
  const image = useRef<HTMLImageElement>(null);
  const menu = useContextMenu<"image">();
  const drag = useRef<{
    x: number;
    y: number;
    left: number;
    top: number;
  } | null>(null);
  // Fit depends on the frame, so a resized pane must refit.
  const [, setFrameSize] = useState(0);
  useEffect(() => {
    const box = frame.current;
    if (!box || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() =>
      setFrameSize(box.clientWidth * 100000 + box.clientHeight),
    );
    observer.observe(box);
    return () => observer.disconnect();
  }, []);
  const turned = rotation % 180 !== 0;
  const fitted = () => {
    const box = frame.current;
    if (!box || !natural) return 1;
    const [w, h] = turned ? [natural.h, natural.w] : [natural.w, natural.h];
    return Math.min(box.clientWidth / w, box.clientHeight / h, 1) || 1;
  };
  const scale = zoom ?? fitted();
  const nudge = (factor: number) => setZoom(clamp(scale * factor));
  const rotate = () => setRotation((old) => (old + 90) % 360);
  if (failed)
    return (
      <Notice tone="error" role="alert" className="file-pane-notice">
        Couldn’t show this image. Reload it, or open it externally.
      </Notice>
    );
  const width = natural ? natural.w * scale : undefined;
  const height = natural ? natural.h * scale : undefined;
  return (
    <div className="file-image">
      <ViewerToolbar
        label="Image view"
        menu={[
          <MenuLabel>Image</MenuLabel>,
          <MenuItem shortcut="R" onSelect={rotate}>
            Rotate clockwise
          </MenuItem>,
        ]}
      >
        <ZoomControls
          zoom={zoom === null ? `Fit · ${percent(scale)}` : percent(scale)}
          menuLabel="Image zoom"
          sizes={[
            [
              {
                label: "Fit",
                chosen: zoom === null,
                choose: () => setZoom(null),
              },
              {
                label: "Actual size",
                chosen: zoom === 1,
                choose: () => setZoom(1),
              },
            ],
            SIZES.map((size) => ({
              label: percent(size),
              chosen: zoom === size,
              choose: () => setZoom(size),
            })),
          ]}
          onStep={(direction) => nudge(1.25 ** direction)}
        />
        <span className="sr-only" aria-live="polite">
          {percent(scale)}
        </span>
        <span className="file-image-facts">
          {natural ? `${natural.w} × ${natural.h} · ` : ""}
          {formatBytes(bytes)}
          {note ? ` · ${note}` : ""}
        </span>
      </ViewerToolbar>
      <div
        ref={frame}
        className="file-image-frame"
        tabIndex={0}
        role="group"
        aria-label={`Image: ${alt}`}
        onContextMenu={menu.onContextMenu("image")}
        onWheel={(event) => {
          if (!event.ctrlKey && !event.metaKey) return;
          event.preventDefault();
          nudge(event.deltaY < 0 ? 1.1 : 1 / 1.1);
        }}
        onKeyDown={(event) => {
          if (menu.onMenuKey("image", event)) return;
          if (event.key === "+" || event.key === "=") nudge(1.25);
          else if (event.key === "-") nudge(1 / 1.25);
          else if (event.key === "0") setZoom(null);
          else if (event.key.toLowerCase() === "r") rotate();
        }}
        onPointerDown={(event) => {
          const box = frame.current;
          if (!box) return;
          drag.current = {
            x: event.clientX,
            y: event.clientY,
            left: box.scrollLeft,
            top: box.scrollTop,
          };
          box.setPointerCapture?.(event.pointerId);
        }}
        onPointerMove={(event) => {
          const box = frame.current;
          if (!box || !drag.current) return;
          box.scrollLeft = drag.current.left - (event.clientX - drag.current.x);
          box.scrollTop = drag.current.top - (event.clientY - drag.current.y);
        }}
        onPointerUp={() => {
          drag.current = null;
        }}
      >
        <div
          className="file-image-stage"
          style={
            natural
              ? {
                  width: turned ? height : width,
                  height: turned ? width : height,
                }
              : undefined
          }
        >
          <img
            ref={image}
            alt={alt}
            src={src}
            draggable={false}
            style={{
              width,
              height,
              transform: rotation ? `rotate(${rotation}deg)` : undefined,
            }}
            onLoad={(event) =>
              setNatural({
                w: event.currentTarget.naturalWidth,
                h: event.currentTarget.naturalHeight,
              })
            }
            onError={() => {
              setFailed(true);
              onFailed?.();
            }}
          />
        </div>
      </div>
      {/* Outside the frame, whose keys zoom and rotate. */}
      <ContextMenu menu={menu} label="Image actions">
        <MenuGroups
          groups={[
            [
              <MenuItem shortcut="+" onSelect={() => nudge(1.25)}>
                Zoom in
              </MenuItem>,
              <MenuItem shortcut="−" onSelect={() => nudge(1 / 1.25)}>
                Zoom out
              </MenuItem>,
              <MenuItem
                shortcut="0"
                checked={zoom === null}
                onSelect={() => setZoom(null)}
              >
                Fit
              </MenuItem>,
              <MenuItem checked={zoom === 1} onSelect={() => setZoom(1)}>
                Actual size
              </MenuItem>,
              <MenuItem shortcut="R" onSelect={rotate}>
                Rotate clockwise
              </MenuItem>,
            ],
            [
              natural && (
                <MenuItem
                  onSelect={() => {
                    if (!image.current) return;
                    void copyImage(image.current).then((copied) =>
                      notify(
                        copied
                          ? "Copied image."
                          : "Couldn’t copy this image. Open it externally instead.",
                        copied ? "success" : "error",
                      ),
                    );
                  }}
                >
                  Copy image
                </MenuItem>
              ),
            ],
          ]}
        />
      </ContextMenu>
    </div>
  );
}

/** A format the webview cannot decode, converted to PNG by the backend. */
export function ConvertedImage({
  adapter,
  file,
}: {
  adapter: FileAdapter;
  file: FilePreview;
}) {
  const [preview, setPreview] = useState<ImagePreview | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setPreview(null);
    setError("");
    if (!adapter.imagePreview) {
      setError("This image type can’t be shown here. Open it externally.");
      return;
    }
    adapter
      .imagePreview(file.path)
      .then((value) => live && setPreview(value))
      .catch((e) => live && setError(couldnt("show this image", e)));
    return () => {
      live = false;
    };
  }, [adapter, file.path, file.hash]);
  if (error)
    return (
      <Notice tone="error" role="alert" className="file-pane-notice">
        {error}
      </Notice>
    );
  if (!preview) return <Spinner label="Converting image…" />;
  const reduced =
    preview.width < preview.sourceWidth
      ? `Reduced from ${preview.sourceWidth} × ${preview.sourceHeight}`
      : "";
  const pages = preview.pages > 1 ? `Page 1 of ${preview.pages}` : "";
  return (
    <ImageViewer
      alt={file.path}
      bytes={file.bytes}
      src={`data:${preview.mime};base64,${preview.base64}`}
      note={[pages, reduced].filter(Boolean).join(" · ")}
    />
  );
}
