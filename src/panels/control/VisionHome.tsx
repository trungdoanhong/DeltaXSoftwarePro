// A local simulation review only. No Home, jog, console or device write API.
import { IconCamera, IconCube, IconDownload, IconFocus2, IconPlayerPause, IconPlayerPlay, IconRefresh } from "@tabler/icons-react";
import { lazy, Suspense, useEffect, useState } from "react";
import { api, hasCode, isTauri, type DeviceInfo, type HomeObservation, type HomeView, type ProfileInfo } from "../../api";
import { Spinner } from "../../components/Spinner";
import { formatCoord } from "../../components/format";
import { Dialog } from "../../features/ui/Dialog";
import { useT } from "../../i18n";
import { useReveal } from "./navigation";
import { HomeBoards } from "./HomeBoards";
import { defaults, type HomeSettings } from "./homePrint";
import { BOUND, review } from "./homeReview";
import "./VisionHome.css";

const Robot = lazy(() => import("../../features/robot3d/Robot3DView"));
const noPoints: [] = [];
const views: HomeView[] = ["example", "live", "straight", "obscured"];
type Props = { device: DeviceInfo; profile: ProfileInfo };

export function VisionHome(props: Props) {
  const [settings, setSettings] = useState(defaults);
  const [open, setOpen] = useState(false);
  const reveal = useReveal(props.device.config.id, "recovery");
  useEffect(() => {
    if (reveal) setOpen(true);
  }, [reveal]);
  const t = useT();
  return (
    <>
      <button type="button" className="btn" onClick={() => setOpen(true)}>
        <IconFocus2 size={16} aria-hidden />{t("vh.title")}
      </button>
      {open && <Recovery {...props} settings={settings} change={setSettings} close={() => setOpen(false)} />}
    </>
  );
}

function Recovery({ device, profile, close, settings, change }: Props & {
  close(): void;
  settings: HomeSettings;
  change(next: HomeSettings): void;
}) {
  const [printing, setPrinting] = useState(false);
  const { squares } = settings;
  const t = useT();
  const [view, setView] = useState<HomeView>("example");
  const [attempt, setAttempt] = useState(0);
  const [held, setHeld] = useState(false);
  const [frame, setFrame] = useState<HomeObservation | null>(null);
  const [error, setError] = useState<"vh.failed" | "vh.noReplay" | null>(null);
  const [selected, setSelected] = useState(0);
  const [bounded, setBounded] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const id = device.config.id;
  const live = view === "live" && !held;

  // One request at a time. A late frame cannot replace the frozen review,
  // another source or another device's snapshot.
  useEffect(() => {
    if (held || printing) return;
    let active = true;
    let timer: number;
    async function read() {
      if (!active) return;
      try {
        const next = await api.visionHome(id, view, squares);
        if (!active) return;
        setFrame(next);
        if (view === "live") timer = window.setTimeout(read, 450);
      } catch (e) {
        if (active) {
          setFrame(null);
          setError(!isTauri && hasCode(e, "unsupported") ? "vh.noReplay" : "vh.failed");
        }
      }
    }
    queueMicrotask(read);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [id, view, attempt, held, printing, squares]);

  function restart(source: HomeView) {
    setView(source);
    setFrame(null);
    setError(null);
    setSelected(0);
    setBounded(false);
    setConfirmed(false);
    setHeld(false);
    setAttempt((n) => n + 1);
  }

  const result = frame && review(frame, bounded, selected);
  const preview = result?.preview;
  const [x, y, z, w, u, v] = frame?.flange ?? [];
  const allowed = !live && result?.unique;
  const reason = !frame ? "" : frame.quality !== "measured" ? frame.quality
    : live ? "freeze" : !preview ? "unreachable" : confirmed ? "confirmed"
    : allowed ? "unique" : "ambiguous";

  return (
    <Dialog open width={960} onClose={close} className="vh"
      title={<>{t("vh.title")} <span className="chip">{t("common.simulated")}</span></>}
      footer={<>
        <span className="ws-foot-note">{t("vh.readOnly")}</span>
        <button type="button" className="btn" onClick={close}>{t("common.close")}</button>
        <button type="button" className="btn primary" disabled={!allowed || confirmed} onClick={() => setConfirmed(true)}>
          {t(confirmed ? "vh.done" : "vh.confirm")}
        </button>
      </>}>
      <div className="vh-toolbar">
        <label>{t("vh.source")}
          <select className="input" value={view} onChange={(e) => restart(e.target.value as HomeView)}>
            {views.map((key) => <option key={key} value={key}>{t(`vh.view.${key}`)}</option>)}
          </select>
        </label>
        {view === "live" && !error ? (
          <button type="button" className="btn" disabled={!frame || (live && frame.quality === "moving")}
            onClick={() => held ? restart(view) : setHeld(true)}>
            {held ? <IconPlayerPlay size={15} /> : <IconPlayerPause size={15} />}
            {t(held ? "vh.resume" : "vh.hold")}
          </button>
        ) : (
          <button type="button" className="btn" disabled={error === "vh.noReplay" || (!frame && !error)} onClick={() => restart(view)}>
            <IconRefresh size={15} />{t("vh.reset")}
          </button>
        )}
        <button type="button" className="btn" onClick={() => setPrinting(true)}>
          <IconDownload size={15} aria-hidden />{t("vh.print.title")}
        </button>
        <span className="vh-device">{device.config.name}</span>
      </div>
      {printing && <HomeBoards device={id} settings={settings} close={() => setPrinting(false)}
        change={(next) => {
          if (next.squares.base !== squares.base || next.squares.wrist !== squares.wrist) restart(view);
          change(next);
        }} />}
      {!frame || !result ? (
        <div role="status" className="vh-empty">{!error && <Spinner />}{t(error ?? "vh.loading")}</div>
      ) : (
        <>
          <div className="vh-views">
            <section>
              <h3><IconCamera size={16} />{t("vh.camera")}
                {frame.rmsPx != null && <span>RMS {formatCoord(frame.rmsPx, 2)} px</span>}
              </h3>
              <Picture frame={frame} />
            </section>
            <section>
              <h3><IconCube size={16} />{t("vh.preview")}
                {preview && <span>{t("vh.branch", { n: preview.index + 1 })}</span>}
              </h3>
              {preview ? (
                <Suspense fallback={<div className="vh-empty"><Spinner /></div>}>
                  <Robot profile={profile.id} profileName={profile.name} geometry={profile.geometry ?? null}
                    joints={preview.q} pos={{ x, y, z, w, u, v }} still ws={null} points={noPoints} axes={profile.axes} />
                </Suspense>
              ) : <div className="vh-empty">{t("vh.noPose")}</div>}
            </section>
          </div>
          <div className="vh-summary">
            <strong>{t("vh.count", { n: result.choices.length, total: frame.candidates.length })}</strong>
            <label><input type="checkbox" checked={bounded} disabled={live || frame.quality !== "measured"}
              onChange={(e) => { setBounded(e.target.checked); setConfirmed(false); }} />
              {t("vh.bound", { deg: BOUND })}
            </label>
          </div>
          <div className="vh-status" data-ok={!!allowed} role="status">{t(`vh.status.${reason}`)}</div>
          {frame.quality === "measured" && (
            <div className="vh-scroll">
              <div role="radiogroup" aria-label={t("vh.preview")} className="vh-table">
                <div className="vh-row vh-head">
                  <span>{t("vh.joints")}</span>{[1, 2, 3, 4, 5, 6].map((i) => <span key={i}>J{i}</span>)}
                </div>
                <div className="vh-row"><span>{t("vh.readings")}</span><Angles q={frame.reported} /></div>
                {result.choices.map(({ index, q }) => (
                  <label key={index} className="vh-row" data-selected={preview?.index === index}>
                    <span><input type="radio" name="vh-branch" checked={preview?.index === index}
                      onChange={() => setSelected(index)} />{t("vh.branch", { n: index + 1 })}</span>
                    <Angles q={q} />
                  </label>
                ))}
                {allowed && preview && <div className="vh-row vh-delta"><span>{t("vh.delta")}</span><Angles q={preview.delta} /></div>}
              </div>
            </div>
          )}
        </>
      )}
    </Dialog>
  );
}

function Angles({ q }: { q: number[] }) {
  return q.map((angle, i) => <span key={i} data-axis={`J${i + 1}`}>{formatCoord(angle, 2)}</span>);
}

function Picture({ frame }: { frame: HomeObservation }) {
  const t = useT();
  const [width, height] = frame.size;
  return (
    <div className="vh-image">
      <img src={`data:image/jpeg;base64,${frame.jpeg}`} alt={t("vh.camera")} />
      <svg viewBox={`0 0 ${width} ${height}`} aria-hidden>
        {frame.boards.map((board, i) => (
          <g key={i}>
            {board.map(([cx, cy], j) => <circle key={j} cx={cx} cy={cy} r={6} />)}
          </g>
        ))}
      </svg>
      {frame.boards.length === 2 && (
        <div className="vh-key">
          <span>{t("vh.base", { n: frame.boards[0].length })}</span>
          <span>{t("vh.wrist", { n: frame.boards[1].length })}</span>
        </div>
      )}
    </div>
  );
}
