import { notify } from "../components/DialogService";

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

/** Copy text and say so in a notification: "Copied path." or the failure. */
export async function copyText(text: string, what: string): Promise<boolean> {
  const copied = await copyToClipboard(text);
  notify(
    copied ? `Copied ${what}.` : CLIPBOARD_FAILED,
    copied ? "success" : "error",
  );
  return copied;
}

/**
 * Copy a loaded image as PNG, the one image type every clipboard takes. The
 * promise inside the ClipboardItem keeps the click's permission in WebKit.
 */
export async function copyImage(image: HTMLImageElement): Promise<boolean> {
  if (typeof ClipboardItem === "undefined" || !navigator.clipboard?.write)
    return false;
  const png = new Promise<Blob>((resolve, reject) => {
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const context = canvas.getContext("2d");
    if (!context || !canvas.width || !canvas.height)
      return reject(new Error("The image has no size to copy"));
    context.drawImage(image, 0, 0);
    canvas.toBlob(
      (blob) => (blob ? resolve(blob) : reject(new Error("No image data"))),
      "image/png",
    );
  });
  try {
    await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
    return true;
  } catch {
    return false;
  }
}
