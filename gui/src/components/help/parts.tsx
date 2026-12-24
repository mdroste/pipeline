// Building blocks for Help topics. A control is named exactly as the app shows
// it, and a place in the app is a link that goes there.
import { createContext, useContext, useState, type ReactNode } from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import type { HelpSection } from "../../lib/router";
import type { AppPage } from "../NavRail";
import type { GetStartedView } from "../../lib/getStarted";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export interface HelpActions {
  /** Opens an app page; places are plain text without it. */
  go?: (page: AppPage) => void;
  /** Opens a Settings section, scrolled to one control. */
  goSettings?: (section: string, targetId?: string) => void;
  /** Opens the Full Parser's install card in Settings. */
  openPdfSettings?: () => void;
  /** Opens the setup guide or one of the example walkthroughs. */
  startTour: (view: GetStartedView) => void;
  /** Moves to another Help topic. */
  showTopic: (id: HelpSection) => void;
  builtinReviews: { name: string; description: string }[];
}

export const HelpContext = createContext<HelpActions | null>(null);

export function useHelp(): HelpActions {
  const value = useContext(HelpContext);
  if (!value) throw new Error("Help parts need a HelpContext provider.");
  return value;
}

/** The name of a control, written exactly as the app shows it. */
export function Label({ children }: { children: ReactNode }) {
  return <strong className="help-label">{children}</strong>;
}

/** A place in the app, such as Settings › Models, that opens when selected.
 *  Without a handler it is only the name. */
export function Place({ name, onOpen }: { name: string; onOpen?: () => void }) {
  if (!onOpen) return <Label>{name}</Label>;
  return (
    <button type="button" className="help-link" onClick={onOpen}>
      {name}
    </button>
  );
}

export function Code({ children }: { children: ReactNode }) {
  return <code className="help-code">{children}</code>;
}

/** Keys pressed together, drawn as key caps. */
export function Keys({ keys }: { keys: readonly string[] }) {
  return (
    <span className="help-keys">
      {keys.map((key) => (
        <kbd key={key}>{key}</kbd>
      ))}
    </span>
  );
}

/** Names on the left, what each one means on the right. */
export function Terms({
  items,
}: {
  items: { name: string; label?: ReactNode; description: ReactNode }[];
}) {
  return (
    <dl className="help-terms">
      {items.map(({ name, label, description }) => (
        <div key={name}>
          <dt>{label ?? name}</dt>
          <dd>{description}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Opens a web page in the browser and says so if that fails. */
export function ExternalLink({
  url,
  children,
}: {
  url: string;
  children: ReactNode;
}) {
  const [error, setError] = useState("");
  return (
    <span>
      <a
        href={url}
        className="help-link"
        onClick={(event) => {
          event.preventDefault();
          setError("");
          void openUrl(url).catch((cause) => {
            const detail = workbenchErrorMessage(cause);
            setError(
              `Couldn't open the link in your browser${detail ? `: ${detail}` : "."} You can copy the address from the link instead.`,
            );
          });
        }}
      >
        {children}
      </a>
      {error && (
        <span role="alert" className="help-link-error">
          {error}
        </span>
      )}
    </span>
  );
}
