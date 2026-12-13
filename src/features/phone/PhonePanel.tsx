// The Phone panel (roadmap stage 39): a phone tracked in space over a printed Delta X sheet.
// Scan the QR code with the phone; the panel shows the phone in 3D, how far it moved and
// turned from its zero, teaches the phone's camera, and lets the phone move a robot's tool
// while the button on the phone is held and the switch here is on (off whenever the panel
// opens). Esc is STOP as everywhere, and also turns the switch off. OWNER: ui-phone.
import {
  IconCamera,
  IconDeviceMobile,
  IconFocus2,
  IconHandFinger,
  IconPlugConnectedX,
  IconPrinter,
  IconRefresh,
  IconTarget,
} from "@tabler/icons-react";
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../../api";
import type { RemoteStatus } from "../../api/types";
import { NumberField } from "../../components/NumberField";
import { Segmented } from "../../components/Segmented";
import { Spinner } from "../../components/Spinner";
import { controlBlock, deviceBlock, motionBlock } from "../../panels/control/guard";
import { Switch } from "../ui/controls";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { length, sub, TEACH_NEED, turnFrom, BOX_MM, TURN_MAX_DEG, type SheetTurn } from "./motion";
import { onTaught, phoneLink, usePhone } from "./phoneLink";
import { usePhoneDrive } from "./usePhoneDrive";
import "./phone.css";

const PhoneView3D = lazy(() => import("./PhoneView3D"));

const fmt = (v: number, d = 1) => (Math.abs(v) < 0.05 ? 0 : v).toFixed(d);

export function PhonePanel(_props: PanelProps) {
  const t = useT();
  const s = usePhone();
  const [door, setDoor] = useState<RemoteStatus | null>(null);
  const [which, setWhich] = useState(0);

  // Open a link when the panel first shows, and say when a camera was taught.
  useEffect(() => {
    if (usePhone.getState().status === "closed") void phoneLink.open();
    void api.remoteStatus().then(setDoor, () => {});
    onTaught((c) => ui.toast("success", t("phone.teach.done"), t("phone.teach.doneDetail", { rms: c.rmsPx.toFixed(2), n: c.pictures })));
    return () => onTaught(null);
  }, [t]);

  const openDoor = async () => {
    try {
      setDoor(await api.remoteSetEnabled(true));
      await phoneLink.open();
    } catch (e) {
      ui.toastError(e);
    }
  };

  const links = s.link?.links ?? [];
  const link = links[Math.min(which, links.length - 1)] ?? null;
  const connected = s.status === "connected";
  const camera = s.phone ? s.cameras.find((c) => c.phone === s.phone!.id && c.width === s.pose?.width && c.height === s.pose?.height) : null;

  return (
    <div className="phone-panel">
      <header className="phone-bar">
        <span className={`chip ${connected ? (s.tracking ? "ok" : "warn") : s.status === "waiting" ? "accent" : ""}`}>
          <IconDeviceMobile size={14} aria-hidden />
          {connected
            ? s.tracking
              ? t(s.source === "ar" ? "phone.status.trackingAr" : "phone.status.tracking", { name: s.phone?.name ?? t("phone.aPhone") })
              : t(s.source === "ar" ? "phone.status.lostAr" : "phone.status.noSheet", { name: s.phone?.name ?? t("phone.aPhone") })
            : t(`phone.status.${s.status}`)}
        </span>
        {connected && (
          <span className="muted small mono" title={t("phone.rate.hint")}>
            {t("phone.rate", { n: s.rate.toFixed(0) })}
            {s.pose?.found && s.pose.rmsPx != null ? ` · ${t("phone.rms", { px: s.pose.rmsPx.toFixed(2) })}` : ""}
          </span>
        )}
        <span className="grow" />
        {connected && (
          <button type="button" className="btn sm ghost" onClick={() => phoneLink.disconnect()} title={t("phone.disconnect.hint")}>
            <IconPlugConnectedX size={14} aria-hidden />
            {t("phone.disconnect")}
          </button>
        )}
        {!connected && s.status !== "closed" && (
          <button type="button" className="btn sm ghost" onClick={() => void phoneLink.open()} title={t("phone.newCode.hint")}>
            <IconRefresh size={14} aria-hidden />
            {t("phone.newCode")}
          </button>
        )}
      </header>

      {s.error && <div className="phone-error small">{s.error}</div>}

      {!connected ? (
        <Waiting
          door={door}
          link={link}
          links={links.map((l) => l.door)}
          which={which}
          onWhich={setWhich}
          onOpenDoor={openDoor}
          opening={s.status === "opening"}
        />
      ) : (
        <div className="phone-live">
          <div className="phone-stage">
            <Suspense fallback={<div className="phone-3d placeholder"><Spinner /></div>}>
              <PhoneView3D fitLabel={t("phone.fit")} />
            </Suspense>
            {!s.tracking && (
              <div className="phone-stage-note">
                {s.source === "ar" ? t("phone.lostAr") : s.pose?.found === false ? t("phone.noSheet") : t("phone.waitingPicture")}
              </div>
            )}
          </div>
          <div className="phone-side">
            <Readout />
            {s.source !== "ar" && <CameraCard taught={!!camera} rms={camera?.rmsPx ?? null} />}
            <DriveCard />
          </div>
        </div>
      )}
    </div>
  );
}

function Waiting(props: {
  door: RemoteStatus | null;
  link: { url: string; door: string; qrSvg: string } | null;
  links: string[];
  which: number;
  onWhich(i: number): void;
  onOpenDoor(): void;
  opening: boolean;
}) {
  const t = useT();
  const square = usePhone((s) => s.squareMm);
  const doorClosed = props.door != null && !props.door.running;
  const qr = useMemo(() => (props.link ? `data:image/svg+xml;utf8,${encodeURIComponent(props.link.qrSvg)}` : null), [props.link]);
  return (
    <div className="phone-waiting">
      <div className="card phone-qr-card">
        {doorClosed || (!props.opening && !props.link) ? (
          <div className="phone-door">
            <strong>{t("phone.door.closed")}</strong>
            <p className="muted small">{t("phone.door.closedHint")}</p>
            <button type="button" className="btn primary" onClick={props.onOpenDoor}>
              {t("phone.door.open")}
            </button>
          </div>
        ) : props.link && qr ? (
          <>
            <img className="phone-qr" src={qr} alt={t("phone.qr.alt")} />
            <div className="phone-qr-text">
              <strong>{t("phone.qr.title")}</strong>
              <ol className="small phone-steps">
                <li>{t("phone.qr.step1")}</li>
                <li>{t("phone.qr.step2")}</li>
                <li>{t("phone.qr.step3")}</li>
              </ol>
              {props.links.length > 1 && (
                <label className="field">
                  <span className="label">{t("phone.qr.network")}</span>
                  <select className="select" value={props.which} onChange={(e) => props.onWhich(Number(e.target.value))}>
                    {props.links.map((d, i) => (
                      <option key={d} value={i}>
                        {d}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              <span className="faint small mono phone-url" title={props.link.url}>
                {props.link.door}
              </span>
            </div>
          </>
        ) : (
          <Spinner />
        )}
      </div>
      <div className="card phone-sheet-card">
        <strong>{t("phone.sheet.title")}</strong>
        <p className="muted small">{t("phone.sheet.hint")}</p>
        <div className="row phone-sheet-row">
          <label className="field">
            <span className="label">{t("phone.sheet.square")}</span>
            <NumberField
              value={square}
              min={2}
              max={200}
              unit="mm"
              width="96px"
              label={t("phone.sheet.square")}
              onChange={(v) => v != null && v >= 2 && v <= 200 && phoneLink.setSquare(v)}
            />
          </label>
          <button
            type="button"
            className="btn"
            disabled={!props.link}
            onClick={() => props.link && void api.openExternal(`${props.link.door.replace(/\/$/, "")}/phone/sheet.svg?square=${square}`).catch(ui.toastError)}
          >
            <IconPrinter size={14} aria-hidden />
            {t("phone.sheet.print")}
          </button>
        </div>
      </div>
    </div>
  );
}

function Readout() {
  const t = useT();
  const pose = usePhone((s) => s.pose);
  const zero = usePhone((s) => s.zero);
  const ar = usePhone((s) => s.source === "ar");
  const at = pose?.found ? pose.position : null;
  const d = at && zero ? sub(at, zero.position) : null;
  const turn = pose?.found && pose.rotation && zero ? turnFrom(zero.rotation, pose.rotation) : null;
  return (
    <section className="card phone-card">
      <div className="phone-card-head">
        <strong>{t("phone.move.title")}</strong>
        <button type="button" className="btn sm" onClick={() => phoneLink.setZero()} disabled={!at} title={t("phone.zero.hint")}>
          <IconTarget size={14} aria-hidden />
          {t("phone.zero")}
        </button>
      </div>
      <div className="phone-grid">
        {(["X", "Y", "Z"] as const).map((axis, i) => (
          <div key={axis} className="phone-num">
            <span className="label">Δ{axis}</span>
            <span className="mono">{d ? fmt(d[i]) : "—"}</span>
          </div>
        ))}
        <div className="phone-num">
          <span className="label">{t("phone.move.distance")}</span>
          <span className="mono">{d ? fmt(length(d)) : "—"}</span>
        </div>
        {(["X", "Y", "Z"] as const).map((axis, i) => (
          <div key={`r${axis}`} className="phone-num">
            <span className="label">R{axis}</span>
            <span className="mono">{turn ? `${fmt(turn[i])}°` : "—"}</span>
          </div>
        ))}
        {!ar && (
          <div className="phone-num">
            <span className="label">{t("phone.move.height")}</span>
            <span className="mono">{at ? fmt(at[2]) : "—"}</span>
          </div>
        )}
      </div>
      <p className="faint small">{t(ar ? "phone.move.hintAr" : "phone.move.hint")}</p>
    </section>
  );
}

function CameraCard({ taught, rms }: { taught: boolean; rms: number | null }) {
  const t = useT();
  const teach = usePhone((s) => s.teach);
  const teaching = usePhone((s) => s.teaching);
  const phone = usePhone((s) => s.phone);
  return (
    <section className="card phone-card">
      <div className="phone-card-head">
        <strong>{t("phone.camera.title")}</strong>
        <span className={`chip ${taught ? "ok" : "warn"}`} title={taught ? t("phone.camera.taughtHint") : t("phone.camera.guessHint")}>
          {taught ? t("phone.camera.taught", { rms: rms?.toFixed(2) ?? "?" }) : t("phone.camera.guess")}
        </span>
      </div>
      {teaching ? (
        <p className="small row">
          <Spinner /> {t("phone.teach.working")}
        </p>
      ) : teach ? (
        <>
          <div className="phone-progress" aria-label={t("phone.teach.progress", { n: teach.pictures.length, need: TEACH_NEED })}>
            <span style={{ width: `${(teach.pictures.length / TEACH_NEED) * 100}%` }} />
          </div>
          <p className="small">{t("phone.teach.progress", { n: teach.pictures.length, need: TEACH_NEED })}</p>
          <p className="muted small">{t("phone.teach.how")}</p>
          <button type="button" className="btn sm" onClick={() => phoneLink.teachCancel()}>
            {t("phone.teach.cancel")}
          </button>
        </>
      ) : (
        <div className="row phone-card-actions">
          <button type="button" className="btn sm" onClick={() => phoneLink.teachStart()}>
            <IconCamera size={14} aria-hidden />
            {taught ? t("phone.teach.again") : t("phone.teach.start")}
          </button>
          {taught && phone && (
            <button type="button" className="btn sm ghost" onClick={() => void phoneLink.forgetCamera(phone.id).catch(ui.toastError)}>
              {t("phone.teach.forget")}
            </button>
          )}
        </div>
      )}
    </section>
  );
}

const TURNS: SheetTurn[] = [0, 90, 180, 270];

function DriveCard() {
  const t = useT();
  const devices = useDevices();
  const cell = useApp((s) => s.cell);
  const settings = useApp((s) => s.settings);
  const active = useUi((s) => s.activeDevice);
  const robots = devices.filter((d) => d.config.kind === "robot");
  const [chosen, setChosen] = useState<string | null>(null);
  const device = robots.find((d) => d.config.id === chosen) ?? robots.find((d) => d.config.id === active) ?? robots[0] ?? null;
  const robot = device?.state.robot ?? null;
  // Off whenever the panel opens: moving a robot by hand is switched on at the computer.
  const [on, setOn] = useState(false);
  const [scale, setScale] = useState<"1" | "0.5" | "0.25">("0.5");
  const [turn, setTurn] = useState<SheetTurn>(0);
  const [feed, setFeed] = useState<number | null>(50);
  // The tool's direction can follow too on a robot that reports one (an arm).
  const [follows, setFollows] = useState<"move" | "turn">("move");
  const turns = robot?.position?.w != null && robot.position.u != null && robot.position.v != null;
  const hold = usePhone((s) => s.hold);
  const tracking = usePhone((s) => s.tracking);
  const ar = usePhone((s) => s.source === "ar");
  const teach = usePhone((s) => s.teach);

  const block = device && cell ? motionBlock(controlBlock(deviceBlock(device, cell), robot?.stopped ?? false), robot?.homed ?? "unknown", settings?.safety.requireHome ?? true) : null;
  const blocked = !device ? t("phone.drive.noRobot") : block ? t(`control.block.${block}`) : !robot?.position ? t("control.positionUnknown") : teach ? t("phone.drive.teaching") : null;
  const drive = usePhoneDrive({
    device: device?.config.id ?? null,
    on,
    blocked,
    position: robot?.position ?? null,
    scale: Number(scale),
    turn,
    feed: feed ?? 50,
    turnTool: turns && follows === "turn",
  });

  // Esc is STOP everywhere (the app stops every device); here it also turns the switch off.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOn(false);
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, []);
  // A robot that stops being movable turns the switch off: it is switched on again by hand.
  const wasBlocked = useRef(blocked);
  useEffect(() => {
    if (blocked && !wasBlocked.current) setOn(false);
    wasBlocked.current = blocked;
  }, [blocked]);

  // Tell the phone what to show, a few times a second at most.
  const zero = usePhone((s) => s.zero);
  const pose = usePhone((s) => s.pose);
  const sent = useRef(0);
  useEffect(() => {
    const now = performance.now();
    if (now - sent.current < 150 && drive.moving) return;
    sent.current = now;
    const d = pose?.found && pose.position && zero ? sub(pose.position, zero.position) : null;
    phoneLink.say({
      robot: device?.config.name ?? null,
      armed: on && !blocked && !drive.ended,
      moving: drive.moving,
      reason: on ? (blocked ?? (drive.ended ? t("phone.drive.ended") : null)) : t("phone.drive.offOnPhone"),
      teach: teach ? { count: teach.pictures.length, need: TEACH_NEED } : null,
      delta: d,
    });
  }, [device, on, blocked, drive.moving, drive.ended, teach, pose, zero, t]);

  const state = !on
    ? t("phone.drive.off")
    : blocked
      ? blocked
      : drive.ended
        ? t("phone.drive.ended")
        : drive.moving
        ? drive.atEdge
          ? t("phone.drive.atEdge", { mm: BOX_MM })
          : drive.atTurnEdge
            ? t("phone.drive.atTurnEdge", { deg: TURN_MAX_DEG })
            : t("phone.drive.moving")
        : !tracking
          ? t(ar ? "phone.drive.lostAr" : "phone.drive.noSheet")
          : hold
            ? t("phone.drive.starting")
            : t("phone.drive.ready");

  return (
    <section className={`card phone-card phone-drive${on && !blocked ? " is-armed" : ""}${drive.moving ? " is-moving" : ""}`}>
      <div className="phone-card-head">
        <strong>{t("phone.drive.title")}</strong>
        <Switch checked={on} onChange={setOn} label={t("phone.drive.switch")} warn disabled={!device} />
      </div>
      <label className="field">
        <span className="label">{t("phone.drive.robot")}</span>
        <select className="select" value={device?.config.id ?? ""} onChange={(e) => setChosen(e.target.value)} disabled={robots.length === 0}>
          {robots.length === 0 && <option value="">{t("phone.drive.noRobot")}</option>}
          {robots.map((d) => (
            <option key={d.config.id} value={d.config.id}>
              {d.config.name}
            </option>
          ))}
        </select>
      </label>
      <div className="phone-drive-row">
        <div className="field">
          <span className="label">{t("phone.drive.scale")}</span>
          <Segmented
            label={t("phone.drive.scale")}
            value={scale}
            onChange={setScale}
            options={[
              { value: "1", label: "1:1" },
              { value: "0.5", label: "1:2" },
              { value: "0.25", label: "1:4" },
            ]}
          />
        </div>
        <div className="field">
          <span className="label">{t("phone.drive.speed")}</span>
          <NumberField value={feed} onChange={setFeed} min={1} max={300} unit="mm/s" width="96px" label={t("phone.drive.speed")} />
        </div>
      </div>
      {turns && (
        <div className="field">
          <span className="label" title={t("phone.drive.followHint", { deg: TURN_MAX_DEG })}>
            {t("phone.drive.follow")}
          </span>
          <Segmented
            label={t("phone.drive.follow")}
            value={follows}
            onChange={setFollows}
            options={[
              { value: "move", label: t("phone.drive.followMove") },
              { value: "turn", label: t("phone.drive.followTurn") },
            ]}
          />
        </div>
      )}
      <div className="field">
        <span className="label" title={t(ar ? "phone.drive.turnHintAr" : "phone.drive.turnHint")}>
          {t(ar ? "phone.drive.turnAr" : "phone.drive.turn")}
        </span>
        <Segmented label={t(ar ? "phone.drive.turnAr" : "phone.drive.turn")} value={turn} onChange={setTurn} options={TURNS.map((v) => ({ value: v, label: `${v}°` }))} />
      </div>
      <div className="phone-drive-state" role="status">
        {drive.moving ? <IconFocus2 size={16} aria-hidden /> : <IconHandFinger size={16} aria-hidden />}
        <span>{state}</span>
      </div>
      <p className="faint small">{t("phone.drive.hint", { mm: BOX_MM })}</p>
    </section>
  );
}
