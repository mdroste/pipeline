import PaneHeader from "../src/ui/PaneHeader";
import EmptyState from "../src/ui/EmptyState";
/** Development specimen for shared chrome and native top-layer checks. No IPC. */
import { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import Button from "../src/ui/Button";
import Badge from "../src/ui/Badge";
import Card from "../src/ui/Card";
import ExternalLink from "../src/ui/ExternalLink";
import { Fact, Facts } from "../src/ui/Facts";
import Field from "../src/ui/Field";
import Fold from "../src/ui/Fold";
import IconButton from "../src/ui/IconButton";
import Notice from "../src/ui/Notice";
import PaneToolbar from "../src/ui/PaneToolbar";
import Tabs from "../src/ui/Tabs";
import Tag from "../src/ui/Tag";
import WorkStatus from "../src/ui/WorkStatus";
import { Icon } from "../src/ui/icons";
import PageHeader from "../src/ui/PageHeader";
import Progress from "../src/ui/Progress";
import SectionHeading from "../src/ui/SectionHeading";
import SegmentedControl from "../src/ui/SegmentedControl";
import FindBar from "../src/ui/FindBar";
import ListRow from "../src/ui/ListRow";
import Select from "../src/ui/Select";
import SettingRow from "../src/ui/SettingRow";
import Sheet from "../src/ui/Sheet";
import Well from "../src/ui/Well";
import { Menu, MenuItem } from "../src/ui/Menu";
import DecimalField from "../src/components/DecimalField";
import NumberField from "../src/ui/NumberField";
import { Toggle } from "../src/components/settings/controls";
import "../src/App.css";

const params = new URLSearchParams(location.search);
document.documentElement.classList.toggle(
  "dark",
  params.get("theme") === "dark",
);
document.documentElement.style.fontSize = `${(16 * Number(params.get("scale") ?? 100)) / 100}px`;
document.documentElement.dataset.density =
  params.get("density") ?? "comfortable";

/** ui/ListRow in both forms, and what stands beside a list. */
function FlatList() {
  const [open, setOpen] = useState("Referee report");
  const changed = Date.now() - 5 * 60_000;
  return (
    <div className="ui-page--split">
      <div className="ui-split">
        <div className="ui-list">
          <div className="ui-list-group" role="group" aria-label="Running">
            <h3 className="ui-list-heading">Running</h3>
            {["Referee report", "Reference check"].map((name) => (
              <ListRow
                key={name}
                title={name}
                meta="Review and revise · Port Harlan"
                line={name === open ? null : "Waiting for a reviewer."}
                state="running"
                time={changed}
                current={name === open}
                onClick={() => setOpen(name)}
              />
            ))}
          </div>
          <div className="ui-list-group" role="group" aria-label="Needs you">
            <h3 className="ui-list-heading">Needs you</h3>
            <ListRow
              level={4}
              title="A row with its own button"
              meta="Conversation"
              state="attention"
              time={changed}
              actions={<Button size="sm">Open request</Button>}
            >
              <details className="ui-muted">
                <summary>Details</summary>
                What opens under the row.
              </details>
            </ListRow>
          </div>
        </div>
        <div>
          <p className="ui-muted">Muted text</p>
          <div className="ui-actions">
            <Button size="sm">Pause</Button>
            <Button size="sm">Stop</Button>
          </div>
        </div>
      </div>
    </div>
  );
}

/** The pieces of ui/layout.css. */
function LayoutPieces({
  choice,
  onChoice,
}: {
  choice: string;
  onChoice: (value: string) => void;
}) {
  return (
    <section className="mt-6 grid gap-4" aria-label="Layout pieces">
      <PageHeader
        variant="large"
        title="Home and a project’s name"
        description="Every other page title is 20px"
      />
      <SectionHeading
        level={2}
        action={
          <Button size="sm" variant="quiet">
            Section action
          </Button>
        }
      >
        Section title
      </SectionHeading>
      <SectionHeading level={3} look="label">
        Section label
      </SectionHeading>
      <Card title="Card" action={<Button size="sm">Card action</Button>}>
        <div className="grid gap-4">
          <Well>A well inside a card has a fill and no border.</Well>
          <Facts>
            <Fact label="Started">Dec 31, 2:15 PM</Fact>
            <Fact label="Model">GPT-5</Fact>
          </Facts>
          <Facts layout="inline">
            <Fact label="Pages">42</Fact>
            <Fact label="Tables">6</Fact>
          </Facts>
          <Field label="Paper" help="The main file of the paper.">
            {(field) => (
              <Select
                id={field.id}
                labelledBy={field.labelId}
                value={choice}
                onChange={onChoice}
                options={[
                  { value: "first", label: "main.tex" },
                  { value: "second", label: "appendix.tex" },
                ]}
              />
            )}
          </Field>
        </div>
      </Card>
      <FlatList />
      <table className="ui-table ui-table--rows">
        <thead>
          <tr>
            <th scope="col">Review</th>
            <th scope="col" className="num">
              Minutes
            </th>
          </tr>
        </thead>
        <tbody>
          <tr aria-current="true">
            <td>Referee report</td>
            <td className="num">12</td>
          </tr>
          <tr>
            <td>Reference check</td>
            <td className="num">4</td>
          </tr>
        </tbody>
      </table>
      <div className="grid gap-3">
        <Progress label="Known progress" value={40} />
        <Progress label="Unknown progress" />
        <Progress label="Held up" value={65} tone="attention" />
        <Progress label="Allowance left" value={80} tone="neutral" />
      </div>
      <p className="ui-diff">
        The effect is <del>very large</del> <ins>12 percent</ins>.
      </p>
      <div className="font-mono text-ui-label">
        <div className="bg-diff-del">− A removed line</div>
        <div className="bg-diff-add">+ An added line</div>
      </div>
      <p>
        The rules are on{" "}
        <ExternalLink url="https://example.org/">
          the journal’s page
        </ExternalLink>
        .
      </p>
      <div className="flex flex-wrap gap-3">
        <ExternalLink url="https://example.org/" look="button">
          Add credits
        </ExternalLink>
        <ExternalLink url="https://example.org/" look="quiet" size="sm">
          Get a key
        </ExternalLink>
        <ExternalLink url="https://example.org/" look="link">
          Journal rules
        </ExternalLink>
      </div>
    </section>
  );
}

/** Controls and marks: their sizes, and what is current or on. */
function ControlPieces({
  choice,
  onChoice,
}: {
  choice: string;
  onChoice: (value: string) => void;
}) {
  const [on, setOn] = useState(true);
  const choices = [
    { value: "first", label: "First" },
    { value: "second", label: "Second" },
  ];
  const states = [
    "running",
    "queued",
    "paused",
    "attention",
    "done",
    "failed",
    "cancelled",
  ];
  return (
    <section className="mt-6 grid gap-4" aria-label="Control pieces">
      {(["md", "sm", "xs"] as const).map((size) => (
        <div key={size} className="flex flex-wrap items-center gap-2">
          <Button size={size}>
            <Icon name="plus" />
            Size {size}
          </Button>
          <Button size={size} variant="quiet">
            Quiet
          </Button>
          <IconButton size={size} label={`More, ${size}`}>
            <Icon name="more" />
          </IconButton>
          <Select
            size={size}
            label={`Choice, ${size}`}
            value={choice}
            onChange={onChoice}
            options={choices}
          />
          {size !== "md" && (
            <SegmentedControl
              size={size}
              label={`View, ${size}`}
              value={choice}
              onChange={onChoice}
              options={choices}
            />
          )}
          <Button size={size} pressed={on} onClick={() => setOn(!on)}>
            Stays on
          </Button>
          <IconButton
            size={size}
            label={`Show timestamps, ${size}`}
            pressed={on}
            onClick={() => setOn(!on)}
          >
            <Icon name="clock" />
          </IconButton>
        </div>
      ))}
      <PaneToolbar plain role="group" aria-label="Viewer bar">
        <button onClick={() => setOn(!on)} aria-pressed={on}>
          Fit
        </button>
        <button>Actual size</button>
        <button disabled>Next page</button>
        <span>1,200 × 800</span>
      </PaneToolbar>
      <div className="flex flex-wrap items-center gap-2">
        <Tag>Draft</Tag>
        <Tag tone="attention">Preview truncated</Tag>
        <Tag pressed={on} onClick={() => setOn(!on)}>
          Toggle tag
        </Tag>
        <Tag pressed={!on} onClick={() => setOn(!on)}>
          Its opposite
        </Tag>
        <Tag pressed={false} disabled>
          Unavailable
        </Tag>
      </div>
      <ul aria-label="States">
        {states.map((state) => (
          <li key={state} className="flex items-center gap-3 py-1">
            <WorkStatus size="row" state={state} />
            <WorkStatus size="tab" state={state} />
            <WorkStatus state={state} />
          </li>
        ))}
        <li className="flex items-center gap-3 py-1">
          <WorkStatus size="row" state="done" unseen />
          Finished and not opened yet
        </li>
      </ul>
      <ul aria-label="Rows">
        <li className="ui-row px-3 py-2" aria-current="true">
          The current row
        </li>
        <li className="ui-row px-3 py-2">Another row</li>
      </ul>
      {(["soft", "underline"] as const).map((variant) => (
        <div key={variant}>
          <Tabs
            label={`Tabs, ${variant}`}
            variant={variant}
            value={choice}
            onChange={onChoice}
            tabs={[
              choices[0],
              { ...choices[1], count: 12 },
              { value: "third", label: "Unavailable", disabled: true },
            ]}
          >
            <p className="py-2">The {choice} panel.</p>
          </Tabs>
        </div>
      ))}
      <div>
        <Fold title="A fold" detail="None">
          <p>Contents sit under the title.</p>
        </Fold>
        <Fold title="A fold that starts open" open>
          <p>Contents sit under the title.</p>
        </Fold>
      </div>
      <Card>
        <Fold variant="row" title="A fold as a row of a card" detail="2 set">
          <p>Contents sit flush.</p>
        </Fold>
        <Fold variant="row" title="Another row">
          <p>Contents sit flush.</p>
        </Fold>
      </Card>
    </section>
  );
}

function Specimen() {
  const [mode, setMode] = useState("first");
  const [checked, setChecked] = useState(false);
  const [amount, setAmount] = useState(-1.5);
  const [count, setCount] = useState(3);
  const [menu, setMenu] = useState(false);
  const [query, setQuery] = useState("text");
  const [sheet, setSheet] = useState(false);
  const [action, setAction] = useState("");
  const trigger = useRef<HTMLButtonElement>(null);
  const native = useRef<HTMLDialogElement>(null);
  return (
    <main
      className="ui-page font-sans"
      style={{ minHeight: "100vh", background: "var(--ui-surface)" }}
    >
      <PageHeader
        title="UI foundation"
        description="Buttons, fields, status, and layers."
      />
      <div className="flex flex-wrap items-center gap-3">
        <Button variant="primary">Primary</Button>
        <Button>Secondary</Button>
        <Button variant="quiet">Quiet action</Button>
        <Button variant="danger">Remove</Button>
        <Button variant="link">Details</Button>
        <Button disabled>Unavailable</Button>
        <Button size="sm">Small action</Button>
      </div>
      <section className="mt-6 grid gap-4" aria-label="Shell specimens">
        {(["index", "setup", "workspace", "settings"] as const).map((shell) => (
          <div
            key={shell}
            data-shell={shell}
            className="border border-line ui-layout-workspace"
          >
            <PageHeader
              variant="workspace"
              title={`${shell[0].toUpperCase()}${shell.slice(1)} page with a long title that wraps`}
              context="Context belongs below the title"
              action={<Button>Page action</Button>}
            />
            <PaneHeader
              title="Pane title"
              actions={
                <Button size="sm" variant="quiet">
                  Pane action
                </Button>
              }
            />
          </div>
        ))}
        <EmptyState
          title="No items yet"
          description="Create an item to begin."
          action={<Button variant="primary">Create item</Button>}
        />
        <div className="ui-page-row ui-selected">
          Selected row · selection colors
        </div>
        <div className="ui-page-row hover:bg-sunken">
          Unselected row · hover and focus colors
        </div>
        <table className="text-ui-label">
          <caption className="text-left font-semibold">Control roles</caption>
          <tbody>
            {[
              ["Primary", "One main action per section"],
              ["Secondary", "Equivalent supporting actions"],
              ["Quiet", "Local controls without a border"],
              [
                "Destructive",
                "Explicit destructive label with danger treatment",
              ],
              ["Regular", "Forms and page actions follow global density"],
              ["Small", "Dense toolbars and row actions"],
              ["Fields", "Shared label, help and error roles"],
              ["Rows", "Selection and hover use semantic colors"],
              ["Empty", "Short statement and one useful starting action"],
            ].map(([role, meaning]) => (
              <tr key={role}>
                <th className="p-2 text-left">{role}</th>
                <td className="p-2">{meaning}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      <LayoutPieces choice={mode} onChoice={setMode} />
      <ControlPieces choice={mode} onChoice={setMode} />
      <section className="mt-6 flex flex-wrap gap-4">
        <label className="ui-field-label">
          Text
          <input className="ui-input block mt-2" placeholder="Enter a value" />
        </label>
        <label className="ui-field-label">
          Decimal
          <DecimalField
            aria-label="Decimal"
            className="block mt-2"
            value={amount}
            onChange={setAmount}
          />
        </label>
        <label className="ui-field-label">
          Whole number
          <NumberField
            aria-label="Whole number"
            className="block mt-2"
            value={count}
            min={1}
            max={10}
            onChange={setCount}
          />
        </label>
        <label className="ui-field-label">
          Native choice
          <select aria-label="Native choice" className="block mt-2">
            <option>First choice</option>
            <option>Second choice</option>
          </select>
        </label>
        <label className="ui-field-label">
          Invalid value
          <input
            className="ui-input block mt-2"
            aria-invalid="true"
            aria-describedby="invalid-help"
            defaultValue="Incomplete"
          />
          <span className="ui-field-error" id="invalid-help">
            Enter a complete value.
          </span>
        </label>
      </section>
      <section className="mt-6 flex flex-wrap items-center gap-4">
        <SegmentedControl
          label="Mode"
          value={mode}
          onChange={setMode}
          options={[
            { value: "first", label: "First" },
            { value: "second", label: "Second" },
          ]}
        />
        <Select
          label="Custom choice"
          value={mode}
          onChange={setMode}
          options={[
            { value: "first", label: "First" },
            { value: "second", label: "Second" },
          ]}
        />
        <Toggle
          label="Enable option"
          description="A labeled toggle."
          checked={checked}
          onChange={setChecked}
        />
      </section>
      <section
        className="mt-6 rounded-ui-md border border-line px-4 py-2"
        aria-label="Setting rows"
      >
        <SettingRow label="When Pipeline opens">
          <Select
            label="When Pipeline opens"
            className="w-full"
            value={mode}
            onChange={setMode}
            options={[
              { value: "first", label: "Continue where I left off" },
              { value: "second", label: "Show Home overview" },
            ]}
          />
        </SettingRow>
        <SettingRow
          label="Reviews at once"
          description="Higher values can reach provider limits sooner."
        >
          <NumberField
            aria-label="Reviews at once"
            value={count}
            min={1}
            max={10}
            onChange={setCount}
          />
        </SettingRow>
        <SettingRow label="Setup guide">
          <Button>Open</Button>
        </SettingRow>
      </section>
      <section className="mt-6 flex flex-wrap gap-4">
        <Badge kind="running" label="Running" showLabel />
        <Badge kind="attention" label="Needs attention" showLabel />
        <Badge kind="ok" label="Complete" showLabel />
        <Badge kind="error" label="Failed" showLabel />
        <Badge kind="idle" label="Unknown" showLabel />
      </section>
      <Notice tone="warning" className="mt-6">
        An action needs attention.
      </Notice>
      {(["boxed", "inline"] as const).map((variant) => (
        <Notice
          key={variant}
          variant={variant}
          tone="error"
          className="mt-3"
          action={
            <Button size="sm" onClick={() => setAction("retry")}>
              Retry
            </Button>
          }
        >
          The action could not finish.
        </Notice>
      ))}
      <section className="mt-6 flex flex-wrap gap-3">
        <Button
          ref={trigger}
          aria-haspopup="menu"
          aria-expanded={menu}
          onClick={() => setMenu(!menu)}
        >
          Open menu
        </Button>
        <Menu
          open={menu}
          onClose={() => setMenu(false)}
          anchorRef={trigger}
          label="Fixture actions"
        >
          <MenuItem onSelect={() => setAction("open")}>Open</MenuItem>
          <MenuItem disabled>Unavailable</MenuItem>
          <MenuItem onSelect={() => setAction("remove")} danger>
            Remove
          </MenuItem>
        </Menu>
        <Button onClick={() => native.current?.showModal()}>
          Open native dialog
        </Button>
        <Button onClick={() => setSheet(true)}>Open pane sheet</Button>
        <output aria-label="Last action">{action}</output>
      </section>
      <div
        className="relative mt-6 border border-line"
        style={{ minHeight: 180 }}
      >
        <p className="p-4">A pane-scoped sheet keeps other panes available.</p>
        <Sheet
          open={sheet}
          onClose={() => setSheet(false)}
          title="Pane details"
        >
          <p className="p-4">Sheet content.</p>
        </Sheet>
      </div>
      {[true, false].map((floating) => (
        <div
          key={String(floating)}
          className="relative mt-6 border border-line"
          style={{ minHeight: floating ? 120 : 0 }}
        >
          <FindBar
            floating={floating}
            label={floating ? "Find as you type" : "Find when asked"}
            query={query}
            onQuery={setQuery}
            found={{ current: 3, total: query === "none" ? 0 : 12 }}
            onFind={floating ? undefined : () => setAction("find")}
            onNext={() => setAction("next")}
            onPrevious={() => setAction("previous")}
            onClose={() => setAction("close find")}
          />
          <p className="p-4">The text to search. Type “none” for no matches.</p>
        </div>
      ))}
      <dialog
        ref={native}
        className="ui-overlay-frame m-auto p-4"
        aria-label="Native specimen"
      >
        <h2 className="text-ui-title font-semibold">Native dialog</h2>
        <div className="ui-overlay-footer">
          <Button onClick={() => native.current?.close()}>Close dialog</Button>
        </div>
      </dialog>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(<Specimen />);
