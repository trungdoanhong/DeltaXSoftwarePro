// Settings → Access: the engineer password (what turns an operator into an engineer) and
// the remote door (the same interface in a browser on the cell's network): its switch,
// the addresses to type, pairing a browser with a code, and the browsers that are paired.
// OWNER: ui-access.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { errorText } from "../../components/format";
import { IconAlertTriangle, IconDeviceMobile, IconKey, IconShieldLock, IconTrash } from "@tabler/icons-react";
import { api, remoteSession } from "../../api";
import { hasCode, toApiError } from "../../api/errors";
import type { DeviceGrant, PairedDevice, PairingCode, RemoteStatus } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { CopyButton, Group, Row } from "../settings/parts";
import { CommitNumber } from "../../components/NumberField";
import { LIMITS } from "../settings/limits";
import { Switch } from "../../components/Switch";
import { Dialog } from "../../components/Dialog";
import { access, useAccess } from "./accessStore";
import { DoorConfirm } from "./DoorConfirm";
import { codeInGroups, PASSWORD_CHARS, passwordProblem, timeLeft, whenText } from "./model";
import { RightsDialog } from "./RightsDialog";
import "./access.css";

/** How often the door's state is read while this page is open (it sends no events). */
const POLL_MS = 3000;

export function AccessSection() {
  const t = useT();
  return (
    <>
      <h3 className="set-h">{t("settings.access")}</h3>
      <p className="set-p">{t("access.intro")}</p>
      <PasswordGroup />
      <DoorGroup />
    </>
  );
}

// ───────────── the engineer password ─────────────

function PasswordGroup() {
  const t = useT();
  const status = useAccess((s) => s.status);
  const hasPassword = status?.hasPassword ?? false;
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [again, setAgain] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);
  const ids = { current: useId(), next: useId(), again: useId(), error: useId() };

  const reset = () => {
    setCurrent("");
    setNext("");
    setAgain("");
  };

  const apply = async (password: string | null): Promise<boolean> => {
    setBusy(true);
    setError(null);
    try {
      access.set(await api.accessSetPassword(hasPassword ? current : null, password));
      reset();
      ui.toast("success", t(password === null ? "access.password.removed" : hasPassword ? "access.password.changed" : "access.password.saved"));
      return true;
    } catch (e) {
      setError(
        hasCode(e, "permissionDenied")
          ? t("access.password.wrongCurrent")
          : hasCode(e, "busy")
            ? t("access.tries")
            : errorText(toApiError(e), t),
      );
      return false;
    } finally {
      setBusy(false);
    }
  };

  const problem = passwordProblem(next, again);
  const ready = problem === null && (!hasPassword || current !== "");

  return (
    <Group title={t("access.password")}>
      <Row label={t("access.password.state")} hint={t(hasPassword ? "access.password.set.hint" : "access.password.unset.hint")}>
        <span className={`set-status ${hasPassword ? "is-running" : ""}`}>
          <span className="set-status-dot" aria-hidden />
          {t(hasPassword ? "access.password.set" : "access.password.unset")}
        </span>
      </Row>
      <form
        className="acc-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (ready && !busy) void apply(next);
        }}
      >
        {hasPassword && (
          <div className="acc-field">
            <label htmlFor={ids.current}>{t("access.password.current")}</label>
            <input
              id={ids.current}
              className="input"
              type="password"
              autoComplete="current-password"
              value={current}
              disabled={busy}
              onChange={(e) => {
                setCurrent(e.target.value);
                setError(null);
              }}
            />
          </div>
        )}
        <div className="acc-field">
          <label htmlFor={ids.next}>{t(hasPassword ? "access.password.new" : "access.password.choose")}</label>
          <input
            id={ids.next}
            className="input"
            type="password"
            autoComplete="new-password"
            maxLength={PASSWORD_CHARS.max}
            value={next}
            disabled={busy}
            aria-describedby={error || (next && problem) ? ids.error : undefined}
            onChange={(e) => {
              setNext(e.target.value);
              setError(null);
            }}
          />
        </div>
        <div className="acc-field">
          <label htmlFor={ids.again}>{t("access.password.again")}</label>
          <input
            id={ids.again}
            className="input"
            type="password"
            autoComplete="new-password"
            maxLength={PASSWORD_CHARS.max}
            value={again}
            disabled={busy}
            onChange={(e) => {
              setAgain(e.target.value);
              setError(null);
            }}
          />
        </div>
        {(error || (next !== "" && again !== "" && problem)) && (
          <div className="ws-field-error" id={ids.error} role="alert">
            {error ?? t(`access.password.problem.${problem}`, PASSWORD_CHARS)}
          </div>
        )}
        <div className="acc-actions">
          <button type="submit" className="btn primary" disabled={busy || !ready}>
            {t(hasPassword ? "access.password.change" : "access.password.save")}
          </button>
          {hasPassword && (
            <button type="button" className="btn" disabled={busy || current === ""} onClick={() => setRemoving(true)}>
              {t("access.password.remove")}
            </button>
          )}
        </div>
      </form>
      <div className="ws-note set-note">
        <IconShieldLock size={16} aria-hidden />
        <div>{t("access.password.note")}</div>
      </div>

      <Dialog
        open={removing}
        title={t("access.password.remove")}
        onClose={() => setRemoving(false)}
        strict
        busy={busy}
        footer={
          <>
            <button type="button" className="btn" data-autofocus onClick={() => setRemoving(false)} disabled={busy}>
              {t("common.cancel")}
            </button>
            <button type="button" className="btn danger" disabled={busy} onClick={() => void apply(null).then(() => setRemoving(false))}>
              {t("access.password.remove")}
            </button>
          </>
        }
      >
        <p>{t("access.password.remove.body")}</p>
      </Dialog>
    </Group>
  );
}

// ───────────── the remote door ─────────────

/** The code that waits: a picture for the phone's camera, and the digits to type without one. */
function PairingCard({ pairing, now }: { pairing: PairingCode; now: number }) {
  const t = useT();
  const id = useId();
  const [chosen, setChosen] = useState<string | null>(null);
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => card.current?.scrollIntoView({ block: "nearest" }), []);
  const link = pairing.links.find((l) => l.url === chosen) ?? pairing.links[0];
  return (
    <div className="acc-code" ref={card}>
      {link && <img className="acc-code-qr" alt={t("access.pairing.qr", { url: link.url })} src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(link.qrSvg)}`} />}
      <div className="acc-code-text">
        {link && <div>{t("access.pairing.scan")}</div>}
        {pairing.links.length > 1 && (
          <div className="acc-code-net">
            <label className="set-row-hint" htmlFor={id}>{t("access.pairing.net")}</label>
            <select id={id} className="select" value={link.url} onChange={(e) => setChosen(e.target.value)}>
              {pairing.links.map((l) => <option key={l.url} value={l.url}>{l.url}</option>)}
            </select>
          </div>
        )}
        <div role="status">
          <span className="acc-code-digits selectable">{codeInGroups(pairing.code)}</span>
        </div>
        <span className="acc-code-left">{t("access.pairing.left", { time: timeLeft(pairing.expiresAt - now) })}</span>
      </div>
    </div>
  );
}

function DoorGroup() {
  const t = useT();
  const here = useAccess((s) => s.status);
  const atTheDoor = here?.door === "remote";
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [removing, setRemoving] = useState<PairedDevice | null>(null);
  const [rightsOf, setRightsOf] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const serial = useRef(0);

  const reload = useCallback(() => {
    const ticket = ++serial.current;
    api.remoteStatus().then(
      (next) => ticket === serial.current && setStatus(next),
      () => {},
    );
  }, []);

  useEffect(() => {
    api.remoteStatus().then(setStatus, ui.toastError);
    const poll = setInterval(reload, POLL_MS);
    const tick = setInterval(() => setNow(Date.now()), 1000);
    return () => {
      serial.current++;
      clearInterval(poll);
      clearInterval(tick);
    };
  }, [reload]);

  /** Run one `remote*` call; the answer is the new state. */
  const change = async (call: () => Promise<RemoteStatus>): Promise<boolean> => {
    setBusy(true);
    serial.current++;
    try {
      setStatus(await call());
      return true;
    } catch (e) {
      ui.toastError(e);
      return false;
    } finally {
      setBusy(false);
    }
  };

  if (!status) {
    return (
      <Group title={t("access.door")}>
        <div className="muted">{t("common.loading")}</div>
      </Group>
    );
  }

  const state = status.running ? "running" : status.lastError ? "error" : status.enabled ? "starting" : "off";
  const fixed = atTheDoor || status.headless;
  const pairing = status.pairing && status.pairing.expiresAt > now ? status.pairing : null;

  return (
    <Group title={t("access.door")}>
      <Row label={t("access.door.enable")} hint={t(status.headless ? "access.door.headless" : atTheDoor ? "access.door.atComputer" : "access.door.enable.hint")}>
        <Switch
          warn
          label={t("access.door.enable")}
          checked={status.enabled || status.headless}
          disabled={busy || fixed}
          onChange={(enabled) => {
            // Opening a door is confirmed; closing it never is.
            if (enabled) setConfirmOpen(true);
            else void change(() => api.remoteSetEnabled(false));
          }}
        />
      </Row>
      <Row label={t("access.door.status")}>
        <span className={`set-status is-${state}`}>
          <span className="set-status-dot" aria-hidden />
          {state === "error" ? t("access.door.status.error", { error: status.lastError ?? "" }) : t(`access.door.status.${state}`)}
        </span>
      </Row>
      <Row label={t("access.door.port")} hint={t("access.door.port.hint")} htmlFor="set-door-port">
        <CommitNumber
          id="set-door-port"
          value={status.port}
          {...LIMITS.port}
          integer
          disabled={busy || fixed}
          onCommit={(port) => void change(() => api.remoteSetPort(port))}
        />
      </Row>

      {status.running ? (
        <>
          <div className="set-block">
            <div className="set-row-label">{t("access.door.urls")}</div>
            <div className="set-row-hint">{t("access.door.urls.hint")}</div>
            {status.urls.length === 0 ? (
              <div className="set-empty">{t("access.door.urls.none")}</div>
            ) : (
              <ul className="acc-urls">
                {status.urls.map((url) => (
                  <li key={url}>
                    <code className="set-code selectable">{url}</code>
                    <CopyButton iconOnly text={url} label={t("access.door.urls.copy")} />
                  </li>
                ))}
              </ul>
            )}
          </div>

          <div className="set-block">
            <div className="set-block-head">
              <div>
                <div className="set-row-label">{t("access.pairing")}</div>
                <div className="set-row-hint">{t("access.pairing.hint")}</div>
              </div>
              {pairing ? (
                <button type="button" className="btn" disabled={busy} onClick={() => void change(() => api.remoteCancelPairing())}>
                  {t("common.cancel")}
                </button>
              ) : (
                <button type="button" className="btn primary" disabled={busy} onClick={() => void change(() => api.remoteStartPairing())}>
                  {t("access.pairing.start")}
                </button>
              )}
            </div>
            {pairing && <PairingCard pairing={pairing} now={now} />}
          </div>
        </>
      ) : (
        <div className="set-row-hint set-off-hint">{t("access.door.off")}</div>
      )}

      <div className="set-block">
        <div className="set-row-label">{t("access.devices")}</div>
        {status.devices.length === 0 ? (
          <div className="set-empty">{t("access.devices.none")}</div>
        ) : (
          <ul className="acc-devices">
            {status.devices.map((device) => (
              <li key={device.id}>
                <IconDeviceMobile size={16} aria-hidden />
                <div className="acc-device-text">
                  <div className="acc-device-name">
                    {device.name}
                    {atTheDoor && device.name === here?.device && <span className="chip">{t("access.devices.this")}</span>}
                  </div>
                  <div className="set-row-hint">
                    {t("access.devices.paired", { when: whenText(device.pairedAt, now, t) })}
                    {" · "}
                    {device.lastSeen === null ? t("access.devices.neverSeen") : t("access.devices.seen", { when: whenText(device.lastSeen, now, t) })}
                  </div>
                  <div className="set-row-hint">
                    {device.grants.length === 0
                      ? t("access.rights.none")
                      : t("access.rights", { list: device.grants.map((g) => t(`access.rights.${g}`)).join(" · ") })}
                  </div>
                </div>
                <button
                  type="button"
                  className="ws-icon-btn"
                  disabled={busy}
                  aria-label={t("access.rights.change", { name: device.name })}
                  title={t("access.rights.change", { name: device.name })}
                  onClick={() => setRightsOf(device.id)}
                >
                  <IconKey size={14} />
                </button>
                <button
                  type="button"
                  className="ws-icon-btn"
                  disabled={busy}
                  aria-label={t("access.devices.remove", { name: device.name })}
                  title={t("access.devices.remove", { name: device.name })}
                  onClick={() => setRemoving(device)}
                >
                  <IconTrash size={14} />
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="ws-note warn set-note">
        <IconAlertTriangle size={16} aria-hidden />
        <div>{t("access.door.warning")}</div>
      </div>
      <div className="ws-note set-note">
        <IconShieldLock size={16} aria-hidden />
        <div>{t("access.door.limits")}</div>
      </div>

      <DoorConfirm
        open={confirmOpen}
        onDone={(next) => {
          serial.current++;
          if (next) setStatus(next);
          setConfirmOpen(false);
        }}
      />

      <RightsDialog
        device={status.devices.find((d) => d.id === rightsOf) ?? null}
        other={status.devices.find((d) => d.id !== rightsOf && d.grants.length > 0) ?? null}
        busy={busy}
        onChange={(device: PairedDevice, grants: DeviceGrant[]) => void change(() => api.remoteSetGrants(device.id, grants))}
        onClose={() => setRightsOf(null)}
      />

      <Dialog
        open={removing !== null}
        title={t("access.devices.remove.title")}
        onClose={() => setRemoving(null)}
        strict
        busy={busy}
        footer={
          <>
            <button type="button" className="btn" data-autofocus onClick={() => setRemoving(null)} disabled={busy}>
              {t("common.cancel")}
            </button>
            <button
              type="button"
              className="btn danger"
              disabled={busy}
              onClick={() => {
                const device = removing;
                if (!device) return;
                // Removing the browser one sits at ends its own session.
                const session = atTheDoor && device.name === here?.device ? remoteSession : null;
                void (session
                  ? session.forget().then(() => window.location.reload(), ui.toastError)
                  : change(() => api.remoteRemoveDevice(device.id)).then(() => setRemoving(null)));
              }}
            >
              {t("access.devices.remove.yes")}
            </button>
          </>
        }
      >
        <p>{t("access.devices.remove.body", { name: removing?.name ?? "" })}</p>
      </Dialog>
    </Group>
  );
}
