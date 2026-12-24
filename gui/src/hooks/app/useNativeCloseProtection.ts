// The window's close button, Quit in the menu or the tray, and the keyboard all
// end here. Closing that only hides the window asks nothing. Quitting asks once,
// about unsaved changes and running work. Quit in the macOS Dock, logging out,
// and shutting down end Pipeline without coming here.

import { useEffect, useRef, useState } from "react";
import { appClient } from "../../lib/appClient";
import { listenNative } from "../../lib/nativeEvents";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { confirmDialog, notify } from "../../components/DialogService";
import { appEvents } from "../../lib/appEvents";
import { flushDrafts } from "../../lib/flushDrafts";
import {
  answerWithin,
  confirmQuit,
  type KnownWork,
} from "../../lib/updateRestart";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** Rust reads the setting once the automations store is open, which can take
 *  seconds just after launch. */
const CLOSE_HIDES_LIMIT_MS = 8000;

/** Keep the text open in editors for the next launch, if there is room. */
function keepDrafts(): boolean {
  try {
    flushDrafts();
    return true;
  } catch (error) {
    console.warn("Unable to keep the open drafts:", error);
    return false;
  }
}

export function useNativeCloseProtection(currentWork: () => KnownWork) {
  const [closeProtectionUnavailable, setCloseProtectionUnavailable] =
    useState(false);
  const work = useRef(currentWork);
  work.current = currentWork;
  useEffect(() => {
    let disposed = false;
    let pending = false;
    const id = `${Date.now()}-${Math.random()}`;
    const unlisten: (() => void)[] = [];
    const requestClose = async (from: "window" | "quit" | "key") => {
      if (disposed || pending) return;
      pending = true;
      try {
        const hides =
          from === "quit"
            ? false
            : await answerWithin(appClient.closeHides(), CLOSE_HIDES_LIMIT_MS);
        if (disposed) return;
        if (hides) {
          await appClient.completeClose({ action: "hide" });
          return;
        }
        const known = work.current();
        // Drafts that can't be kept are unsaved changes, so the one question
        // covers them and its answer is final.
        const ending = {
          ...known,
          unsavedChanges: !keepDrafts() || known.unsavedChanges,
        };
        if (
          !(await confirmQuit(ending, confirmDialog, {
            unsure: hides === null,
            always: from === "key",
          }))
        )
          return;
        // Text typed during the checks, when there was nothing to ask.
        if (
          !keepDrafts() &&
          !ending.unsavedChanges &&
          !(await confirmQuit(
            { ...ending, unsavedChanges: true },
            confirmDialog,
          ))
        )
          return;
        if (!disposed) await appClient.completeClose({ action: "quit" });
      } catch (error) {
        if (!disposed)
          notify(`Could not close Pipeline: ${workbenchErrorMessage(error)}`);
      } finally {
        pending = false;
      }
    };
    const register = async () => {
      const keep = (stop: () => void) => {
        if (disposed) stop();
        else unlisten.push(stop);
      };
      try {
        keep(
          await getCurrentWindow().onCloseRequested((event) => {
            // Tauri's JS API otherwise destroys the window after this callback,
            // even when a native close handler has prevented closing.
            event.preventDefault();
            return requestClose("window");
          }),
        );
        if (disposed) return;
        keep(
          await listenNative("app:quit-requested", () => {
            // Before anything else: Rust lets the next Quit through when the
            // page never answers one.
            void appClient.acknowledgeQuit().catch(console.warn);
            return requestClose("quit");
          }),
        );
        if (disposed) return;
        await appClient.setCloseGuard({ id, active: true });
        if (disposed) await appClient.setCloseGuard({ id, active: false });
      } catch (error) {
        console.warn("Unable to register close protection:", error);
        if (!disposed) setCloseProtectionUnavailable(true);
      }
    };
    unlisten.push(appEvents.on("close-window", () => void requestClose("key")));
    void register();
    return () => {
      disposed = true;
      unlisten.forEach((stop) => stop());
      void appClient.setCloseGuard({ id, active: false }).catch(console.warn);
    };
  }, []);

  return { closeProtectionUnavailable, setCloseProtectionUnavailable };
}
