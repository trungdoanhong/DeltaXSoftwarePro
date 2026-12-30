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
import type { Card } from "./cards";
import { detectedConnection, scanTarget, unmatchedText } from "../../components/detectedConnection";
import { ModelSelect } from "../../components/ModelSelect";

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
    await api.updateDevice({ ...device.config, link: { ...link, port: port.name, baud: card.movedBaud ?? link.baud } });
  }
  return api.connectDevice(device.config.id);
}

export function DeviceCard({ card, profiles, busy, error, onConnect, onClearError, onRescan }: Props) {
  const t = useT();
  const [choosing, setChoosing] = useState(false);
  const [picked, setPicked] = useState("");
  const failureText = (failure: ApiError) =>
    failure.code === "notRecognized" ? t("device.add.unverified") : undefined;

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
                card.unplugged && !card.displaced ? t("start.card.unplugged") : null,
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
              disabled={connecting || card.displaced || !!card.unmatched}
              onClick={() => onConnect(() => connectCard(card))}
            >
              {connecting ? <Spinner /> : null}
              {t("common.connect")}
            </button>
          )}
        </div>
        {card.unmatched ? (
          <div className="ws-field-error" role="alert">{unmatchedText(card.unmatched, t)}</div>
        ) : card.displaced ? (
          <div className="ws-field-error" role="alert">{t("start.card.displaced")}</div>
        ) : shownError ? (
          <ErrorNote error={shownError} text={device.config.link.type === "serial" ? failureText(shownError) : undefined} />
        ) : null}
      </article>
    );
  }

  if (card.type === "detected") {
    const { row, profile } = card;
    const { port, probe } = row;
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
                probe?.identity.firmware ? t("start.card.firmware", { version: probe.identity.firmware }) : null,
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
            onClick={() => onConnect(() => api.quickConnect(...scanTarget(row, profile)))}
          >
            {busy ? <Spinner /> : null}
            {t("common.connect")}
          </button>
        </div>
        {error ? <ErrorNote error={error} text={failureText(error)} /> : null}
      </article>
    );
  }

  const { row } = card;
  const { port, probe } = row;
  const { choices, selected, unmatched } = detectedConnection(row, undefined, profiles, picked);
  const showPicker = !unmatched && (choosing || !!probe);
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
            {[shortPort(port.name), card.error || probe ? null : t("start.card.noAnswer")].filter(Boolean).join(" · ")}
          </div>
        </div>
        {busy ? <ConnectionChip state="connecting" /> : null}
        {showPicker || unmatched ? null : (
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
      {unmatched && probe ? (
        <div className="ws-field-error" role="alert">{unmatchedText(probe, t)}</div>
      ) : showPicker ? (
        <div className="start-choose">
          <label className="label" htmlFor={`model-${port.name}`}>
            {probe ? t("device.add.partial", { kind: t(`kind.${probe.kind}`) }) : t("start.card.chooseLabel")}
          </label>
          <div className="start-choose-row">
            <ModelSelect
              id={`model-${port.name}`}
              className="grow"
              profiles={choices}
              value={selected?.id ?? ""}
              placeholder={t("device.add.model.choose")}
              disabled={busy}
              onChange={(next) => {
                onClearError();
                setPicked(next);
              }}
            />
            <button
              type="button"
              className="btn primary"
              disabled={busy || !selected}
              onClick={() => {
                if (selected) onConnect(() => api.quickConnect(...scanTarget(row, selected)));
              }}
            >
              {busy ? <Spinner /> : null}
              {t("common.connect")}
            </button>
            {!probe && (
              <button type="button" className="btn ghost" disabled={busy} onClick={() => setChoosing(false)}>
                {t("common.cancel")}
              </button>
            )}
          </div>
        </div>
      ) : null}
      {shownError ? (
        <ErrorNote
          error={shownError}
          text={failureText(shownError)}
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
