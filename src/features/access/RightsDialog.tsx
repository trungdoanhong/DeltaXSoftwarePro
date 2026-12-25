// The extra rights of one paired device (an Elbot pendant's): six switches, kept with its
// pairing. Only one device at a time may have them, and all of them need Jog.
// OWNER: ui-access.
import { IconAlertTriangle } from "@tabler/icons-react";
import type { DeviceGrant, PairedDevice } from "../../api/types";
import { useT } from "../../i18n";
import { Switch } from "../../components/Switch";
import { Dialog } from "../../components/Dialog";
import { DEVICE_GRANTS, withGrant } from "./model";

interface Props {
  device: PairedDevice | null;
  /** Another device that has extra rights now. */
  other: PairedDevice | null;
  busy: boolean;
  onChange(device: PairedDevice, grants: DeviceGrant[]): void;
  onClose(): void;
}

export function RightsDialog({ device, other, busy, onChange, onClose }: Props) {
  const t = useT();
  const grants = device?.grants ?? [];
  const jogs = grants.includes("jog");
  return (
    <Dialog
      open={device !== null}
      title={t("access.rights.change", { name: device?.name ?? "" })}
      onClose={onClose}
      busy={busy}
      footer={
        <button type="button" className="btn primary" data-autofocus onClick={onClose} disabled={busy}>
          {t("common.close")}
        </button>
      }
    >
      <p>{t("access.rights.body")}</p>
      {other && <p className="acc-rights-note">{t("access.rights.other", { name: other.name })}</p>}
      <ul className="acc-rights">
        {DEVICE_GRANTS.map((grant) => (
          <li key={grant}>
            <div className="acc-device-text">
              <div>{t(`access.rights.${grant}`)}</div>
              {grant === "jog" && <div className="set-row-hint">{t("access.rights.jog.hint")}</div>}
            </div>
            <Switch
              warn
              label={t(`access.rights.${grant}`)}
              checked={grants.includes(grant)}
              disabled={busy || other !== null || (grant !== "jog" && !jogs)}
              onChange={(on) => device && onChange(device, withGrant(grants, grant, on))}
            />
          </li>
        ))}
      </ul>
      <div className="ws-note warn set-note">
        <IconAlertTriangle size={16} aria-hidden />
        <div>{t("access.rights.warning")}</div>
      </div>
    </Dialog>
  );
}
