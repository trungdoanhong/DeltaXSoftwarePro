import { useEffect, useRef, useState } from "react";
import { taskReporter } from "../../workspace/tasks";
import { api } from "../../api";
import type { DeviceId, DeviceInfo, RobotState } from "../../api/types";
import { Dialog } from "../../components/Dialog";
import { stopEverything } from "../../features/stop/stop";
import { NumberField } from "../../components/NumberField";
import { DryRunTimeline } from "../../features/dryview/Timeline";
import { dryView, useDryView, type DryShown } from "../../features/dryview/store";
import { useWorkspaceReplay } from "../../features/dryview/useWorkspaceReplay";
import { playbackOf } from "../../features/dryview/model";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { openPanel } from "../../workspace/panels";
import { newProgramWith, setProgramDevice } from "../program/programActions";
import { PointsSection } from "./PointsSection";
import { poseAxes, teachingSource } from "./armControl";
import type { TaughtPoint } from "./points";
import type { DeviceActions } from "./useDeviceActions";

export function useTeaching(device: DeviceInfo, points: TaughtPoint[], enabled: boolean) {
  const t = useT();
  const [order, setOrder] = useState<string[]>([]);
  const [result, setResult] = useState<{ key: string; shown: DryShown } | null>(null);
  const request = useRef(0);
  const [feed, setFeed] = useState<number | null>(50);
  const [busy, setBusy] = useState(false);
  const source = teachingSource(points, order, feed ?? 0);
  const { id, options } = device.config;
  const robot = device.state.robot;
  const key = enabled ? JSON.stringify([id, source, options, robot?.position, robot?.joints]) : "";
  const shown = useDryView(s => s.shown);
  const active = !!key && result?.key === key && result.shown === shown;
  const { playback: preview, sample, played } = useWorkspaceReplay(id, active);
  useEffect(() => {
    setResult(null);
    setBusy(false);
    return () => { request.current++; };
  }, [key]);
  useEffect(() => () => {
    if (result?.shown === useDryView.getState().shown) dryView.close();
  }, [result]);

  async function check() {
    if (!source || !enabled || busy) return;
    const token = ++request.current;
    setBusy(true);
    setResult(null);
    try {
      const report = await api.dryRun({ source, device: id, path: true, pathPoints: 1500 });
      if (token !== request.current) return;
      const path = playbackOf(report, id);
      if (!path || report.verdict !== "completed") {
        ui.toast("warning", t("arm.failed"), report.error?.message ?? report.problems?.join("\n"));
        return;
      }
      const shown = { report, program: "", programName: t("arm.path"), device: id };
      setResult({ key, shown });
      dryView.show(shown);
    } catch (e) {
      if (token === request.current) ui.toastError(e);
    } finally {
      if (token === request.current) setBusy(false);
    }
  }

  async function create() {
    if (!source || !preview || preview.collisions.length || busy) return;
    setBusy(true);
    try {
      const meta = await newProgramWith("Arm path", () => source);
      if (meta) {
        await setProgramDevice(meta.id, id);
        openPanel("program");
      }
    } finally {
      setBusy(false);
    }
  }
  return { points, order, setOrder, feed, setFeed, source, enabled, sample, played, busy, preview, check, create };
}

function PoseEditor({ id, entry, close }: { id: DeviceId; entry: TaughtPoint; close: () => void }) {
  const t = useT();
  const [draft, setDraft] = useState<(number | null)[]>(() => poseAxes.map(axis => entry.point[axis] ?? null));
  const [saving, setSaving] = useState(false);
  const valid = draft.every(Number.isFinite);
  async function save() {
    if (!valid || saving) return;
    setSaving(true);
    const [x, y, z, w, u, v] = draft.map(Number);
    try {
      const report = taskReporter();
      await api.setVar(entry.name, { type: "point3", value: { x, y, z, w, u, v } }, true, id);
      report("taught", entry.name);
      close();
    } catch (e) {
      setSaving(false);
      ui.toastError(e);
    }
  }
  return <Dialog open title={t("arm.edit", { name: entry.name })} onClose={close} busy={saving}
    className="arm-pose-dialog" width={540} onStop={() => { close(); void stopEverything(); }}
    footer={<>
      <button type="button" className="btn" disabled={saving} onClick={close}>{t("common.cancel")}</button>
      <button type="button" className="btn primary" disabled={saving || !valid} onClick={() => void save()}>{t("common.save")}</button>
    </>}>
    {/* Let touch users choose an axis before opening their keyboard. */}
    <div className="arm-pose" data-autofocus tabIndex={-1}>
      {poseAxes.map((axis, i) => <label key={axis}>{axis.toUpperCase()}
        <NumberField label={entry.name + " " + axis.toUpperCase()} value={draft[i]} disabled={saving} width="100%" unit={i < 3 ? "mm" : "°"}
          onChange={value => setDraft(d => d.map((n, j) => i === j ? value : n))} />
      </label>)}
    </div>
  </Dialog>;
}

export function ArmTeaching({ id, model, robot, actions, moveReason }: {
  id: DeviceId; model: ReturnType<typeof useTeaching>; robot: RobotState; actions: DeviceActions; moveReason: string | null;
}) {
  const t = useT();
  const { order, setOrder, source, preview, feed, setFeed, busy } = model;
  const [edit, setEdit] = useState("");
  const selected = model.points.find(p => p.name === edit);
  const blocked = preview || busy ? t("arm.preview") : moveReason ?? (!model.enabled ? t("arm.unverified") : null);
  return <>
    <div className="arm-options" data-empty-path={!order.length}>
      <div className="arm-bar">
        <strong>{t("arm.path")} · {order.length}</strong>
        <button className="btn sm" disabled={!order.length} onClick={() => setOrder(order.slice(0, -1))}>{t("arm.undo")}</button>
        <button className="btn sm ghost" disabled={!order.length} onClick={() => setOrder([])}>{t("arm.clear")}</button>
      </div>
      {order.length ? <>
        <span className="mono">{order.join(" → ")}</span>
        <div className="ctl-line">
          <NumberField label={t("arm.speed")} value={feed} onChange={setFeed} min={0.1} max={300} unit="mm/s" width="115px" />
          <button className="btn sm" disabled={busy || !model.enabled || !source} onClick={() => void model.check()}>{t("arm.preview")}</button>
        </div>
        {source ? <pre className="selectable">{source}</pre> : <span className="ctl-note">{t("arm.missing")}</span>}
        {preview && <>
          <DryRunTimeline device={preview.device} />
          {!preview.points.some(p => p.joints) && <span className="ctl-note">{t("arm.xyzOnly")}</span>}
          <button className="btn primary" disabled={busy || !!preview.collisions.length} onClick={() => void model.create()}>{t("arm.create")}</button>
          <span className="ctl-field-note">{t("arm.snapshot")}</span>
        </>}
      </> : <p className="ctl-hint">{t("arm.teachHint")}</p>}
    </div>
    {selected && <PoseEditor id={id} key={selected.name} entry={selected} close={() => setEdit("")} />}
    <PointsSection id={id} robot={robot} arm actions={actions} moveReason={blocked} captureBlocked={blocked}
      onEdit={setEdit} onAppend={name => setOrder([...order, name])} />
  </>;
}
