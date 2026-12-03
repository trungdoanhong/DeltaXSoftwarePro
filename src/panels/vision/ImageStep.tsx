// Step 1 — Image: which camera, how good its picture is, and where on it to look.
// OWNER: ui-vision.
import { IconRefresh } from "@tabler/icons-react";
import { api } from "../../api";
import type { CameraInfo, VisionFrame, VisionJob } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";

const FILE = "__file__";
const PICTURES = ["png", "jpg", "jpeg", "bmp"];

interface Props {
  job: VisionJob;
  cameras: readonly CameraInfo[];
  frame: VisionFrame | null;
  drawing: boolean;
  setDrawing: (on: boolean) => void;
  saveJob: (job: VisionJob) => void;
  refresh: () => void;
}

export function ImageStep({ job, cameras, frame, drawing, setDrawing, saveJob, refresh }: Props) {
  const t = useT();
  // A camera the job names but that is not plugged in still shows in the list.
  const known = cameras.some((c) => c.id === job.camera);

  const choose = async (value: string) => {
    if (value !== FILE) return saveJob({ ...job, camera: value || null, region: null });
    try {
      const [path] = await api.pickFiles({ extensions: PICTURES });
      if (path) saveJob({ ...job, camera: `file:${path}`, region: null });
    } catch (e) {
      ui.toastError(e);
    }
  };

  const region = job.region;
  return (
    <div className="vis-step">
      <div className="field">
        <label htmlFor="vis-camera">{t("vision.image.camera")}</label>
        <div className="row">
          <select id="vis-camera" className="select grow" value={job.camera ?? ""} onChange={(e) => void choose(e.target.value)}>
            <option value="">{t("vision.image.choose")}</option>
            {cameras.map((camera) => (
              <option key={camera.id} value={camera.id}>
                {camera.kind === "usb" ? camera.name : `${camera.name} · ${t(`vision.image.kind.${camera.kind}`)}`}
              </option>
            ))}
            {job.camera && !known ? <option value={job.camera}>{job.camera.replace(/^(usb|file):/, "")}</option> : null}
            <option value={FILE}>{t("vision.image.file")}</option>
          </select>
          <button type="button" className="btn icon" title={t("vision.image.refresh")} aria-label={t("vision.image.refresh")} onClick={refresh}>
            <IconRefresh size={16} aria-hidden />
          </button>
        </div>
      </div>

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
          <button type="button" className="btn sm" aria-pressed={drawing} disabled={!frame} onClick={() => setDrawing(!drawing)}>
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
