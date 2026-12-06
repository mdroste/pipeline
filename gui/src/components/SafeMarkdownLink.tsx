import type {
  AnchorHTMLAttributes,
  MouseEvent as ReactMouseEvent,
  ReactNode,
} from "react";
import { open as openExternal } from "@tauri-apps/plugin-shell";
import { notify } from "./DialogService";
import { useFileNavigation } from "./file-workspace/FileNavigation";
import { absoluteLocalFileLocation, resolveFileLink } from "../lib/fileLinks";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { keepsNativeMenu } from "../lib/nativeContextMenu";
import { copyText } from "../lib/clipboard";
import {
  ContextMenu,
  MenuGroups,
  MenuItem,
  useContextMenu,
  type ContextMenuController,
} from "../ui";

type SafeMarkdownLinkProps = AnchorHTMLAttributes<HTMLAnchorElement> & {
  node?: unknown;
};

const EXTERNAL_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

/**
 * Model-authored Markdown is untrusted navigation input. Only links that can
 * safely be handed to the operating system are treated as external links.
 */
export function safeExternalHref(href: string | undefined): string | null {
  const candidate = href?.trim();
  if (!candidate) return null;

  try {
    const parsed = new URL(candidate);
    if (!EXTERNAL_PROTOCOLS.has(parsed.protocol.toLowerCase())) return null;
    if (
      (parsed.protocol === "http:" || parsed.protocol === "https:") &&
      !parsed.hostname
    ) {
      return null;
    }
    return candidate;
  } catch {
    return null;
  }
}

function openFromDesktop(
  event: ReactMouseEvent<HTMLAnchorElement>,
  href: string,
) {
  event.preventDefault();
  void openExternal(href).catch((error) => {
    console.error("Could not open external Markdown link:", error);
    notify(
      `Could not open the external link: ${
        error instanceof Error ? error.message : String(error)
      }`,
    );
  });
}

/** The DOI in a doi.org link, such as 10.1257/aer.20181234. */
export function doiOf(href: string): string | null {
  try {
    const url = new URL(href);
    if (!/^(dx\.)?doi\.org$/i.test(url.hostname)) return null;
    const doi = decodeURIComponent(url.pathname.slice(1));
    return /^10\.\S+\/\S+/.test(doi) ? doi : null;
  } catch {
    return null;
  }
}

/** Opens a link's menu on right-click or the context-menu key, noting its text. */
function linkMenuHandler(menu: ContextMenuController<string>) {
  return (event: ReactMouseEvent<HTMLElement>) => {
    if (event.defaultPrevented) return;
    if (keepsNativeMenu(event.target, document.getSelection())) return;
    event.preventDefault();
    menu.open(event.currentTarget.textContent ?? "", event.currentTarget, {
      x: event.clientX,
      y: event.clientY,
    });
  };
}

function LinkMenu({
  menu,
  groups,
}: {
  menu: ContextMenuController<string>;
  groups: ReactNode[][];
}) {
  const text = menu.target?.trim();
  return (
    <ContextMenu menu={menu} label="Link actions">
      <MenuGroups
        groups={[
          ...groups,
          [
            text && (
              <MenuItem onSelect={() => void copyText(text, "link text")}>
                Copy link text
              </MenuItem>
            ),
          ],
        ]}
      />
    </ContextMenu>
  );
}

/**
 * ReactMarkdown anchor renderer that keeps external navigation out of the
 * application WebView. Same-document fragments scroll to their target without
 * touching the window hash, which holds the app's route; all other relative or
 * unsafe URLs render inert.
 */
export default function SafeMarkdownLink({
  href,
  children,
  node: _node,
  onClick,
  onAuxClick,
  className,
  title,
  ...props
}: SafeMarkdownLinkProps) {
  const navigation = useFileNavigation();
  const menu = useContextMenu<string>();
  const onContextMenu = linkMenuHandler(menu);
  if (href?.startsWith("#")) {
    const goTo = () =>
      document
        .getElementById(href.slice(1))
        ?.scrollIntoView({ block: "center" });
    return (
      <>
        <a
          {...props}
          className={className}
          title={title}
          href={href}
          onClick={(event) => {
            onClick?.(event);
            if (event.defaultPrevented) return;
            event.preventDefault();
            goTo();
          }}
          onAuxClick={onAuxClick}
          onContextMenu={onContextMenu}
        >
          {children}
        </a>
        <LinkMenu
          menu={menu}
          groups={[[<MenuItem onSelect={goTo}>Go to</MenuItem>]]}
        />
      </>
    );
  }

  const externalHref = safeExternalHref(href);
  if (!externalHref) {
    const scoped =
      href && navigation
        ? resolveFileLink(navigation.path, href, navigation.root)
        : null;
    const open = scoped ? navigation?.open : navigation?.openAbsolute;
    const location =
      scoped ?? (href && open ? absoluteLocalFileLocation(href) : null);
    if (location && open) {
      const openFile = (event: ReactMouseEvent<HTMLAnchorElement>) => {
        event.preventDefault();
        void Promise.resolve(open(location)).catch((error) =>
          notify(`Could not open this file: ${workbenchErrorMessage(error)}`),
        );
      };
      return (
        <>
          <a
            {...props}
            className={className}
            title={title ?? `Open ${location.path} in Pipeline`}
            href={href}
            onClick={openFile}
            onAuxClick={(event) => {
              if (event.button === 1) openFile(event);
            }}
            onContextMenu={onContextMenu}
          >
            {children}
          </a>
          <LinkMenu
            menu={menu}
            groups={[
              [
                <MenuItem
                  onSelect={() =>
                    void Promise.resolve(open(location)).catch((error) =>
                      notify(
                        `Could not open this file: ${workbenchErrorMessage(error)}`,
                      ),
                    )
                  }
                >
                  Open in Pipeline
                </MenuItem>,
              ],
              [
                <MenuItem onSelect={() => void copyText(location.path, "path")}>
                  Copy path
                </MenuItem>,
              ],
            ]}
          />
        </>
      );
    }
    // An unresolved target is still worth copying, to find the file by hand.
    return (
      <>
        <span
          className={className}
          title={title ?? "This link is unavailable in the document’s files."}
          onContextMenu={href ? onContextMenu : undefined}
        >
          {children}
        </span>
        {href && (
          <LinkMenu
            menu={menu}
            groups={[
              [
                <MenuItem onSelect={() => void copyText(href, "link target")}>
                  Copy link target
                </MenuItem>,
              ],
            ]}
          />
        )}
      </>
    );
  }

  const email = externalHref.toLowerCase().startsWith("mailto:")
    ? externalHref.slice("mailto:".length).split("?")[0]
    : null;
  const doi = doiOf(externalHref);
  return (
    <>
      <a
        {...props}
        className={className}
        title={title}
        href={externalHref}
        onClick={(event) => {
          onClick?.(event);
          if (!event.defaultPrevented) openFromDesktop(event, externalHref);
        }}
        onAuxClick={(event) => {
          onAuxClick?.(event);
          // A middle-click opens like an ordinary click; a right-click opens
          // the link's menu below.
          if (!event.defaultPrevented && event.button === 1) {
            openFromDesktop(event, externalHref);
          }
        }}
        onContextMenu={onContextMenu}
      >
        {children}
      </a>
      <LinkMenu
        menu={menu}
        groups={[
          [
            <MenuItem
              onSelect={() =>
                void openExternal(externalHref).catch((error) =>
                  notify(
                    `Could not open the external link: ${
                      error instanceof Error ? error.message : String(error)
                    }`,
                  ),
                )
              }
            >
              {email ? "Write an email" : "Open in browser"}
            </MenuItem>,
          ],
          [
            email ? (
              <MenuItem onSelect={() => void copyText(email, "email address")}>
                Copy email address
              </MenuItem>
            ) : (
              <MenuItem
                onSelect={() => void copyText(externalHref, "link address")}
              >
                Copy link address
              </MenuItem>
            ),
            doi && (
              <MenuItem onSelect={() => void copyText(doi, "DOI")}>
                Copy DOI
              </MenuItem>
            ),
          ],
        ]}
      />
    </>
  );
}
