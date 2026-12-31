import Button from "../ui/Button";
import Dialog from "../ui/Dialog";
import SpecialistCatalogList, {
  SpecialistCatalogControls,
  useSpecialistCatalog,
  type SpecialistKind,
} from "./pipeline-editor/SpecialistCatalog";

/** Browse the specialists a review can choose from. */
export default function AutoReviewCatalogDialog({
  onClose,
  initialTab,
}: {
  onClose: () => void;
  initialTab?: SpecialistKind;
}) {
  const state = useSpecialistCatalog({ kind: initialTab });
  return (
    <Dialog
      open
      onClose={onClose}
      size="xl"
      closeOnBackdrop
      closeButton
      closeLabel="Close specialist catalog"
      title="Specialist catalog"
      description={
        <p>
          Each review chooses 1–2 subject specialists and 1–4 methods
          specialists from this list.
          {state.kind === "methods" &&
            " A general reviewer covers methods without a matching specialist."}
        </p>
      }
      toolbar={<SpecialistCatalogControls state={state} autoFocus />}
      footer={
        <Button variant="primary" onClick={onClose}>
          Done
        </Button>
      }
    >
      <SpecialistCatalogList state={state} />
    </Dialog>
  );
}
