// Chips that say what state a device is in. OWNER: ui-core.
import type { ConnectionState, HomeState } from "../api/types";
import { useT } from "../i18n";
import { Spinner } from "./Spinner";
import "./components.css";

const CONNECTION_CLASS: Record<ConnectionState, string> = {
  disconnected: "chip",
  connecting: "chip accent",
  identifying: "chip accent",
  connected: "chip ok",
  lost: "chip bad",
};

export function ConnectionChip({ state }: { state: ConnectionState }) {
  const t = useT();
  const busy = state === "connecting" || state === "identifying";
  return (
    <span className={CONNECTION_CLASS[state]}>
      {busy ? <Spinner size={11} /> : <span className="ui-dot" aria-hidden />}
      {t(`connection.${state}`)}
    </span>
  );
}

export function HomeChip({ state }: { state: HomeState }) {
  const t = useT();
  if (state === "homed") return <span className="chip ok">{t("control.homed")}</span>;
  if (state === "homing") {
    return (
      <span className="chip accent">
        <Spinner size={11} />
        {t("control.homing")}
      </span>
    );
  }
  return <span className="chip warn">{t("control.notHomed")}</span>;
}
