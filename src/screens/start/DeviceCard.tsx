// One row of the start screen: a device of the project, a recognised port, or a port
// nobody answered on. One primary action per card; errors are shown on the card itself.
// OWNER: ui-core.
import { IconPlug } from "@tabler/icons-react";
import { useState } from "react";
import { api } from "../../api";
import type { ApiError, DeviceInfo, ProfileInfo } from "../../api/types";
import { DeviceIcon } from "../../components/DeviceIcon";
import { ErrorNote } from "../../components/ErrorNote";
import { Spinner } from "../../components/Spinner";
import { ConnectionChip } from "../../components/StateChip";
import { describeLink, shortPort } from "../../components/format";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { defaultProfileChoice, type Card } from "./cards";

interface Props {
  card: Card;
  profiles: ProfileInfo[];
  /** A connect started from this card is running. */
  busy: boolean;
  /** Why the last connect from this card failed. */
  error: ApiError | null;
  onConnect: (task: () => Promise<DeviceInfo>) => void;
  onClearError: () => void;
  onRescan: () => void;
}

/** Connect a device card; a device found on another port has that port saved first. */
async function connectCard(card: Extract<Card, { type: "device" }>): Promise<DeviceInfo> {
  const { device, port, movedFrom } = card;
  const link = device.config.link;
  if (movedFrom && port && link.type === "serial") {
    await api.updateDevice({ ...device.config, link: { ...link, port: port.name } });
  }
  return api.connectDevice(device.config.id);
}

export function DeviceCard({ card, profiles, busy, error, onConnect, onClearError, onRescan }: Props) {
  const t = useT();
  const [choosing, setChoosing] = useState(false);
  const [picked, setPicked] = useState("");

  if (card.type === "device") {
    const { device } = card;
    const profile = profiles.find((p) => p.id === device.config.profile);
    const connecting = busy || device.connection === "connecting" || device.connection === "identifying";
    const connected = device.connection === "connected";
    const shownError = error ?? (connected || connecting ? null : device.lastError);
    return (
      <article className="card start-card" data-live={connected}>
        <div className="start-card-row">
          <span className="start-card-icon" data-kind={device.config.kind}>
            <DeviceIcon kind={device.config.kind} size={20} />
          </span>
          <div className="start-card-text">
            <div className="start-card-title">
              <span className="start-card-name">{device.config.name}</span>
              {device.config.link.type === "simulated" ? <span className="chip">{t("common.simulated")}</span> : null}
            </div>
            <div className="start-card-sub">
              {[
                profile && profile.name !== device.config.name ? profile.name : null,
                device.config.link.type === "simulated"
                  ? null
                  : card.movedFrom && card.port
                    ? shortPort(card.port.name)
                    : describeLink(device.config.link, t),
                card.movedFrom ? t("start.card.movedFrom", { port: shortPort(card.movedFrom) }) : null,
                device.identity?.firmware ? t("start.card.firmware", { version: device.identity.firmware }) : null,
                card.displaced ? t("start.card.displaced") : card.unplugged ? t("start.card.unplugged") : null,
              ]
                .filter(Boolean)
                .join(" · ") || t(`kind.${device.config.kind}`)}
            </div>
          </div>
          <ConnectionChip state={busy && !connected ? "connecting" : device.connection} />
          {connected ? (
            <button type="button" className="btn primary start-card-action" onClick={() => ui.showWorkbench(device.config.id)}>
              {t("start.card.open")}
            </button>
          ) : (
            <button
              type="button"
              className="btn primary start-card-action"
              disabled={connecting}
              onClick={() => onConnect(() => connectCard(card))}
            >
              {connecting ? <Spinner /> : null}
              {t("common.connect")}
            </button>
          )}
        </div>
        {shownError ? <ErrorNote error={shownError} /> : null}
      </article>
    );
  }

  if (card.type === "detected") {
    const { port, probe, profile } = card;
    return (
      <article className="card start-card">
        <div className="start-card-row">
          <span className="start-card-icon" data-kind={profile.kind}>
            <DeviceIcon kind={profile.kind} size={20} />
          </span>
          <div className="start-card-text">
            <div className="start-card-title">
              <span className="start-card-name">{profile.name}</span>
            </div>
            <div className="start-card-sub">
              {[
                shortPort(port.name),
                probe.identity.firmware ? t("start.card.firmware", { version: probe.identity.firmware }) : null,
              ]
                .filter(Boolean)
                .join(" · ")}
            </div>
          </div>
          {busy ? <ConnectionChip state="connecting" /> : <span className="chip accent">{t("start.card.found")}</span>}
          <button
            type="button"
            className="btn primary start-card-action"
            disabled={busy}
            onClick={() => onConnect(() => api.quickConnect(probe.link))}
          >
            {busy ? <Spinner /> : null}
            {t("common.connect")}
          </button>
        </div>
        {error ? <ErrorNote error={error} /> : null}
      </article>
    );
  }

  // Nothing recognisable answered: let the user say what it is.
  const { port } = card;
  const choice = profiles.some((p) => p.id === picked) ? picked : defaultProfileChoice(profiles);
  const chosen = profiles.find((p) => p.id === choice);
  const shownError = error ?? card.error;
  return (
    <article className="card start-card" data-quiet="true">
      <div className="start-card-row">
        <span className="start-card-icon">
          <IconPlug size={20} stroke={1.6} aria-hidden />
        </span>
        <div className="start-card-text">
          <div className="start-card-title">
            <span className="start-card-name">{port.label || shortPort(port.name)}</span>
          </div>
          <div className="start-card-sub">
            {[shortPort(port.name), card.error ? null : t("start.card.noAnswer")].filter(Boolean).join(" · ")}
          </div>
        </div>
        {busy ? <ConnectionChip state="connecting" /> : null}
        {choosing ? null : (
          <button
            type="button"
            className="btn start-card-action"
            disabled={busy}
            onClick={() => {
              onClearError();
              setChoosing(true);
            }}
          >
            {t("start.card.choose")}
          </button>
        )}
      </div>
      {choosing ? (
        <div className="start-choose">
          <label className="label" htmlFor={`model-${port.name}`}>
            {t("start.card.chooseLabel")}
          </label>
          <div className="start-choose-row">
            <select
              id={`model-${port.name}`}
              className="select grow"
              value={choice}
              disabled={busy}
              onChange={(e) => setPicked(e.target.value)}
            >
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn primary"
              disabled={busy || !chosen}
              onClick={() => {
                if (!chosen) return;
                onConnect(() =>
                  api.quickConnect({ type: "serial", port: port.name, baud: chosen.baud }, chosen.id),
                );
              }}
            >
              {busy ? <Spinner /> : null}
              {t("common.connect")}
            </button>
            <button type="button" className="btn ghost" disabled={busy} onClick={() => setChoosing(false)}>
              {t("common.cancel")}
            </button>
          </div>
        </div>
      ) : null}
      {shownError ? (
        <ErrorNote
          error={shownError}
          actions={
            card.error && !error ? (
              <button type="button" className="ui-link" onClick={onRescan}>
                {t("common.retry")}
              </button>
            ) : undefined
          }
        />
      ) : null}
    </article>
  );
}
