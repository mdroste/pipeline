/** One channel per utterance. A cancelled operation may still have events
 * queued in the webview, including a final transcription. */
import { Channel, invoke } from "@tauri-apps/api/core";

export interface VoiceEvent {
  kind: "listening" | "partial" | "final" | "spoken" | "error" | "cancelled";
  text: string;
}

export function startVoice(
  text: string | null,
  receive: (event: VoiceEvent) => void,
) {
  let live = true;
  const events = new Channel<VoiceEvent>((event) => {
    if (!live) return;
    live = event.kind === "listening" || event.kind === "partial";
    receive(event);
  });
  // Wait for the start command to register its channel before sending Stop,
  // even if the researcher closes voice chat during permission setup.
  const started = invoke<void>("workbench_voice_start", { text, events });
  void started.catch(() => {
    if (live)
      receive({
        kind: "error",
        text: "Could not start voice chat. Try again.",
      });
    live = false;
  });
  return () => {
    if (!live) return;
    live = false;
    void started
      .then(() => invoke("workbench_voice_stop", { id: events.id }))
      .catch(() => {});
  };
}
