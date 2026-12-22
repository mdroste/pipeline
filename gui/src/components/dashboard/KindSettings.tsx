/** Settings that only some kinds of section have, shown in Customize →
 * Section under Projects. Each value is a small field on the tile. The
 * Zotero choice lists the desktop app's collections when it is running. */
import { useEffect, useId, useState } from "react";
import Button from "../../ui/Button";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { projectIntegrations } from "../../lib/projectIntegrations";
import type { Tile } from "./layout";

export default function KindSettings({
  item,
  change,
}: {
  item: Tile;
  change: (patch: Partial<Tile>) => void;
}) {
  if (item.kind === "writing")
    return (
      <TextField
        label="Daily goal"
        type="number"
        inputMode="numeric"
        min={1}
        max={100000}
        placeholder="Words"
        value={item.goal ?? ""}
        onChange={(e) => {
          const goal = Math.round(Number(e.target.value));
          change({ goal: goal > 0 && goal <= 100000 ? goal : undefined });
        }}
      />
    );
  if (item.automation)
    return (
      <div className="ui-field">
        <span className="ui-field-label">Weekly assistant</span>
        <div className="dash-tools">
          <Button size="sm" onClick={() => change({ automation: undefined })}>
            Stop showing it here
          </Button>
        </div>
      </div>
    );
  if (item.kind === "papers")
    return (
      <TextField
        label="Search terms"
        placeholder="minimum wage employment"
        maxLength={200}
        value={item.query ?? ""}
        onChange={(e) => change({ query: e.target.value || undefined })}
      />
    );
  if (item.kind === "reading")
    return <ZoteroChoice value={item.zotero} change={change} />;
  return null;
}

function ZoteroChoice({
  value,
  change,
}: {
  value: string | undefined;
  change: (patch: Partial<Tile>) => void;
}) {
  const id = useId();
  const [collections, setCollections] = useState<
    { key: string; name: string }[]
  >([]);
  useEffect(() => {
    let live = true;
    void projectIntegrations
      .zotero(null)
      .then((preview) => {
        if (live)
          setCollections(
            preview.items.map((c) => ({
              key: c.key,
              name: c.data.name ?? c.key,
            })),
          );
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  const options = [
    { value: "off", label: "Don't show Zotero" },
    { value: "library", label: "Whole Zotero library" },
    ...collections.map((c) => ({ value: c.key, label: c.name })),
  ];
  const current =
    value === undefined ? "off" : value === "" ? "library" : value;
  if (!options.some((o) => o.value === current))
    options.push({ value: current, label: "Zotero collection" });
  return (
    <div className="ui-field">
      <span className="ui-field-label" id={id}>
        Zotero
      </span>
      <Select
        labelledBy={id}
        value={current}
        options={options}
        onChange={(choice) =>
          change({
            zotero:
              choice === "off" ? undefined : choice === "library" ? "" : choice,
          })
        }
      />
    </div>
  );
}
