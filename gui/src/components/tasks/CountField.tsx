/** A number with its label above it, as every automation builder lays out its
 * counts and limits. The range is the one its Rust definition validates. */
import type { ComponentProps, ReactNode } from "react";
import Field from "../../ui/Field";
import NumberField from "../../ui/NumberField";

export default function CountField({
  label,
  id,
  ...number
}: { label: ReactNode } & ComponentProps<typeof NumberField>) {
  return (
    <Field label={label} id={id}>
      {(field) => (
        <NumberField {...number} id={field.id} className="ui-field-control" />
      )}
    </Field>
  );
}
