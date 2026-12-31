import { useId, useState, type ReactNode } from "react";
import { openExternal } from "../lib/externalLinks";
import { Icon } from "./icons";

const looks = {
  text: "underline underline-offset-2 hover:text-ink",
  link: "ui-button ui-button--link",
  button: "ui-button",
  quiet: "ui-button ui-button--quiet",
};

/**
 * The one link to a web page. It opens in the researcher's browser, tells
 * screen readers so, and carries the external icon. If the browser doesn't
 * open, it shows the address, so a caller needs no error of its own. "text"
 * sits in a sentence; the others match a Button beside them.
 */
export default function ExternalLink({
  url,
  look = "text",
  size = "md",
  className = "",
  children,
}: {
  url: string;
  look?: keyof typeof looks;
  /** For the button looks. */
  size?: "sm" | "md";
  className?: string;
  children: ReactNode;
}) {
  const [failed, setFailed] = useState(false);
  const noteId = useId();
  return (
    <span
      className={`ui-external ${
        look === "text" ? "" : "inline-flex flex-col items-start"
      }`}
    >
      <a
        href={url}
        aria-describedby={noteId}
        className={`${looks[look]} ${
          look !== "text" && size === "sm" ? "ui-button--sm" : ""
        } ${className}`}
        onClick={(event) => {
          event.preventDefault();
          setFailed(false);
          void openExternal(url).then((failure) => setFailed(failure !== null));
        }}
      >
        {children}
        <Icon name="external" keepSize className="ui-external-icon" />
      </a>
      <span id={noteId} hidden>
        Opens in your browser
      </span>
      {failed && (
        <span role="alert" className="ui-field-error block">
          Couldn’t open your browser. Go to{" "}
          <span className="break-all">
            {url.replace(/^https?:\/\//, "").replace(/\/$/, "")}
          </span>
          .
        </span>
      )}
    </span>
  );
}
