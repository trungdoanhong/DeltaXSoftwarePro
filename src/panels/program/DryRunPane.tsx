// The last dry run of a program: the text played on a simulated twin of the cell, nothing real
// moved. Verdict, cycle time, collisions, each robot's travel, notes. Click a line to go there.
// OWNER: ui-program.
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconCircleX,
  IconClockHour4,
  IconFlask,
  IconInfoCircle,
  IconPlayerPlayFilled,
} from "@tabler/icons-react";
import { diagnosticText } from "../../i18n/diagnosticsVi";
import type { DeviceId, DryRunCollision, DryRunReport, ProgramId } from "../../api/types";
import { Spinner } from "../../components/Spinner";
import { playbackOf } from "../../features/dryview/model";
import { dryView } from "../../features/dryview/store";
import "../../features/dryview/dryview.css";
import { robot3dUi } from "../../features/robot3d/robot3dStore";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { openPanel } from "../../workspace/panels";
import { formatNumber, previewValue } from "../variables/values";

interface Props {
  report: DryRunReport | null;
  running: boolean;
  program: ProgramId;
  programName: string;
  onJump: (line: number) => void;
}

const MAX_OUTPUT_ROWS = 12;
const MAX_VARIABLE_ROWS = 12;

const seconds = (ms: number) => formatNumber(Math.round(ms / 10) / 100);
const mm = (v: number) => formatNumber(Math.round(v * 10) / 10);

function LineButton({ line, onJump }: { line?: number; onJump: (line: number) => void }) {
  const t = useT();
  if (line == null) return null;
  return (
    <button type="button" className="pg-dry-line" onClick={() => onJump(line)}>
      {t("program.lineShort", { n: line })}
    </button>
  );
}

function collisionText(t: ReturnType<typeof useT>, c: DryRunCollision, report: DryRunReport): string {
  const name = c.name ?? "";
  const what = t(`program.dry.hit.${c.with}`, { name });
  return t("program.dry.hit.text", {
    device: report.devices.find((d) => d.id === c.device)?.name ?? c.device,
    what,
    depth: mm(c.depthMm),
    x: mm(c.at.x),
    y: mm(c.at.y),
    z: mm(c.at.z),
  });
}

/** Play a dry run on the robot's 3D twin in the Workspace panel: nothing is sent to a device. */
function playIn3d(report: DryRunReport, program: ProgramId, programName: string, device: DeviceId) {
  dryView.show({ report, program, programName, device });
  ui.setActiveDevice(device);
  robot3dUi.setShow(true);
  openPanel("workspace");
}

export function DryRunPane({ report, running, program, programName, onJump }: Props) {
  const t = useT();
  if (running) {
    return (
      <div className="pg-pane-empty">
        <Spinner size={14} />
        {t("program.dry.running")}
      </div>
    );
  }
  if (!report) {
    return (
      <div className="pg-pane-empty">
        <IconFlask size={16} aria-hidden />
        {t("program.dry.empty")}
      </div>
    );
  }

  const ok = report.verdict === "completed";
  const collisions = report.collisions ?? [];
  const clean = ok && collisions.length === 0;
  const output = report.output.slice(-MAX_OUTPUT_ROWS);
  return (
    <div className="pg-dry" aria-label={t("program.dry.title")}>
      <div className={`pg-dry-head ${clean ? "ok" : ok ? "warn" : "bad"}`}>
        {clean ? (
          <IconCircleCheck size={16} aria-hidden />
        ) : ok ? (
          <IconAlertTriangle size={16} aria-hidden />
        ) : (
          <IconCircleX size={16} aria-hidden />
        )}
        <strong>{t(`program.dry.verdict.${report.verdict}`)}</strong>
        {collisions.length > 0 ? <span>{t("program.dry.collisions", { n: collisions.length })}</span> : null}
        <span className="grow" />
        <span className="pg-dry-time" title={t("program.dry.cycle.hint")}>
          <IconClockHour4 size={14} aria-hidden />
          {t("program.dry.cycle", { s: seconds(report.simulatedMs) })}
        </span>
      </div>

      {report.error ? (
        <div className="pg-dry-row bad">
          <IconCircleX size={15} className="pg-problem-icon error" aria-hidden />
          <span className="pg-dry-text">{diagnosticText(report.error)}</span>
          <span className="pg-problem-code">{report.error.code}</span>
          <LineButton line={report.error.line} onJump={onJump} />
        </div>
      ) : null}

      {collisions.map((c, i) => (
        <div key={`${c.device}:${c.with}:${c.name ?? ""}:${i}`} className="pg-dry-row bad">
          <IconAlertTriangle size={15} className="pg-problem-icon error" aria-hidden />
          <span className="pg-dry-text">
            {collisionText(t, c, report)}
            {c.times > 1 ? ` ${t("program.dry.hit.times", { n: c.times })}` : ""}
          </span>
          <LineButton line={c.line} onJump={onJump} />
        </div>
      ))}

      {report.devices
        .filter((d) => d.robot)
        .map((d) => {
          const r = d.robot!;
          const parts = [
            t("program.dry.robot.travel", { mm: mm(r.travelMm), s: seconds(r.movingMs) }),
            t("program.dry.robot.z", { min: mm(r.min.z), max: mm(r.max.z) }),
          ];
          if (r.toolOn != null) parts.push(t("program.dry.robot.toolOn", { n: r.toolOn }));
          if (r.outputsOn != null) parts.push(t("program.dry.robot.outputsOn", { n: r.outputsOn }));
          return (
            <div key={d.id} className="pg-dry-row">
              <span className="pg-dry-name">{d.name}</span>
              <span className="pg-dry-text">{parts.join(" · ")}</span>
              {playbackOf(report, d.id) ? (
                <button
                  type="button"
                  className="btn sm dry-open"
                  title={t("dryview.open.hint")}
                  onClick={() => playIn3d(report, program, programName, d.id)}
                >
                  <IconPlayerPlayFilled size={12} aria-hidden />
                  {t("dryview.open")}
                </button>
              ) : null}
            </div>
          );
        })}

      {[...(report.problems ?? []), ...(report.notes ?? [])].map((note, i) => (
        <div key={`note:${i}`} className="pg-dry-row">
          <IconInfoCircle size={15} className="pg-problem-icon info" aria-hidden />
          <span className="pg-dry-text">{note}</span>
        </div>
      ))}

      {report.variables.length > 0 ? (
        <div className="pg-dry-section">
          <div className="pg-dry-label">{t("program.dry.variables")}</div>
          {report.variables.slice(0, MAX_VARIABLE_ROWS).map((v) => (
            <div key={v.name} className="pg-dry-row mono">
              <span className="pg-dry-name">{v.name}</span>
              <span className="pg-dry-text">
                {v.before ? `${previewValue(v.before, 30)} → ` : ""}
                {previewValue(v.after, 60)}
              </span>
            </div>
          ))}
        </div>
      ) : null}

      {output.length > 0 ? (
        <div className="pg-dry-section">
          <div className="pg-dry-label">{t("program.output.title")}</div>
          {output.map((o, i) => (
            <div key={`out:${i}`} className={`pg-dry-row mono ${o.level}`}>
              <LineButton line={o.line} onJump={onJump} />
              <span className="pg-dry-text">{o.text}</span>
            </div>
          ))}
        </div>
      ) : null}

      <p className="pg-dry-foot">{t("program.dry.foot")}</p>
    </div>
  );
}
