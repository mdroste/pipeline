/**
 * Copy text, falling back to a hidden textarea in webviews without async
 * clipboard access. Resolves false when neither way works.
 */
export async function copyToClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    let copied = false;
    try {
      copied = document.execCommand("copy");
    } catch {
      copied = false;
    }
    document.body.removeChild(ta);
    return copied;
  }
}

export const CLIPBOARD_FAILED =
  "Clipboard access failed. Select the text and copy it manually.";
