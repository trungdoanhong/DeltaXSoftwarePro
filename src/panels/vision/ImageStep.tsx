// Step 1 — Image: which camera, how good its picture is, and where on it to look.
// OWNER: ui-vision.
import { IconRefresh, IconTrash } from "@tabler/icons-react";
import { useState } from "react";
import { api } from "../../api";
import type { CameraInfo, CameraSettings, Light, PracticePart, VisionFrame, VisionJob, VisionState } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { CommitNumber } from "./fields";
import { isDepthCamera, standIns, withCamera } from "./model";
import { PracticePartsField } from "./PracticeParts";

const FILE = "__file__";
const FOLDER = "__folder__";
const DEPTH_FILE = "__depth__";
const DEPTH_API = "__3d__";
const PICTURES = ["png", "jpg", "jpeg", "bmp"];
/** The most cameras a job adds to its own (as the core takes). */
const MAX_MORE_CAMERAS = 3;

interface Props {
  job: VisionJob;
  cameras: readonly CameraInfo[];
  frame: VisionFrame | null;
  drawing: boolean;
  setDrawing: (on: boolean) => void;
  saveJob: (job: VisionJob) => void;
  /** Search for cameras again (industrial ones take a moment). */
  refresh: () => void;
  searching: boolean;
  /** Exposure and gain stored for the job's camera. */
  settings: CameraSettings | undefined;
  setSettings: (settings: CameraSettings) => void;
  takeAddress: (camera: string) => void;
  /** The project's practice parts from 3D files. */
  practiceParts: readonly PracticePart[];
  /** Take over the state the core answered with when a practice part was added or removed. */
  takeState: (state: VisionState) => void;
}

export function ImageStep({ job, cameras, frame, drawing, setDrawing, saveJob, refresh, searching, settings, setSettings, takeAddress, practiceParts, takeState }: Props) {
  const t = useT();
  // A camera the job names but that is not plugged in still shows in the list.
  const known = cameras.some((c) => c.id === job.camera);
  const camera = cameras.find((c) => c.id === job.camera);
  const industrial = camera?.kind === "industrial" || /^(gige|u3v):/.test(job.camera ?? "");
  const label = (c: CameraInfo) => {
    const base = c.kind === "usb" ? c.name : `${c.name} · ${t(`vision.image.kind.${c.kind}`)}`;
    if (c.missing) return `${base} · ${t("vision.image.missing.short")}`;
    return c.offNetwork ? `${base} · ${t("vision.image.offNetwork.short")}` : base;
  };
  // The job's USB camera is not found: offer the USB cameras plugged in now.
  const instead = searching ? null : standIns(job.camera, cameras);
  // What the camera takes, once it has been opened: shown, and a value outside is not kept.
  const exposureRange = camera?.exposureRange;
  const gainRange = camera?.gainRange;
  const num = (x: number) => String(Math.round(x * 100) / 100);
  const takes = [
    exposureRange ? t("vision.image.range.exposure", { min: num(exposureRange[0]), max: num(exposureRange[1]) }) : null,
    gainRange ? t("vision.image.range.gain", { min: num(gainRange[0]), max: num(gainRange[1]) }) : null,
  ].filter(Boolean);
  const change = (patch: Partial<CameraSettings>) =>
    job.camera &&
    setSettings({
      camera: job.camera,
      exposureUs: settings?.exposureUs ?? null,
      gain: settings?.gain ?? null,
      hdr: settings?.hdr ?? false,
      simPlace: settings?.simPlace ?? null,
      simParts: settings?.simParts ?? null,
      ...patch,
    });
  // The practice table and belt hang somewhere in the practice hall, where the simulated
  // robots truly take their parts.
  const inHall = job.camera === "sim" || job.camera === "sim:belt";
  const hall = settings?.simPlace ?? null;
  const setHall = (key: "x" | "y" | "turn", value: number | null) => {
    const next = { x: hall?.x ?? 0, y: hall?.y ?? 0, turn: hall?.turn ?? 0, [key]: value ?? 0 };
    change({ simPlace: next.x === 0 && next.y === 0 && next.turn === 0 ? null : next });
  };
  const light = job.light ?? { glare: false, backlight: false };
  const setLight = (patch: Partial<Light>) => saveJob({ ...job, light: { ...light, ...patch } });
  // HDR merges three exposures around the one set: an industrial camera with an exposure,
  // or the practice cameras over shiny and clear parts.
  const practiceLight = job.camera === "sim:shiny" || job.camera === "sim:clear";
  const hdrAllowed = practiceLight || (industrial && settings?.exposureUs != null);

  // The address of a 3D camera being typed (Delta X 3D API), or null.
  const [address, setAddress] = useState<string | null>(null);
  const depth = isDepthCamera(job.camera);
  const choose = async (value: string) => {
    setAddress(null);
    if (value === DEPTH_API) return setAddress(job.camera?.startsWith("3d:") ? job.camera.slice(3) : "http://");
    if (value === FOLDER) {
      try {
        const dir = await api.pickFolder(t("vision.image.folder"));
        if (dir) saveJob(withCamera(job, `folder:${dir}`));
      } catch (e) {
        ui.toastError(e);
      }
      return;
    }
    if (value !== FILE && value !== DEPTH_FILE) return saveJob(withCamera(job, value || null));
    try {
      const [path] = await api.pickFiles({ extensions: value === FILE ? PICTURES : ["png"] });
      if (path) saveJob(withCamera(job, `${value === FILE ? "file" : "depth"}:${path}`));
    } catch (e) {
      ui.toastError(e);
    }
  };
  const useAddress = () => {
    const url = address?.trim() ?? "";
    if (!/^https?:\/\/./.test(url)) return;
    saveJob(withCamera(job, `3d:${url}`));
    setAddress(null);
  };

  // Other cameras over the same area: for parts that stay put, pictures, not depth.
  const more = job.moreCameras ?? [];
  const canAdd = Boolean(job.camera) && !depth && !job.belt && !job.bin;
  const others = cameras.filter((c) => c.id !== job.camera && !isDepthCamera(c.id) && c.kind !== "file" && c.kind !== "folder");
  const nameOf = (id: string) => {
    const known = cameras.find((c) => c.id === id);
    return known ? label(known) : `${id.replace(/^(usb|gige|u3v):/, "")} · ${t("vision.image.missing.short")}`;
  };
  const toggleMore = (id: string, on: boolean) =>
    saveJob({ ...job, moreCameras: on ? [...more.filter((c) => c !== id), id] : more.filter((c) => c !== id) });

  const region = job.region;
  return (
    <div className="vis-step">
      <div className="field">
        <label htmlFor="vis-camera">{t("vision.image.camera")}</label>
        <div className="row">
          <select id="vis-camera" className="select grow" value={job.camera ?? ""} onChange={(e) => void choose(e.target.value)}>
            <option value="">{t("vision.image.choose")}</option>
            {/* Real cameras first; the practice ones are for learning and go last, together. */}
            {cameras
              .filter((c) => c.kind !== "simulated")
              .map((c) => (
                <option key={c.id} value={c.id}>
                  {label(c)}
                </option>
              ))}
            {job.camera && !known ? <option value={job.camera}>{job.camera.replace(/^(usb|file|folder|gige|u3v|depth|3d):/, "")}</option> : null}
            <option value={FILE}>{t("vision.image.file")}</option>
            <option value={FOLDER}>{t("vision.image.folder")}</option>
            <option value={DEPTH_FILE}>{t("vision.image.depthFile")}</option>
            <option value={DEPTH_API}>{t("vision.image.depthApi")}</option>
            {cameras.some((c) => c.kind === "simulated") && (
              <optgroup label={t("vision.image.group.practice")}>
                {cameras
                  .filter((c) => c.kind === "simulated")
                  .map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))}
              </optgroup>
            )}
          </select>
          <button
            type="button"
            className="btn icon"
            title={t("vision.image.refresh")}
            aria-label={t("vision.image.refresh")}
            aria-busy={searching}
            disabled={searching}
            onClick={refresh}
          >
            <IconRefresh size={16} aria-hidden />
          </button>
        </div>
        {searching ? <p className="vis-note">{t("vision.image.searching")}</p> : null}
      </div>

      {address !== null ? (
        <form
          className="field"
          onSubmit={(e) => {
            e.preventDefault();
            useAddress();
          }}
        >
          <label htmlFor="vis-3d-address">{t("vision.image.depthApi.address")}</label>
          <div className="row">
            <input
              id="vis-3d-address"
              className="input grow mono"
              value={address}
              spellCheck={false}
              autoFocus
              onChange={(e) => setAddress(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setAddress(null);
              }}
            />
            <button type="submit" className="btn sm primary" disabled={!/^https?:\/\/./.test(address.trim())}>
              {t("vision.image.depthApi.use")}
            </button>
          </div>
          <p className="vis-note">{t("vision.image.depthApi.hint")}</p>
        </form>
      ) : null}
      {depth ? <p className="vis-note">{t("vision.image.depth.hint")}</p> : null}
      {camera?.kind === "folder" ? <p className="vis-note">{t("vision.image.folder.hint")}</p> : null}

      {instead && camera ? (
        <div className="field">
          <p className="vis-note warn">{t(instead.length ? "vision.image.missing" : "vision.image.missing.none", { name: camera.name })}</p>
          {instead.length ? (
            <div className="row vis-wrap">
              {instead.map((c) => (
                <button key={c.id} type="button" className="btn sm" onClick={() => void choose(c.id)}>
                  {t("vision.image.use", { name: c.name })}
                </button>
              ))}
            </div>
          ) : null}
        </div>
      ) : null}

      {camera?.offNetwork ? (
        <div className="field">
          <p className="vis-note warn">
            {t("vision.image.offNetwork", { address: camera.address ?? "?", network: camera.offNetwork })}
          </p>
          <div className="row">
            <button type="button" className="btn sm" disabled={searching} onClick={() => takeAddress(camera.id)}>
              {t("vision.image.takeAddress")}
            </button>
          </div>
        </div>
      ) : null}

      {canAdd && (others.length > 0 || more.length > 0) ? (
        <div className="field">
          <span className="label">{t("vision.image.more")}</span>
          {more.map((id) => (
            <div key={id} className="row">
              <span className="small grow">{nameOf(id)}</span>
              <button type="button" className="btn icon ghost" title={t("vision.image.more.remove")} aria-label={t("vision.image.more.remove")} onClick={() => toggleMore(id, false)}>
                <IconTrash size={15} aria-hidden />
              </button>
            </div>
          ))}
          {more.length < MAX_MORE_CAMERAS && others.some((c) => !more.includes(c.id)) ? (
            <select
              className="select"
              aria-label={t("vision.image.more.add")}
              value=""
              onChange={(e) => e.target.value && toggleMore(e.target.value, true)}
            >
              <option value="">{t("vision.image.more.add")}</option>
              {others
                .filter((c) => !more.includes(c.id))
                .map((c) => (
                  <option key={c.id} value={c.id}>
                    {label(c)}
                  </option>
                ))}
            </select>
          ) : null}
          <p className="vis-note">{t("vision.image.more.hint")}</p>
        </div>
      ) : null}

      {industrial && job.camera ? (
        <div className="field">
          <span className="label">{t("vision.image.industrial")}</span>
          {camera?.address ? (
            <span className="mono small">{t("vision.image.address", { address: camera.address })}</span>
          ) : null}
          <div className="row">
            <span className="small">{t("vision.image.exposure")}</span>
            <CommitNumber
              value={settings?.exposureUs ?? null}
              optional
              min={exposureRange?.[0] ?? 1}
              max={exposureRange?.[1]}
              unit="µs"
              width="120px"
              placeholder={t("vision.image.cameraValue")}
              label={t("vision.image.exposure")}
              onCommit={(v) => change(v == null ? { exposureUs: null, hdr: false } : { exposureUs: v })}
            />
            <span className="small">{t("vision.image.gain")}</span>
            <CommitNumber
              value={settings?.gain ?? null}
              optional
              min={gainRange?.[0]}
              max={gainRange?.[1]}
              width="100px"
              placeholder={t("vision.image.cameraValue")}
              label={t("vision.image.gain")}
              onCommit={(v) => change({ gain: v })}
            />
          </div>
          {takes.length ? <p className="vis-note">{t("vision.image.range", { what: takes.join(" · ") })}</p> : null}
          <p className="vis-note">{t("vision.image.industrial.hint")}</p>
        </div>
      ) : null}

      {inHall ? (
        <div className="field" title={t("vision.image.hall.hint")}>
          <span className="label">{t("vision.image.hall")}</span>
          <div className="row">
            {(["x", "y", "turn"] as const).map((key) => (
              <span key={key} className="row">
                <span className="small">{t(`vision.image.hall.${key}`)}</span>
                <CommitNumber
                  value={hall ? hall[key] : null}
                  optional
                  min={key === "turn" ? -360 : -100000}
                  max={key === "turn" ? 360 : 100000}
                  unit={key === "turn" ? "°" : "mm"}
                  width="90px"
                  placeholder="0"
                  label={t(`vision.image.hall.${key}`)}
                  onCommit={(v) => setHall(key, v)}
                />
              </span>
            ))}
          </div>
          <p className="vis-note">{t("vision.image.hall.note")}</p>
        </div>
      ) : null}
      {inHall && job.camera ? (
        <PracticePartsField camera={job.camera} parts={practiceParts} settings={settings} change={(patch) => void change(patch)} takeState={takeState} />
      ) : null}

      {frame ? (
        <dl className="vis-facts">
          <dt>{t("vision.image.size")}</dt>
          <dd className="mono">
            {frame.width} × {frame.height}
          </dd>
          <dt>{t("vision.image.sharpness")}</dt>
          <dd className="mono">{Math.round(frame.sharpness)}</dd>
          <dt>{t("vision.image.clipped")}</dt>
          <dd className="mono">{frame.clipped.toFixed(1)} %</dd>
        </dl>
      ) : null}
      {frame && frame.sharpness < 12 ? <p className="vis-note warn">{t("vision.image.sharpness.low")}</p> : null}
      {frame && frame.clipped > 3 ? <p className="vis-note warn">{t("vision.image.clipped.high")}</p> : null}

      {job.camera && !depth ? (
        <div className="field">
          <span className="label">{t("vision.image.light")}</span>
          <label className="row small" title={t("vision.image.light.glare.hint")}>
            <input type="checkbox" checked={light.glare} onChange={(e) => setLight({ glare: e.target.checked })} />
            {t("vision.image.light.glare")}
          </label>
          <label className="row small" title={t("vision.image.light.backlight.hint")}>
            <input type="checkbox" checked={light.backlight} onChange={(e) => setLight({ backlight: e.target.checked })} />
            {t("vision.image.light.backlight")}
          </label>
          {industrial || practiceLight ? (
            <label className="row small" title={t("vision.image.light.hdr.hint")}>
              <input
                type="checkbox"
                checked={settings?.hdr ?? false}
                disabled={!hdrAllowed && !settings?.hdr}
                onChange={(e) => change({ hdr: e.target.checked })}
              />
              {t("vision.image.light.hdr")}
            </label>
          ) : null}
          {industrial && !hdrAllowed ? <p className="vis-note">{t("vision.image.light.hdr.needsExposure")}</p> : null}
          <p className="vis-note">{t("vision.image.light.hint")}</p>
        </div>
      ) : null}

      <div className="field">
        <span className="label">{t("vision.image.region")}</span>
        <span className="mono small">
          {region
            ? t("vision.image.region.part", {
                w: Math.round(region.width),
                h: Math.round(region.height),
                x: Math.round(region.x),
                y: Math.round(region.y),
              })
            : t("vision.image.region.whole")}
        </span>
        <div className="row">
          <button type="button" className="btn sm" data-task="region" aria-pressed={drawing} disabled={!frame} onClick={() => setDrawing(!drawing)}>
            {drawing ? t("vision.image.region.drawing") : t("vision.image.region.draw")}
          </button>
          {region ? (
            <button type="button" className="btn sm ghost" onClick={() => saveJob({ ...job, region: null })}>
              {t("vision.image.region.clear")}
            </button>
          ) : null}
        </div>
        <p className="vis-note">{t("vision.image.region.hint")}</p>
      </div>
    </div>
  );
}
