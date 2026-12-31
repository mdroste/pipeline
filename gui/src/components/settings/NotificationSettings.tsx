import { useState } from "react";
import { usePreferenceEditor } from "./PreferenceSettings";
import { SectionHeader, Toggle } from "./controls";
import { SaveFeedback } from "./SaveState";
import {
  deliverNotice,
  playNotificationSound,
  requestDesktopNotifications,
} from "../../lib/appNotifications";
import Button from "../../ui/Button";

/** Settings → Notifications: what to notify about, then how. */
export default function NotificationSettings() {
  const { preferences: p, update, feedback } = usePreferenceEditor();
  const [permissionError, setPermissionError] = useState("");
  const [busy, setBusy] = useState(false);
  const preferenceToggle = (
    key:
      | "notifyCompletion"
      | "notifyFailure"
      | "notifyAttention"
      | "suppressFocused",
    label: string,
    description?: string,
  ) => (
    <Toggle
      id={key}
      label={label}
      description={description}
      checked={p[key]}
      onChange={(value) => update(key, value)}
    >
      {feedback.key === key && <SaveFeedback {...feedback} />}
    </Toggle>
  );
  return (
    <>
      <SectionHeader
        title="Notify me about"
        description="Applies to conversations, reviews, and automations while Pipeline is running."
      />
      {preferenceToggle("notifyCompletion", "Work completed")}
      {preferenceToggle("notifyFailure", "Failures")}
      {preferenceToggle(
        "notifyAttention",
        "Needs you",
        "An approval, your input, or a research check is waiting for you.",
      )}
      <div className="mt-5">
        <SectionHeader title="How" />
      </div>
      {preferenceToggle(
        "suppressFocused",
        "Quiet while I’m using Pipeline",
        "No notifications or sounds while Pipeline is the active window.",
      )}
      <Toggle
        id="notification-sound"
        label="Play a sound"
        checked={p.notificationSound}
        onChange={(value) => {
          update("notificationSound", value);
          if (value) void playNotificationSound().catch(() => {});
        }}
      >
        {feedback.key === "notificationSound" && <SaveFeedback {...feedback} />}
      </Toggle>
      <Toggle
        id="desktop-notifications"
        label="Desktop notifications"
        checked={p.desktopNotifications}
        onChange={async (value) => {
          if (busy) return;
          setPermissionError("");
          if (!value) {
            update("desktopNotifications", false);
            return;
          }
          setBusy(true);
          try {
            if (await requestDesktopNotifications())
              update("desktopNotifications", true);
            else
              setPermissionError(
                "Notifications are blocked by your system. Allow Pipeline notifications in system settings, then try again.",
              );
          } catch {
            setPermissionError("Couldn’t turn on desktop notifications.");
          } finally {
            setBusy(false);
          }
        }}
      >
        {busy && (
          <p role="status" className="ui-muted">
            Waiting for notification permission…
          </p>
        )}
        <SaveFeedback
          error={
            permissionError ||
            (feedback.key === "desktopNotifications"
              ? feedback.error
              : undefined)
          }
          saved={feedback.key === "desktopNotifications" && feedback.saved}
        />
      </Toggle>
      <Button
        className="mt-4"
        onClick={() =>
          void deliverNotice({
            id: "preview",
            kind: "completion",
            title: "Test notification",
            body: "Notifications are working.",
          })
        }
      >
        Test completion notification
      </Button>
    </>
  );
}
