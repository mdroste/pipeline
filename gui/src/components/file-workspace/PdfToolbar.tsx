// The PDF reader's controls: thumbnails, page, zoom, comments and find, with
// the rest under ⋯. In Files they sit in the pane's toolbar (PaneTools).
import type { InputHTMLAttributes, ReactNode, RefObject } from "react";
import { IconButton, MenuItem, MenuLabel, TextField } from "../../ui";
import { comboAria, comboLabel } from "../app/shortcuts";
import { Icon } from "../../ui/icons";
import { useViewerControlSize, VIEWER_INPUT, ViewerToolbar } from "./PaneTools";
import ZoomControls from "./ZoomControls";

interface Props {
  /** A choice about the whole document, after the reader's own controls. */
  extra?: ReactNode;
  review?: ReactNode;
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

/** pdf.js's names for its zooms, by what the menu calls them. */
const FITS = [
  ["page-width", "Fit width"],
  ["page-fit", "Fit page"],
] as const;
const PERCENTS = [
  ["0.5", "50%"],
  ["0.75", "75%"],
  ["1", "100%"],
  ["1.25", "125%"],
  ["1.5", "150%"],
  ["2", "200%"],
] as const;

export default function PdfToolbar(props: Props) {
  const size = useViewerControlSize();
  const scaleLabel =
    [...FITS, ...PERCENTS].find(([value]) => value === props.scale)?.[1] ??
    (Number(props.scale) > 0
      ? `${Math.round(Number(props.scale) * 100)}%`
      : "Auto");
  const sizes = (options: readonly (readonly [string, string])[]) =>
    options.map(([value, label]) => ({
      label,
      chosen: props.scale === value,
      choose: () => props.onScale(value),
    }));
  return (
    <ViewerToolbar
      label="PDF controls"
      menu={[
        <MenuLabel>PDF</MenuLabel>,
        <MenuItem disabled={!props.loaded} onSelect={props.onRotate}>
          Rotate clockwise
        </MenuItem>,
        props.onRegion && (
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
        ),
        props.onFallback && (
          <MenuItem onSelect={props.onFallback}>Show pages as images</MenuItem>
        ),
      ]}
    >
      <IconButton
        size={size}
        label="Thumbnails and outline"
        aria-expanded={props.sidebarOpen}
        onClick={props.onSidebar}
      >
        <Icon name="sidebar" />
      </IconButton>
      <div className="pdf-page-controls">
        <IconButton
          size={size}
          label="Previous PDF page"
          disabled={!props.loaded || props.page <= 1}
          onClick={() => props.onPage(props.page - 1)}
        >
          <Icon name="chevron-left" />
        </IconButton>
        <TextField
          label="Page"
          aria-label="PDF page number"
          className="pdf-page-field"
          inputClassName={VIEWER_INPUT[size]}
          disabled={!props.loaded}
          {...props.pageInput}
        />
        <span className="pdf-page-count">of {props.count ?? "…"}</span>
        <IconButton
          size={size}
          label="Next PDF page"
          disabled={!props.loaded || props.page >= (props.count ?? 0)}
          onClick={() => props.onPage(props.page + 1)}
        >
          <Icon name="chevron-right" />
        </IconButton>
      </div>
      <ZoomControls
        zoom={scaleLabel}
        menuLabel="PDF zoom"
        heading="Page size"
        sizes={[sizes(FITS), sizes(PERCENTS)]}
        onStep={props.onZoom}
        disabled={!props.loaded}
      />
      <div className="pdf-toolbar-actions">
        {props.review}
        <IconButton
          ref={props.findButton}
          size={size}
          label="Find"
          tooltip={`Find (${comboLabel(["mod", "F"])})`}
          aria-keyshortcuts={comboAria(["mod", "F"])}
          aria-expanded={props.finding}
          onClick={props.onFind}
        >
          <Icon name="search" />
        </IconButton>
      </div>
      {props.extra}
    </ViewerToolbar>
  );
}
