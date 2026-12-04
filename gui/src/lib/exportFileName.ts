const RESERVED = /^(con|prn|aux|nul|com\d|lpt\d)$/i;

/**
 * A default file name for a save dialog, made from a title in any script.
 * Only characters that file systems reject are replaced; a title with no
 * letters or digits left falls back to `fallback`.
 */
export function exportFileName(title: string, fallback: string): string {
  const base = title
    .replace(/\s+/g, " ")
    // eslint-disable-next-line no-control-regex
    .replace(/[<>:"/\\|?*\u0000-\u001f]+/g, "-")
    .slice(0, 120)
    .replace(/^[\s.-]+|[\s.]+$/g, "");
  return /[\p{L}\p{N}]/u.test(base) && !RESERVED.test(base) ? base : fallback;
}
