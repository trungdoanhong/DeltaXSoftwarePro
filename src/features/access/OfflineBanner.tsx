// A paired browser that lost its connection to the app: say so across the top, because the
// state on the screen stops changing and a button press goes nowhere.
// OWNER: ui-access.
import "./access.css";
import { useT } from "../../i18n";
import { useAccess } from "./accessStore";

export function OfflineBanner() {
  const t = useT();
  const offline = useAccess((s) => s.offline);
  if (!offline) return null;
  return (
    <div className="acc-offline" role="alert">
      <strong>{t("access.offline.title")}</strong>
      <span>{t("access.offline.body")}</span>
    </div>
  );
}
