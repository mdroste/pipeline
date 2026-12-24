import {
  notificationReducer,
  persistentNotification,
  type Notification as Toast,
} from "../lib/notificationState";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { stackDialog } from "../hooks/useModalDialog";
import { ABOVE_DIALOGS } from "../lib/isolate";
import { isWindows } from "../lib/platform";
import WindowControls from "./WindowControls";
import ReportIssueLink from "./ReportIssueLink";
import IconButton from "../ui/IconButton";
import { Icon } from "../ui/icons";
import { dialogCopy, warnGenericDialog } from "./dialogCopy";

interface ConfirmOptions {
  /**
   * A specific question, such as "Discard unsaved changes?". Always pass
   * one; without it the message's own question, or a generic one, is used.
   */
  title?: string;
  /**
   * The action the button takes, such as "Discard changes" or "Import".
   * Always pass one; never "OK" or "Continue" for a destructive action.
   */
  confirmLabel?: string;
  /** Label for the dismiss button when "Cancel" would be ambiguous. */
  cancelLabel?: string;
  /**
   * Red confirm button, only for an action that loses work or data. Cancel
   * keeps the initial focus either way.
   */
  destructive?: boolean;
  /** A report to read, not a choice: only the confirm button is offered. */
  acknowledgeOnly?: boolean;
}

interface PromptOptions extends ConfirmOptions {
  /** Visible label for the text field; the message stays as its description. */
  label?: string;
  defaultValue?: string;
  placeholder?: string;
  /** Hide the typed text, for values such as API tokens. */
  concealed?: boolean;
}

type DialogRequest =
  | (ConfirmOptions & {
      kind: "confirm";
      id: number;
      message: string;
      resolve: (value: boolean) => void;
    })
  | (PromptOptions & {
      kind: "prompt";
      id: number;
      message: string;
      resolve: (value: string | null) => void;
    });

const TOAST_DURATION = 6000;

let dialogHandler: ((request: DialogRequest) => void) | null = null;
let toastHandler: ((toast: Toast) => void) | null = null;
let nextToastId = 1;
let nextDialogId = 1;

export function confirmDialog(
  message: string,
  options: ConfirmOptions = {},
): Promise<boolean> {
  if (!dialogHandler) return Promise.resolve(false);
  warnGenericDialog({ ...options, kind: "confirm", message });
  return new Promise((resolve) =>
    dialogHandler?.({
      ...options,
      kind: "confirm",
      id: nextDialogId++,
      message,
      resolve,
    }),
  );
}

/**
 * In-app replacement for window.prompt, which returns null in the macOS
 * webview. Resolves to the entered text, or null when cancelled.
 */
export function promptDialog(
  message: string,
  options: PromptOptions = {},
): Promise<string | null> {
  if (!dialogHandler) return Promise.resolve(null);
  warnGenericDialog({ ...options, kind: "prompt", message });
  return new Promise((resolve) =>
    dialogHandler?.({
      ...options,
      kind: "prompt",
      id: nextDialogId++,
      message,
      resolve,
    }),
  );
}

export function notify(
  message: string,
  kind: Toast["kind"] = "error",
  action?: Toast["action"],
): void {
  toastHandler?.({ id: nextToastId++, message, kind, action });
}

/**
 * Confirmations, prompts and notifications for the whole app. They live at the
 * end of the document body, outside the app, because the dialog that raised one
 * may have made everything else in the window inert.
 */
export default function DialogService({
  children,
}: {
  children: React.ReactNode;
}) {
  // Requests wait in order so a second caller never strands the first one's
  // promise or replaces text the user is typing.
  const [queue, setQueue] = useState<DialogRequest[]>([]);
  const [notifications, dispatch] = useReducer(notificationReducer, {
    items: [],
    visible: [],
  });
  const toasts = notifications.visible.flatMap((id) =>
    notifications.items.filter((item) => item.id === id),
  );
  const dialogRef = useRef<HTMLDialogElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const priorFocus = useRef<HTMLElement | null>(null);
  const request = queue[0] ?? null;
  const copy = request ? dialogCopy(request) : null;
  const dismissToast = useCallback(
    (id: number) => dispatch({ type: "dismiss", id }),
    [],
  );
  const hideToast = useCallback(
    (id: number) => dispatch({ type: "hide", id }),
    [],
  );

  useEffect(() => {
    dialogHandler = (next) => setQueue((current) => [...current, next]);
    toastHandler = (toast) => {
      dispatch({ type: "add", toast });
    };
    return () => {
      dialogHandler = null;
      toastHandler = null;
    };
  }, []);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog || !request) return;
    if (!dialog.open) {
      priorFocus.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;
      dialog.showModal();
    }
    if (request.kind === "prompt") {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
    // A long message is read from its start, but focus goes to a control below
    // it. WebKit scrolls there in a task of its own, so this waits behind it.
    const timer = window.setTimeout(() => {
      dialog.scrollTop = 0;
    }, 0);
    return () => window.clearTimeout(timer);
  }, [request]);

  const asking = request !== null;
  useEffect(() => {
    if (asking && dialogRef.current) return stackDialog(dialogRef.current);
  }, [asking]);

  const finish = (accepted: boolean) => {
    const active = request;
    if (!active) return;
    const text = inputRef.current?.value ?? "";
    setQueue((current) => (current[0] === active ? current.slice(1) : current));
    if (active.kind === "confirm") active.resolve(accepted);
    else active.resolve(accepted ? text : null);
    // The next queued request reuses the open dialog.
    if (queue.length > 1) return;
    dialogRef.current?.close();
    window.setTimeout(() => priorFocus.current?.focus(), 0);
  };

  return (
    <>
      {children}
      {createPortal(
        <div {...{ [ABOVE_DIALOGS]: "" }}>
          <dialog
            ref={dialogRef}
            aria-labelledby="pipeline-confirm-title"
            aria-describedby={
              copy?.message ? "pipeline-confirm-description" : undefined
            }
            onCancel={(event) => {
              event.preventDefault();
              finish(false);
            }}
            className="ui-overlay-frame m-auto max-h-[calc(100dvh-2rem)] w-[min(30rem,calc(100%-2rem))] overflow-auto p-0"
          >
            {request && copy && (
              <form
                key={request.id}
                method="dialog"
                className="ui-overlay-body"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (request.kind === "prompt") finish(true);
                }}
              >
                <h2
                  id="pipeline-confirm-title"
                  className="break-words text-ui-title font-semibold"
                >
                  {copy.title}
                </h2>
                {copy.message && (
                  <p
                    id="pipeline-confirm-description"
                    className="mt-3 whitespace-pre-line break-words text-sm leading-6 text-ink-muted"
                  >
                    {copy.message}
                  </p>
                )}
                {request.kind === "prompt" && (
                  <label className="mt-4 block text-sm font-medium">
                    {request.label && <span>{request.label}</span>}
                    <input
                      ref={inputRef}
                      type={request.concealed ? "password" : "text"}
                      autoComplete={request.concealed ? "off" : undefined}
                      aria-label={request.label ? undefined : request.message}
                      defaultValue={request.defaultValue ?? ""}
                      placeholder={request.placeholder}
                      className="ui-input mt-1 w-full font-normal"
                    />
                  </label>
                )}
                <div className="ui-overlay-footer">
                  {!request.acknowledgeOnly && (
                    <button
                      autoFocus={request.kind === "confirm"}
                      type="button"
                      onClick={() => finish(false)}
                      className="ui-button"
                    >
                      {request.cancelLabel || "Cancel"}
                    </button>
                  )}
                  <button
                    autoFocus={request.acknowledgeOnly}
                    type={request.kind === "prompt" ? "submit" : "button"}
                    onClick={
                      request.kind === "confirm"
                        ? () => finish(true)
                        : undefined
                    }
                    className={`ui-button ${request.destructive ? "ui-button--danger" : "ui-button--primary"}`}
                  >
                    {copy.confirmLabel}
                  </button>
                </div>
              </form>
            )}
            {/* A native modal makes the page around it inert, the window's own
                buttons included, so it brings its own. They come last: the
                dialog focuses its first control. */}
            {isWindows && request && <WindowControls />}
          </dialog>
          {/* Two live regions that are always in the page, so a toast added to
              one is read even though its card and text mount together: errors
              interrupt, everything else waits its turn. */}
          <div className="pointer-events-none fixed right-4 top-10 z-ui-toast flex w-[min(24rem,calc(100%-2rem))] flex-col gap-2">
            {(["assertive", "polite"] as const).map((politeness) => (
              <div
                key={politeness}
                aria-live={politeness}
                className="flex flex-col gap-2 empty:hidden"
              >
                {toasts
                  .filter(
                    (toast) =>
                      (toast.kind === "error") === (politeness === "assertive"),
                  )
                  .map((toast) => (
                    <ToastCard
                      key={toast.id}
                      toast={toast}
                      onDismiss={dismissToast}
                      onExpire={hideToast}
                    />
                  ))}
              </div>
            ))}
          </div>
        </div>,
        document.body,
      )}
    </>
  );
}

/** Leaves on its own, but never while it is being read: the time starts over
 *  once the pointer and keyboard focus have left it. */
function ToastCard({
  toast,
  onDismiss,
  onExpire,
}: {
  toast: Toast;
  onDismiss: (id: number) => void;
  onExpire: (id: number) => void;
}) {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const held = hovered || focused;
  useEffect(() => {
    if (held || persistentNotification(toast)) return;
    const timer = window.setTimeout(() => onExpire(toast.id), TOAST_DURATION);
    return () => window.clearTimeout(timer);
  }, [held, onExpire, toast.id, toast.kind, toast.action]);

  return (
    <div
      role={toast.kind === "error" ? "alert" : "status"}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onFocus={() => setFocused(true)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget))
          setFocused(false);
      }}
      className={`ui-toast pointer-events-auto ${
        toast.kind === "error"
          ? "ui-toast--error"
          : toast.kind === "success"
            ? "ui-toast--success"
            : ""
      }`}
    >
      <div className="flex gap-3">
        <span className="min-w-0 flex-1 whitespace-pre-line break-words">
          {toast.message}
          {toast.kind === "error" && <ReportIssueLink />}
        </span>
        {toast.action && (
          <button
            type="button"
            className="pointer-events-auto underline"
            onClick={() => {
              // A click leaves focus here, which would hold the toast open.
              onDismiss(toast.id);
              toast.action?.run();
            }}
          >
            {toast.action.label}
          </button>
        )}
        <IconButton
          label="Dismiss notification"
          tooltip={null}
          size="sm"
          onClick={() => onDismiss(toast.id)}
        >
          <Icon name="close" className="h-4 w-4" />
        </IconButton>
      </div>
    </div>
  );
}
