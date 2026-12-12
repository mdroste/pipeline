import { preloadable } from "../lib/preloadable";

const load = () => import("./WorkspaceTranscriptMessage");
const saved = preloadable(load);
const live = preloadable(async () => ({
  default: (await load()).TranscriptMarkdown,
}));
const menu = preloadable(async () => ({
  default: (await load()).MessageMenuItems,
}));
export const MessageMenuItems = menu.Component;
export const TranscriptMessage = saved.Component;
export const TranscriptMarkdown = live.Component;

export async function preloadTranscript() {
  await Promise.all([saved.preload(), live.preload(), menu.preload()]);
}
