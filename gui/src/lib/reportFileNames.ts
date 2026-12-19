// The file names Pipeline suggests when saving a report, so every export of
// one review sorts together in Finder: "<reviewed file> review.pdf",
// "<reviewed file> review.md", "<reviewed file> findings.md". The Word, HTML
// and manuscript-copy exports follow the same scheme in the backend
// (commands/export/formats.rs), and "Pipeline" stands in when the reviewed
// file is unknown.

/** The reviewed file's name without its folder or extension, safe to save. */
export function documentStem(path?: string | null): string {
  const name = (path ?? "").trim().split(/[\\/]/).filter(Boolean).pop() ?? "";
  // As Rust's file_stem: "draft.docx" is "draft", ".notes" stays ".notes".
  const stem = name.replace(/(?<=.)\.[^.]*$/, "");
  const clean = Array.from(stem)
    .filter(
      (character) =>
        !/\p{Cc}/u.test(character) && !'/\\:*?"<>|'.includes(character),
    )
    .slice(0, 80)
    .join("")
    .trim();
  return clean || "Pipeline";
}

/** A suggested name such as "draft review.md" or "draft findings.md". */
export function reportFileName(
  documentPath: string | null | undefined,
  kind: "review" | "findings",
  extension: string,
): string {
  return `${documentStem(documentPath)} ${kind}.${extension}`;
}
