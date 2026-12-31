/** Shown when the message box is given a picture it can't take. */
export const PICTURE_PASTED =
  "Pictures can’t be pasted here. Save the picture as a file, then use Files from this computer or drop it on the conversation.";

/** A copied picture, such as a screenshot. Copied text often carries a picture
 * of itself, so anything with text is an ordinary paste. */
export const holdsOnlyPicture = (data: DataTransfer | null) =>
  Boolean(
    data &&
    [...data.files].some((file) => file.type.startsWith("image/")) &&
    !data.getData("text/plain"),
  );
