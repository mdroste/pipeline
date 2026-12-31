import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
  type ImgHTMLAttributes,
} from "react";
import {
  absoluteLocalFilePath,
  resolveFileLink,
  type FileLocation,
} from "../../lib/fileLinks";
import { copyImage, copyText } from "../../lib/clipboard";
import { notify } from "../DialogService";
import {
  ContextMenu,
  MenuGroups,
  MenuItem,
  Spinner,
  useContextMenu,
} from "../../ui";

export interface FileNavigation {
  path: string;
  /** Canonical registered root used only to map absolute Markdown links. */
  root?: string;
  open: (location: FileLocation) => void | Promise<void>;
  openAbsolute?: (location: FileLocation) => void | Promise<void>;
  image: (path: string) => Promise<string>;
}
export const FileNavigationContext = createContext<FileNavigation | null>(null);
export const useFileNavigation = () => useContext(FileNavigationContext);

export function FileNavigationScope({
  value,
  children,
}: {
  value: FileNavigation;
  children: ReactNode;
}) {
  const stable = useMemo(
    () => value,
    [value.path, value.root, value.open, value.openAbsolute, value.image],
  );
  return (
    <FileNavigationContext.Provider value={stable}>
      {children}
    </FileNavigationContext.Provider>
  );
}

export function MarkdownImage({
  src,
  alt,
  node: _node,
  ...props
}: ImgHTMLAttributes<HTMLImageElement> & { node?: unknown }) {
  const navigation = useFileNavigation();
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState("");
  const menu = useContextMenu<HTMLImageElement>();
  const location =
    typeof src === "string" && navigation
      ? resolveFileLink(navigation.path, src, navigation.root)
      : null;
  useEffect(() => {
    let live = true;
    setUrl(null);
    setError("");
    const location =
      typeof src === "string" && navigation
        ? resolveFileLink(navigation.path, src, navigation.root)
        : null;
    const absolutePath =
      typeof src === "string" && navigation?.openAbsolute
        ? absoluteLocalFilePath(src)
        : null;
    const imagePath = location?.path ?? absolutePath;
    if (!imagePath || !navigation) {
      setError("Image is not available in this document’s files.");
      return;
    }
    void navigation
      .image(imagePath)
      .then((value) => {
        if (live) setUrl(value);
      })
      .catch(() => {
        if (live) setError(`Image unavailable: ${src}`);
      });
    return () => {
      live = false;
    };
  }, [src, navigation]);
  if (url)
    return (
      <>
        <img
          {...props}
          src={url}
          alt={alt}
          onContextMenu={(event) =>
            menu.onContextMenu(event.currentTarget)(event)
          }
        />
        <ContextMenu menu={menu} label="Image actions">
          <MenuGroups
            groups={[
              [
                location && navigation && (
                  <MenuItem onSelect={() => void navigation.open(location)}>
                    Open in Pipeline
                  </MenuItem>
                ),
              ],
              [
                menu.target && (
                  <MenuItem
                    onSelect={() => {
                      const image = menu.target;
                      if (!image) return;
                      void copyImage(image).then((copied) =>
                        notify(
                          copied
                            ? "Copied image."
                            : "Couldn’t copy this image. Open it in Pipeline or on your computer instead.",
                          copied ? "success" : "error",
                        ),
                      );
                    }}
                  >
                    Copy image
                  </MenuItem>
                ),
                location && (
                  <MenuItem
                    onSelect={() => void copyText(location.path, "path")}
                  >
                    Copy path
                  </MenuItem>
                ),
              ],
            ]}
          />
        </ContextMenu>
      </>
    );
  if (!error)
    return (
      <Spinner inline label={alt ? `Loading ${alt}…` : "Loading image…"} />
    );
  return (
    <span className="file-missing-image">
      {alt || "Image"} · {error}
    </span>
  );
}
