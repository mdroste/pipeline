import {
  useId,
  useRef,
  useState,
  type InputHTMLAttributes,
  type RefObject,
} from "react";
import IconButton from "../../ui/IconButton";
import { comboAria, comboLabel } from "../app/shortcuts";
import { Icon } from "../../ui/icons";
import { Menu, MenuItem, MenuLabel, MenuSeparator } from "../../ui/Menu";

interface Props {
  /** A choice about the whole document, after the reader's own controls. */
  extra?: import("react").ReactNode;
  review?: import("react").ReactNode;
  loaded: boolean;
  page: number;
  count?: number;
  pageInput: InputHTMLAttributes<HTMLInputElement>;
  scale: string;
  sidebarOpen: boolean;
  onSidebar: () => void;
  onPage: (page: number) => void;
  onZoom: (direction: number) => void;
  onScale: (scale: string) => void;
  onRotate: () => void;
  finding: boolean;
  findButton: RefObject<HTMLButtonElement | null>;
  onFind: () => void;
  regionMode: boolean;
  onRegion?: () => void;
  onFallback?: () => void;
}

const scaleOptions = [
  ["page-width", "Fit width"],
  ["page-fit", "Fit page"],
  ["0.5", "50%"],
  ["0.75", "75%"],
  ["1", "100%"],
  ["1.25", "125%"],
  ["1.5", "150%"],
  ["2", "200%"],
] as const;

export default function PdfToolbar(props: Props) {
  const [menu, setMenu] = useState<"zoom" | "more" | null>(null);
  const zoomButton = useRef<HTMLButtonElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const id = useId();
  const scaleLabel =
    scaleOptions.find(([value]) => value === props.scale)?.[1] ??
    (Number(props.scale) > 0
      ? `${Math.round(Number(props.scale) * 100)}%`
      : "Auto");
  return (
    <div className="pdf-toolbar" role="group" aria-label="PDF controls">
      <IconButton
        label="Document sidebar"
        tooltip="Thumbnails and outline"
        aria-expanded={props.sidebarOpen}
        onClick={props.onSidebar}
      >
        <Icon name="sidebar" />
      </IconButton>
      <span className="pdf-toolbar-divider" />
      <div className="pdf-control-group">
        <IconButton
          label="Previous PDF page"
          disabled={!props.loaded || props.page <= 1}
          onClick={() => props.onPage(props.page - 1)}
        >
          <Icon name="chevron-left" />
        </IconButton>
        <label className="pdf-page-label">
          <span className="pdf-page-caption">Page</span>
          <input
            aria-label="PDF page number"
            className="pdf-page-input"
            disabled={!props.loaded}
            {...props.pageInput}
          />
        </label>
        <span className="pdf-page-count">of {props.count ?? "…"}</span>
        <IconButton
          label="Next PDF page"
          disabled={!props.loaded || props.page >= (props.count ?? 0)}
          onClick={() => props.onPage(props.page + 1)}
        >
          <Icon name="chevron-right" />
        </IconButton>
      </div>
      <span className="pdf-toolbar-divider pdf-zoom-step" />
      <div className="pdf-control-group pdf-zoom-controls">
        <IconButton
          className="pdf-zoom-step"
          label="Zoom out"
          disabled={!props.loaded}
          onClick={() => props.onZoom(-1)}
        >
          <Icon name="minus" />
        </IconButton>
        <button
          type="button"
          ref={zoomButton}
          className="pdf-zoom-trigger"
          aria-label={`Zoom: ${scaleLabel}`}
          aria-haspopup="menu"
          aria-expanded={menu === "zoom"}
          aria-controls={menu === "zoom" ? `${id}-zoom` : undefined}
          disabled={!props.loaded}
          onClick={() => setMenu(menu === "zoom" ? null : "zoom")}
        >
          {scaleLabel}
          <Icon name="chevron-down" className="h-3.5 w-3.5" />
        </button>
        <IconButton
          className="pdf-zoom-step"
          label="Zoom in"
          disabled={!props.loaded}
          onClick={() => props.onZoom(1)}
        >
          <Icon name="plus" />
        </IconButton>
      </div>
      <div className="pdf-control-group pdf-toolbar-actions">
        {props.review}
        <IconButton
          ref={props.findButton}
          label="Find text"
          tooltip={`Find text (${comboLabel(["mod", "F"])})`}
          aria-keyshortcuts={comboAria(["mod", "F"])}
          aria-expanded={props.finding}
          onClick={props.onFind}
        >
          <Icon name="search" />
        </IconButton>
        <IconButton
          ref={moreButton}
          label="More PDF tools"
          aria-haspopup="menu"
          aria-expanded={menu === "more"}
          aria-controls={menu === "more" ? `${id}-more` : undefined}
          onClick={() => setMenu(menu === "more" ? null : "more")}
        >
          <Icon name="more" />
        </IconButton>
      </div>
      <Menu
        id={`${id}-zoom`}
        open={menu === "zoom"}
        onClose={() => setMenu(null)}
        anchorRef={zoomButton}
        label="PDF zoom"
        width={200}
      >
        <MenuLabel>Page size</MenuLabel>
        {scaleOptions.map(([value, label], index) => (
          <span key={value}>
            {index === 2 && <MenuSeparator />}
            <MenuItem
              checked={props.scale === value}
              onSelect={() => props.onScale(value)}
            >
              {label}
            </MenuItem>
          </span>
        ))}
      </Menu>
      <Menu
        id={`${id}-more`}
        open={menu === "more"}
        onClose={() => setMenu(null)}
        anchorRef={moreButton}
        label="PDF tools"
        width={240}
      >
        <MenuLabel>Document tools</MenuLabel>
        <MenuItem disabled={!props.loaded} onSelect={props.onRotate}>
          Rotate clockwise
        </MenuItem>
        {props.onRegion && (
          <MenuItem
            disabled={!props.loaded}
            onSelect={props.onRegion}
            description={
              props.regionMode
                ? "Return to normal text selection"
                : "Drag over a figure, table, or passage"
            }
          >
            {props.regionMode ? "Select text" : "Select region"}
          </MenuItem>
        )}
        {props.onFallback && (
          <>
            <MenuSeparator />
            <MenuItem
              onSelect={props.onFallback}
              description="Use if the interactive view has trouble"
            >
              Page image fallback
            </MenuItem>
          </>
        )}
      </Menu>
      {props.extra && <div className="pdf-toolbar-extra">{props.extra}</div>}
    </div>
  );
}
