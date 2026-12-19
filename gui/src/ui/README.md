# Interface primitives

This folder holds Pipeline's shared interface pieces and the stylesheets they
draw on. Every page and pane builds from them, so a feature never draws its
own button, dialog, loading state or focus ring. Each component's header
comment states its rules; this page says which one to reach for.
`scripts/check-ui-contracts.mjs` (`npm run check:ui` in `gui/`) counts code
that bypasses them, and each count may only fall.

## Which piece to use

| Need | Use | Not |
| --- | --- | --- |
| An action | `Button` (default, primary, danger, quiet, link; `size="sm"`) | a `<button>` styled with utilities |
| An action shown as an icon | `IconButton`, with a `label` that is also its tooltip | an icon in a bare button, or `title` |
| An explanation on hover and keyboard focus | `Tooltip`, or the `tooltip` prop of `Button`, `IconButton` and `Select` | `title` (keep it only for the full text of a truncated row) |
| One choice from a list | `Select` | a native `<select>`, except inside virtualized tables |
| One choice from two to four short options | `SegmentedControl` | a row of toggled buttons |
| On or off | `Switch` | a checkbox for a setting |
| A labelled checkbox or radio | `Checkbox`, `Radio` | a hand-built label and input |
| A labelled text field | `TextField` (label, help, error, `aria-describedby`) | an input with its own border |
| A modal | `Dialog`; a side panel over a pane is `Sheet` | `fixed inset-0` overlays |
| A menu of actions | `Menu` in a `Popover`; right-click menus use `ContextMenu` | a hand-positioned list |
| A tab row | `Tabs` | `role="tablist"` by hand |
| A pane's title or toolbar | `PaneHeader`, `PaneToolbar` | a local header bar |
| A page title | `PageHeader` in a `.ui-page` container (`compact` for pane workspaces) | a local title size |
| A message in a view | `Notice` (info, warning, error); a bar above the page is `Banner` | a colored box |
| A short label or count | `Tag` (neutral by default; ok is the only green) | a hand-built pill |
| A status | `Badge` or `WorkStatus`, always with words or an accessible name | a colored dot alone |
| Loading | `Spinner` with a specific label for a pane, `Skeleton` for rows | "Loading…" text or `animate-spin` |
| Nothing to show | `EmptyState` (`compact` in sidebars) | a hand-built empty message |
| A section that starts closed | `Fold` | a local disclosure |

Loading indicators wait 300 ms before they fade in (`delay`, 0 shows at
once), so reads that finish sooner never flash. They are in the page, and
announced, from the first frame.

Toasts come from `notify()` in `components/DialogService.tsx`, and
confirmations from `confirmDialog()` there, with a specific title and button.

## Tokens

The tokens live in `App.css` (`:root` and `.dark`), with palette overrides in
`color-themes.css`. Tailwind reads them through `gui/tailwind.config.js`, so
the same scale is available as utilities.

- Color by role: `--ui-surface`, `--ui-raised`, `--ui-sunken`, `--ui-ground`
  (a page behind its panes), `--ui-border`, `--ui-border-strong` (dividers),
  `--ui-control-border` (text fields and selects, 3:1), `--ui-text`,
  `--ui-muted`, `--ui-hover`, `--ui-active`, `--ui-action` and
  `--ui-on-action` (the primary button), `--ui-selection*`, `--ui-focus`, and
  the status pairs `--ui-danger`, `--ui-warning`, `--ui-success`,
  `--ui-running`, each with a `-soft` fill. Utilities: `bg-surface`,
  `bg-sunken`, `bg-ground`, `bg-hover`, `border-line`, `border-line-strong`,
  `border-line-control`, `text-ink`, `text-ink-muted`, and so on.
- `--ui-accent` is the running and data-visualization hue only, never a
  selection, a button or decoration. Green (`--ui-success`) marks a finished
  or healthy state only, never data, decoration, buttons or selection.
- `--ui-page-*` are older names for the role tokens and still work; new rules
  use the role names.
- Type: `--ui-text-meta` (12px), `-label` (13), `-body` (14), `-title` (16),
  `-display` (20), `-page` (24), four line heights and three weights.
- Spacing: `--ui-space-0-5` to `--ui-space-12`, named like Tailwind's steps
  (`--ui-space-1-5` is `p-1.5`, 6px).
- Radius: `--ui-radius-xs` (4px), `-sm` (6), `-md` (10), `-lg` (16), `-full`.
- Elevation: `--ui-shadow-1` for resting cards, `-2` for menus, popovers and
  toasts, `-3` for dialogs and sheets (`shadow-ui-1` to `shadow-ui-3`).
- Stacking: `--ui-z-raised`, `-sticky`, `-pane-overlay`, `-dialog`,
  `-popover`, `-toast`, `-tooltip`, `-window` (`z-ui-dialog` and so on).
  Menus and tooltips sit above dialogs so they work inside them.
- Controls: `--ui-control-height` (36px, 32px when compact) and
  `--ui-control-height-sm` (30px). Buttons, fields, selects and icon buttons
  all use them. Icons come in three sizes (`Icon size="sm" | "md" | "lg"`:
  14, 16 and 18px).

## Stylesheets

- `foundations.css`: the component classes behind the primitives
  (`.ui-button`, `.ui-input`, `.ui-icon-button`, `.ui-notice`, `.ui-tabs`,
  `.ui-dialog` and others), the one focus ring, and the selection rules.
- `dropdowns.css`: `Select`, menus, and the native select fallback.
- `page.css`: `PageHeader` and full-page layout.
- `color-themes.css`, `font-faces.css`, `typefaces.css`, `fold.css`: palettes,
  bundled fonts, font stacks and `Fold`.

## Rules for feature styles

- Draw from the tokens; no literal colors, radii, shadows, type sizes or
  z-indexes in feature CSS or class strings.
- No `!important`. The primitives' rules have low or zero specificity
  (`:where()`), so a feature rule or utility wins without it. `App.css`
  keeps `!important` only for the reduced-motion, forced-colors and print
  overrides.
- Smooth scrolling from script uses `scrollBehavior()` from `lib/motion.ts`,
  which respects the reduced-motion setting.
- Keep feature stylesheets under about 800 lines; split by part (tree, tabs,
  editor, status bar) rather than growing one file.
