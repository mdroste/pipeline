// Audio and video, seeking through range requests.
import { useState } from "react";
import Button from "../../../ui/Button";
import Notice from "../../../ui/Notice";

interface Props {
  src: string;
  title: string;
  video: boolean;
}

export default function MediaViewer(props: Props) {
  return <MediaPlayer key={`${props.video}:${props.src}`} {...props} />;
}

function MediaPlayer({ src, title, video }: Props) {
  const [failed, setFailed] = useState(false);
  if (failed)
    return (
      <Notice
        tone="error"
        role="alert"
        className="file-pane-notice"
        action={
          <Button size="sm" onClick={() => setFailed(false)}>
            Retry
          </Button>
        }
      >
        Couldn't play this file here. Open it externally or retry.
      </Notice>
    );
  return (
    <div className="file-media">
      {video ? (
        <video
          controls
          preload="metadata"
          src={src}
          aria-label={title}
          onError={() => setFailed(true)}
        />
      ) : (
        <audio
          controls
          preload="metadata"
          src={src}
          aria-label={title}
          onError={() => setFailed(true)}
        />
      )}
    </div>
  );
}
