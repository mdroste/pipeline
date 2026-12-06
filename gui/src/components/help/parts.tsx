// Building blocks for the Help page. Each one names a control exactly as the
// app shows it, so the text and the interface can be read side by side.
import {
  createContext,
  Fragment,
  useContext,
  useState,
  type ReactNode,
} from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import { Icon, type IconName } from "../../ui/icons";
import { isMac } from "../../lib/platform";
import type { AppPage } from "../NavRail";
import type { GetStartedView } from "../../lib/getStarted";

export interface HelpActions {
  /** Opens an app page; links are hidden without it. */
  go?: (page: AppPage) => void;
  /** Opens a Settings section, scrolled to one control. */
  goSettings?: (section: string, targetId?: string) => void;
  /** Opens the PaddleOCR-VL install card in Settings. */
  openPdfSettings?: () => void;
  /** Opens the Get started guide or one of the sample walkthroughs. */
  startTour: (view: GetStartedView) => void;
  /** Moves to another Help topic. */
  showTopic: (id: string) => void;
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
  return <strong className="help-ui">{children}</strong>;
}

/** A route through the interface, such as Settings › Models. */
export function Path({ items }: { items: string[] }) {
  return (
    <span className="help-path">
      {items.map((item, index) => (
        <Fragment key={item}>
          {index > 0 && (
            <span aria-hidden="true" className="help-path-sep">
              ›
            </span>
          )}
          <strong className="help-ui">{item}</strong>
        </Fragment>
      ))}
    </span>
  );
}

export function Code({ children }: { children: ReactNode }) {
  return <code className="help-code">{children}</code>;
}

export const MOD = isMac ? "⌘" : "Ctrl";

/** Keys pressed together, drawn as key caps. */
export function Keys({ keys }: { keys: string[] }) {
  return (
    <span className="help-keys">
      {keys.map((key) => (
        <kbd key={key} className="help-kbd">
          {key}
        </kbd>
      ))}
    </span>
  );
}

/** Numbered steps joined by a thin line. */
export function Steps({
  items,
}: {
  items: { title: string; body: ReactNode }[];
}) {
  return (
    <ol className="help-steps">
      {items.map((item) => (
        <li key={item.title}>
          <p className="help-step-title">{item.title}</p>
          <div className="help-step-body">{item.body}</div>
        </li>
      ))}
    </ol>
  );
}

/** Short points, each led by a few bold words. */
export function Points({
  items,
}: {
  items: { lead: string; body: ReactNode }[];
}) {
  return (
    <ul className="help-points">
      {items.map((item) => (
        <li key={item.lead}>
          <Icon name="check" className="help-point-mark" />
          <p>
            <strong className="help-point-lead">{item.lead}</strong> {item.body}
          </p>
        </li>
      ))}
    </ul>
  );
}

/** Side-by-side choices, such as the ways to connect a model. */
export function Options({
  columns = 2,
  children,
}: {
  columns?: 2 | 3;
  children: ReactNode;
}) {
  return (
    <div className={`help-options help-options--${columns}`}>{children}</div>
  );
}

export function Option({
  title,
  tag,
  children,
  action,
}: {
  title: string;
  tag?: string;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="help-option">
      <div className="help-option-head">
        <p className="help-option-title">{title}</p>
        {tag && <span className="help-tag">{tag}</span>}
      </div>
      <div className="help-option-body">{children}</div>
      {action && <div className="help-option-action">{action}</div>}
    </div>
  );
}

export function Terms({
  items,
}: {
  items: { name: string; description: ReactNode }[];
}) {
  return (
    <dl className="help-terms">
      {items.map(({ name, description }) => (
        <div key={name} className="help-term">
          <dt>{name}</dt>
          <dd>{description}</dd>
        </div>
      ))}
    </dl>
  );
}

export function Subhead({ children }: { children: ReactNode }) {
  return <h4 className="help-subhead">{children}</h4>;
}

/** A quiet panel for the one thing worth doing next. */
export function Note({
  icon = "info",
  children,
  action,
}: {
  icon?: IconName;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="help-note">
      <Icon name={icon} className="help-note-icon" />
      <div className="help-note-body">{children}</div>
      {action && <div className="help-note-action">{action}</div>}
    </div>
  );
}

/** Opens the page the text describes. Renders nothing without a handler. */
export function Go({
  label,
  onClick,
}: {
  label: string;
  onClick?: () => void;
}) {
  if (!onClick) return null;
  return (
    <button type="button" className="help-go" onClick={onClick}>
      {label}
      <Icon name="arrow" className="help-go-arrow" />
    </button>
  );
}

export function GoRow({ children }: { children: ReactNode }) {
  return <div className="help-go-row">{children}</div>;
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
    <span className="help-external">
      <a
        href={url}
        className="help-link"
        onClick={(event) => {
          event.preventDefault();
          setError("");
          void openUrl(url).catch((cause) => {
            const detail =
              cause instanceof Error ? cause.message : String(cause);
            setError(
              `Pipeline could not open the link in your browser${detail ? `: ${detail}` : "."} You can copy the address from the link instead.`,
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
