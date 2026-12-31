// Building blocks for Help topics. A control is named exactly as the app shows
// it, and a place in the app is a link that goes there.
import { createContext, useContext, type ReactNode } from "react";
import type { HelpSection } from "../../lib/router";
import type { AppPage } from "../NavRail";
import type { GetStartedView } from "../../lib/getStarted";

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
