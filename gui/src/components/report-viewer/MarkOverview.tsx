// Above the marked sentences: how many each main section has, and whether to
// show only the strong ones.
import type { EditSet } from "../../lib/reviewTypes";
import SegmentedControl from "../../ui/SegmentedControl";

export type MarkFilter = "strong" | "all";

export default function MarkOverview({
  set,
  filter,
  onFilter,
}: {
  set: EditSet;
  filter: MarkFilter;
  onFilter: (filter: MarkFilter) => void;
}) {
  const sections = set.sections ?? [];
  const strong = set.edits.filter((edit) => !edit.optional).length;
  const all = set.edits.length;
  return (
    <div className="mark-overview">
      {sections.length > 1 && all > 0 && (
        <table className="ui-table mb-4">
          <thead>
            <tr>
              <th scope="col">Section</th>
              <th scope="col" className="num w-20">
                Strong
              </th>
              <th scope="col" className="num w-20">
                Likely
              </th>
            </tr>
          </thead>
          <tbody>
            {sections.map((section) => (
              <tr key={section.name}>
                <th scope="row">{section.name}</th>
                <td className="num">{section.strong}</td>
                <td className="num">{section.likely}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {strong > 0 && strong < all && (
        <SegmentedControl
          label="Sentences to show"
          value={filter}
          options={[
            { value: "strong", label: `Strong (${strong})` },
            { value: "all", label: `All (${all})` },
          ]}
          onChange={onFilter}
        />
      )}
    </div>
  );
}
