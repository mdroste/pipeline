// Opens a web address in the system browser. Every site decides for itself what
// to show when that fails, so a failure comes back as a value.
import { open } from "@tauri-apps/plugin-shell";

/** Never rejects: null when the address opened, or what was thrown when it did
 *  not. */
export async function openExternal(
  url: string,
): Promise<{ cause: unknown } | null> {
  try {
    await open(url);
    return null;
  } catch (cause) {
    return { cause };
  }
}
