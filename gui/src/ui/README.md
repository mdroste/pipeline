# Interface primitives

This folder holds Pipeline's shared interface pieces and the stylesheets they
draw on. Every page and pane builds from them, so a feature never draws its
own button, dialog, loading state or focus ring. Each component's header
comment states its rules; this page says which one to reach for.
`scripts/check-ui-contracts.mjs` (`npm run check:ui` in `gui/`) counts code
that bypasses them, and each count may only fall.

## Which piece to use

| Need                                                    | Use                                                                                                                              | Not                                                         |
| ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| An action                                               | `Button` (default, primary, danger, quiet, link; `size="sm"`; `pressed` when it stays on)                                        | a `<button>` styled with utilities                          |
| An action shown as an icon                              | `IconButton`, with a `label` that is also its tooltip; it sizes the icon                                                         | an icon in a bare button, or `title`                        |
| An explanation on hover and keyboard focus              | `Tooltip`, or the `tooltip` prop of `Button`, `IconButton` and `Select`                                                          | `title` (keep it only for the full text of a truncated row) |
| One choice from a list                                  | `Select`                                                                                                                         | a native `<select>`, except inside virtualized tables       |
| One choice from two to four short options               | `SegmentedControl`                                                                                                               | a row of toggled buttons                                    |
| On or off                                               | `Switch`                                                                                                                         | a checkbox for a setting                                    |
| One setting with one control                            | `SettingRow`, in a card of rows                                                                                                  | a hand-built label and control row                          |
| A labelled checkbox or radio                            | `Checkbox`, `Radio`                                                                                                              | a hand-built label and input                                |
| A labelled text field                                   | `TextField` (label, help, error, `aria-describedby`)                                                                             | an input with its own border                                |
| A whole number                                          | `NumberField`, which keeps half-typed text and clamps to its range when you leave it (`step` for parts of one)                   | `type="number"` by hand                                     |
| A label over any other control                          | `Field`, which hands the control its ids                                                                                         | a local label, help and error                               |
| A modal                                                 | `Dialog`; a side panel over a pane is `Sheet`                                                                                    | `fixed inset-0` overlays                                    |
| A menu of actions                                       | `Menu` in a `Popover`; right-click menus use `ContextMenu`                                                                       | a hand-positioned list                                      |
| A tab row                                               | `Tabs` (`variant="underline"` for one open document; `list` when the panels sit elsewhere)                                       | `role="tablist"` by hand                                    |
| A pane's title or toolbar                               | `PaneHeader`, `PaneToolbar` (`plain` over a file viewer)                                                                         | a local header bar                                          |
| The current row of a list or table                      | `.ui-row`, with `aria-current`, `aria-selected` or `data-selected` on the row                                                    | its own fill and bar                                        |
| Finding text in a pane                                  | `FindBar`, with the pane's own search and ⌘F                                                                                     | a search row of your own                                    |
| A page title                                            | `PageHeader` in a `.ui-page` container (`compact` for pane workspaces; `large` only on Home)                                     | a local title size                                          |
| A heading inside a page                                 | `SectionHeading` at the right `level` (`look="label"` for the small muted one), with an optional action                          | an `<h2>` with its own size                                 |
| A group with a border                                   | `Card`                                                                                                                           | a hand-built bordered box                                   |
| A group inside a card                                   | `Well`, or a hairline                                                                                                            | a second border                                             |
| Labels beside values                                    | `Facts` and `Fact` (`layout="inline"` in a header)                                                                               | a hand-built `<dl>`                                         |
| A flat list of work                                     | `ListRow` in a `.ui-list`, each group in a `.ui-list-group` under a `.ui-list-heading`                                           | a row, card or status dot of your own                       |
| A table                                                 | `<table className="ui-table">`, with `.num` on number columns and `.ui-table--rows` when rows open or select                     | its own cell padding and lines                              |
| How far work has come, or an amount left                | `Progress`, with the number in text beside it                                                                                    | `<progress>` or `role="progressbar"` by hand                |
| Words added and removed                                 | `<ins>` and `<del>` inside `.ui-diff`; whole lines take `--ui-diff-add` and `--ui-diff-del`                                      | green and red text                                          |
| A link to a web page                                    | `ExternalLink` (`look="button"` beside buttons)                                                                                  | a typed ↗                                                   |
| A message in a view                                     | `Notice` (info, warning, error); a bar above the page is `Banner`                                                                | a colored box                                               |
| An error or warning beside a field or in a line of text | `Notice variant="inline"`                                                                                                        | a `<p role="alert">` with its own color                     |
| A short label or count                                  | `Tag` (neutral by default; ok is the only green)                                                                                 | a hand-built pill                                           |
| A few choices that turn on and off in a row             | `Tag` with `pressed`                                                                                                             | a rounded button with its own colors                        |
| A status                                                | `Badge` or `WorkStatus` (`size="row"` for a sign in a list row, `size="tab"` for a dot), always with words or an accessible name | a colored dot alone, or a ring that turns                   |
| Loading                                                 | `Spinner` with a specific label for a pane, `Skeleton` for rows                                                                  | "Loading…" text or `animate-spin`                           |
| Nothing to show                                         | `EmptyState` (`compact` in sidebars)                                                                                             | a hand-built empty message                                  |
| A section that opens and closes                         | `Fold` (`variant="row"` in a card of rows, `"quiet"` in running text)                                                            | `<details>` by hand                                         |

A few controls stay hand-built because they do more than these pieces: the
message box's chips and Send button, source chips, and conversation tabs,
which can be dragged and closed.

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
  `--ui-muted`, `--ui-hover`, `--ui-hover-strong` (a control on a surface that
  is already filled), `--ui-mark` (marked words and the selected file),
  `--ui-active`, `--ui-diff-add` and `--ui-diff-del`, `--ui-action` and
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
  `-display` (20), `-page` (24), four line heights and three weights. Every
  page title is `-display`; `-page` is only for Home and a project's name on
  its Overview.
- Page width: `--ui-page-width-form` (48rem) for a page that is one form,
  `-reading` (60rem) for a page of prose or short sections, and `-index`
  (92.5rem) for lists and tables.
- Spacing: `--ui-space-0-5` to `--ui-space-12`, named like Tailwind's steps
  (`--ui-space-1-5` is `p-1.5`, 6px).
- Radius: `--ui-radius-xs` (4px), `-sm` (6), `-md` (10), `-lg` (16), `-full`.
- Elevation: `--ui-shadow-1` for resting cards, `-2` for menus, popovers and
  toasts, `-3` for dialogs and sheets (`shadow-ui-1` to `shadow-ui-3`).
- Stacking: `--ui-z-raised`, `-sticky`, `-pane-overlay`, `-dialog`,
  `-popover`, `-toast`, `-tooltip`, `-window` (`z-ui-dialog` and so on).
  Menus and tooltips sit above dialogs so they work inside them.
- Controls: `--ui-control-height` (36px, 32px when compact),
  `--ui-control-height-sm` (30px) and `--ui-control-height-xs` (24px, with a
  12px label). Buttons, selects, icon buttons and segmented controls take
  them as `size`. "xs" is only for the toolbar of a pane where people read or
  edit. A feature stylesheet never sets these tokens.
- Icons: a button sizes the icon directly inside it, 16px, or 14px when the
  button is small. Elsewhere use `Icon size="sm" | "md" | "lg"` (14, 16 and
  18px), not `h-4 w-4`. `keepSize` is for the icon of a button drawn as a card
  or a row.
- Current row: `--ui-selection-bar`, the bar at its left edge, which `.ui-row`
  draws.

## Stylesheets

- `foundations.css`: the component classes behind the primitives
  (`.ui-button`, `.ui-input`, `.ui-icon-button`, `.ui-notice`, `.ui-tabs`,
  `.ui-dialog` and others), the one focus ring, and the selection rules.
- `dropdowns.css`: `Select`, menus, and the native select fallback.
- `page.css`: `PageHeader`, full-page layout and `ListRow`. Any page can also
  use `.ui-muted` (12px muted text), `.ui-actions` (a row of buttons under what
  they act on) and `.ui-split` (a list beside what a row opens). The page of a
  split takes `.ui-page--split`.
- `layout.css`: what a page is laid out with: `SectionHeading`, `Card`,
  `Well`, `Field`, `Facts`, `Progress`, `ExternalLink`, `.ui-table` and
  `.ui-diff`.
- `color-themes.css`, `font-faces.css`, `typefaces.css`, `fold.css`: palettes,
  bundled fonts, font stacks and `Fold`.
- `find-bar.css`: `FindBar`, as a row or floating over the text.
- `setting-row.css`: `SettingRow`, and how it stacks on a narrow page.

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
