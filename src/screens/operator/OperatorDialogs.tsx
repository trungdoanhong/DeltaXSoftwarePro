// The two confirmations of the operator screen: Home (the robot moves) and leaving the screen
// (behind the engineer password when one is set). OWNER: ui-operator.
import { useEffect, useState } from "react";
import { api } from "../../api";
import { hasCode } from "../../api/errors";
import type { DeviceInfo } from "../../api/types";
import { access, leaveBy, useAccess } from "../../features/access/accessStore";
import { Dialog } from "../../components/Dialog";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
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

/**
 * Back to the full app, as the engineer: with the engineer password when one is set. Without
 * one the app's own window asks the project's old PIN (if it has one) or nothing, and a paired
 * browser cannot leave.
 */
export function ExitDialog({ open, hasPin, onClose }: { open: boolean; hasPin: boolean; onClose(): void }) {
  const t = useT();
  const status = useAccess((s) => s.status);
  const by = leaveBy(status, hasPin);
  // Where access.json lives, for a forgotten password.
  const dataDir = useApp((s) => s.appInfo?.dataDir ?? null);
  const [secret, setSecret] = useState("");
  const [wrong, setWrong] = useState(false);
  const [busy, setBusy] = useState(false);

  /** Become the engineer and show the full app. */
  const leave = async (password: string) => {
    await access.unlock(password);
    onClose();
    ui.showWorkbench();
  };

  useEffect(() => {
    if (!open) return;
    setSecret("");
    setWrong(false);
    if (by === "nothing") {
      onClose();
      void leave("").catch(ui.toastError);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, by]);

  const submit = async () => {
    if (busy || secret === "") return;
    setBusy(true);
    try {
      if (by === "pin") {
        if (await api.checkOperatorPin(secret)) await leave("");
        else setWrong(true);
      } else {
        await leave(secret);
      }
    } catch (e) {
      // A wrong password is said in the dialog; anything else (too many tries) as a message.
      if (hasCode(e, "permissionDenied")) setWrong(true);
      else if (hasCode(e, "busy")) ui.toast("warning", t("access.tries"));
      else ui.toastError(e);
    } finally {
      setSecret("");
      setBusy(false);
    }
  };

  if (by === "notPossible") {
    return (
      <Dialog
        open={open}
        title={t("access.unlock.noPassword.title")}
        onClose={onClose}
        width={400}
        footer={
          <button type="button" className="btn primary" data-autofocus onClick={onClose}>
            {t("common.close")}
          </button>
        }
      >
        <p>{t("access.unlock.noPassword.body")}</p>
      </Dialog>
    );
  }

  const pin = by === "pin";
  // Public installation hint only. Never use it to populate or submit the password.
  const hint = by === "password" && status?.door === "remote"
    ? import.meta.env.VITE_PUBLIC_ENGINEER_HINT
    : undefined;
  return (
    <Dialog
      open={open && by !== "nothing"}
      title={t(pin ? "op.pin.title" : "access.unlock.title")}
      onClose={onClose}
      busy={busy}
      width={360}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="submit" form="op-pin-form" className="btn primary" disabled={busy || secret === ""}>
            {t(pin ? "op.pin.leave" : "access.unlock.go")}
          </button>
        </>
      }
    >
      <form
        id="op-pin-form"
        className="op-pin"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <p>{t(pin ? "op.pin.body" : "access.unlock.body")}</p>
        <label className="op-pin-label" htmlFor="op-pin-input">
          {t(pin ? "op.pin.label" : "access.unlock.label")}
        </label>
        <input
          id="op-pin-input"
          className={`op-pin-input${pin ? "" : " is-password"}`}
          type="password"
          placeholder={hint ? t("access.unlock.defaultHint", { hint }) : undefined}
          inputMode={pin ? "numeric" : undefined}
          autoComplete={pin ? "off" : "current-password"}
          maxLength={pin ? 8 : 128}
          value={secret}
          disabled={busy}
          aria-invalid={wrong}
          onChange={(e) => {
            setSecret(pin ? e.target.value.replace(/\D/g, "") : e.target.value);
            setWrong(false);
          }}
        />
        {wrong && (
          <div className="ws-field-error" role="alert">
            {t(pin ? "op.pin.wrong" : "access.unlock.wrong")}
          </div>
        )}
        {wrong && (
          <p className="op-pin-forgot">
            {pin ? t("op.pin.forgot") : t("access.unlock.forgot", { path: dataDir ?? "—" })}
          </p>
        )}
      </form>
    </Dialog>
  );
}
