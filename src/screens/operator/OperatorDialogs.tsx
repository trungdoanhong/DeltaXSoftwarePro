// The two confirmations of the operator screen: Home (the robot moves) and leaving the screen
// (behind the engineer's PIN when one is set). OWNER: ui-operator.
import { useEffect, useState } from "react";
import { api } from "../../api";
import type { DeviceInfo } from "../../api/types";
import { Dialog } from "../../features/ui/Dialog";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";

/** Home moves the robot: the operator confirms that its reach is clear first. */
export function HomeDialog({
  open,
  robots,
  onClose,
  onConfirm,
}: {
  open: boolean;
  robots: DeviceInfo[];
  onClose(): void;
  onConfirm(): void;
}) {
  const t = useT();
  return (
    <Dialog
      open={open}
      title={t("op.homeDialog.title")}
      onClose={onClose}
      strict
      width={440}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={onConfirm}>
            {t("op.homeDialog.confirm")}
          </button>
        </>
      }
    >
      <p>{t("op.homeDialog.body", { names: robots.map((r) => r.config.name).join(", ") })}</p>
    </Dialog>
  );
}

/** Back to the full app: at once without a PIN, else after the right PIN. */
export function ExitDialog({ open, hasPin, onClose }: { open: boolean; hasPin: boolean; onClose(): void }) {
  const t = useT();
  const [pin, setPin] = useState("");
  const [wrong, setWrong] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    setPin("");
    setWrong(false);
    if (!hasPin) {
      onClose();
      ui.showWorkbench();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, hasPin]);

  const leave = async () => {
    if (busy || pin === "") return;
    setBusy(true);
    try {
      if (await api.checkOperatorPin(pin)) {
        onClose();
        ui.showWorkbench();
      } else {
        setWrong(true);
        setPin("");
      }
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open && hasPin}
      title={t("op.pin.title")}
      onClose={onClose}
      busy={busy}
      width={360}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="submit" form="op-pin-form" className="btn primary" disabled={busy || pin === ""}>
            {t("op.pin.leave")}
          </button>
        </>
      }
    >
      <form
        id="op-pin-form"
        className="op-pin"
        onSubmit={(e) => {
          e.preventDefault();
          void leave();
        }}
      >
        <p>{t("op.pin.body")}</p>
        <label className="op-pin-label" htmlFor="op-pin-input">
          {t("op.pin.label")}
        </label>
        <input
          id="op-pin-input"
          className="op-pin-input"
          type="password"
          inputMode="numeric"
          autoComplete="off"
          maxLength={8}
          value={pin}
          disabled={busy}
          aria-invalid={wrong}
          onChange={(e) => {
            setPin(e.target.value.replace(/\D/g, ""));
            setWrong(false);
          }}
        />
        {wrong && (
          <div className="ws-field-error" role="alert">
            {t("op.pin.wrong")}
          </div>
        )}
      </form>
    </Dialog>
  );
}
