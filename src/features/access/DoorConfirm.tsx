// The question before the remote door opens: every paired browser can run the cell through
// it, so a person says yes, also when a plugin's page asks. The only place that turns the
// door on. OWNER: ui-access.
import { useState } from "react";
import { api } from "../../api";
import type { RemoteStatus } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { Dialog } from "../../components/Dialog";

interface Props {
  open: boolean;
  /** The plugin that asks; none: the person opened Settings → Access. */
  plugin?: string;
  /** The new state, or null when the door stays off. */
  onDone(status: RemoteStatus | null): void;
}

export function DoorConfirm({ open, plugin, onDone }: Props) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const turnOn = async () => {
    setBusy(true);
    try {
      onDone(await api.remoteSetEnabled(true));
    } catch (e) {
      ui.toastError(e);
      onDone(null);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      title={t("access.door.confirm.title")}
      onClose={() => onDone(null)}
      strict
      busy={busy}
      footer={
        <>
          <button type="button" className="btn" data-autofocus onClick={() => onDone(null)} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn danger" disabled={busy} onClick={() => void turnOn()}>
            {t("access.door.confirm.yes")}
          </button>
        </>
      }
    >
      {plugin && <p>{t("access.door.confirm.plugin", { name: plugin })}</p>}
      <p>{t("access.door.confirm.body")}</p>
      <p className="muted">{t("access.door.warning")}</p>
    </Dialog>
  );
}
