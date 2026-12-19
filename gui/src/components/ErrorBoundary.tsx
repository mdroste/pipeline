import { Component, Fragment, ReactNode, useEffect, useState } from "react";
import ReportIssueLink from "./ReportIssueLink";
import WindowControls from "./WindowControls";
import { isWindows } from "../lib/platform";
import { copyToClipboard } from "../lib/clipboard";
import Button from "../ui/Button";

interface Props {
  children: ReactNode;
  /** Fill the enclosing pane instead of the window (boundaries inside the shell). */
  nested?: boolean;
  /** Allows focused tests to turn off the stack, shown only in development builds. */
  showTechnicalDetails?: boolean;
  /**
   * A way out, for content that keeps failing. It receives the boundary's
   * reset, for a caller that changes what the boundary renders.
   */
  onBack?: (reset: () => void) => void;
  backLabel?: string;
  /** Called once for each error the boundary catches. */
  onError?: (error: Error) => void;
  /** Called before Retry remounts the content. */
  onRetry?: () => void;
  /** A change while the error shows (a new destination) remounts the content. */
  resetOn?: unknown;
}

interface State {
  error: Error | null;
  resetKey: number;
  resetOn?: unknown;
}

function publicErrorMessage(error: Error): string {
  const firstLine = error.message.split(/\r?\n/, 1)[0].trim();
  if (!firstLine) return "An unexpected interface error occurred.";
  return firstLine.length > 300 ? `${firstLine.slice(0, 297)}…` : firstLine;
}

/**
 * The message, and in development builds the stack, behind a disclosure, with
 * a copy for a bug report. Release builds never show the stack, which can
 * name private files.
 */
function ErrorDetails({ message, stack }: { message: string; stack?: string }) {
  const [copied, setCopied] = useState<boolean | null>(null);
  useEffect(() => {
    if (copied === null) return;
    const timer = window.setTimeout(() => setCopied(null), 2000);
    return () => window.clearTimeout(timer);
  }, [copied]);
  const details = stack ? `${message}\n\n${stack}` : message;
  return (
    <details className="mt-4">
      <summary className="cursor-pointer text-ui-label font-medium text-ink-muted">
        Details
      </summary>
      <div className="mt-2 max-h-64 overflow-auto rounded-ui-md border border-line bg-surface p-3 font-mono text-ui-meta text-ink-muted">
        <p className="break-words">{message}</p>
        {stack && <pre className="mt-2 whitespace-pre-wrap">{stack}</pre>}
      </div>
      <Button
        size="sm"
        className="mt-2"
        onClick={() => void copyToClipboard(details).then(setCopied)}
      >
        {copied === null ? "Copy details" : copied ? "Copied" : "Couldn’t copy"}
      </Button>
    </details>
  );
}

export default class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null, resetKey: 0, resetOn: this.props.resetOn };

  static getDerivedStateFromError(error: Error): Partial<State> {
    return { error };
  }

  static getDerivedStateFromProps(
    props: Props,
    state: State,
  ): Partial<State> | null {
    if (Object.is(props.resetOn, state.resetOn)) return null;
    return state.error
      ? { resetOn: props.resetOn, error: null, resetKey: state.resetKey + 1 }
      : { resetOn: props.resetOn };
  }

  componentDidCatch(error: Error) {
    this.props.onError?.(error);
  }

  private reset = () =>
    this.setState((prev) => ({ error: null, resetKey: prev.resetKey + 1 }));

  render() {
    if (this.state.error) {
      const showTechnicalDetails =
        import.meta.env.DEV && this.props.showTechnicalDetails !== false;
      return (
        <div
          className={`${this.props.nested ? "h-full min-h-0 overflow-auto" : "h-screen"} flex bg-sunken p-8`}
        >
          {/* This screen replaces the app, and Windows has no native title bar
              to fall back on: keep the window movable and closable. */}
          {isWindows && !this.props.nested && (
            <>
              <div
                data-tauri-drag-region
                className="fixed inset-x-0 top-0 h-8"
              />
              <WindowControls />
            </>
          )}
          {/* Auto margins center the message without clipping a tall one. */}
          <div role="alert" className="m-auto w-full max-w-md">
            <h1 className="text-ui-title font-semibold text-ink">
              This view stopped working
            </h1>
            <p className="mt-2 text-ui-body text-ink-muted">
              Pipeline couldn’t display this view. Choose Retry to load it
              again. If it keeps happening, restart Pipeline.
              <ReportIssueLink />
            </p>
            <ErrorDetails
              message={publicErrorMessage(this.state.error)}
              stack={showTechnicalDetails ? this.state.error.stack : undefined}
            />
            <div className="mt-5 flex flex-wrap gap-2">
              <Button
                variant="primary"
                onClick={() => {
                  this.props.onRetry?.();
                  this.reset();
                }}
              >
                Retry
              </Button>
              {this.props.onBack ? (
                <Button onClick={() => this.props.onBack?.(this.reset)}>
                  {this.props.backLabel ?? "Back"}
                </Button>
              ) : (
                !this.props.nested && (
                  <Button onClick={() => window.location.reload()}>
                    Reload Pipeline
                  </Button>
                )
              )}
            </div>
          </div>
        </div>
      );
    }

    // The key remounts children on retry, clearing corrupted state. A Fragment
    // adds no layout box, so children keep their parent's height chain.
    return <Fragment key={this.state.resetKey}>{this.props.children}</Fragment>;
  }
}
