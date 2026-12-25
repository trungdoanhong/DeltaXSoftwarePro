// Command palette actions for the active device. Registered once at import (main.tsx).
// The palette's own "open panel" actions (console, control…) come from the workbench.
// OWNER: ui-core.
import { api } from "../../api";
import { cellBlock } from "../../api/motionReadiness";
import type { DeviceInfo } from "../../api/types";
import { deviceList, useApp } from "../../store/app";
import { deviceInUse } from "../../store/inUse";
import { ui, useUi } from "../../store/ui";
import { t } from "../../i18n";
import { openPanel } from "../../workspace/panels";
import { canReviewHome, revealControl } from "./navigation";
import { registerAction } from "../../workspace/actions";

const GROUP = "palette.group.device";

/** The device the control panel shows: the selected one, else the first. */
function activeDevice(): DeviceInfo | undefined {
  return deviceInUse(deviceList(useApp.getState()), useUi.getState().activeDevice);
}

const connected = () => activeDevice()?.connection === "connected";
/** Manual control is only offered while no program runs, there is no fault and the emergency stop is released. */
const manual = () => connected() && cellBlock(useApp.getState().cell) === null;
const robot = () => (manual() ? (activeDevice()?.state.robot ?? null) : null);

function run(task: (device: DeviceInfo) => Promise<unknown>) {
  const device = activeDevice();
  if (device) task(device).catch(ui.toastError);
}

registerAction({
  id: "device.reviewHome",
  titleKey: "vh.title",
  groupKey: GROUP,
  keywords: ["charuco", "chessboard", "khôi phục gốc", "bảng in", "elbot"],
  run: () => {
    const device = activeDevice();
    if (device && canReviewHome(device)) revealControl(device, "recovery");
    else ui.toast("info", t("palette.recovery.requires"));
  },
});
registerAction({
  id: "device.showPoints",
  titleKey: "control.points.title",
  groupKey: GROUP,
  keywords: ["teach points", "dạy điểm", "lưu điểm"],
  run: () => {
    const device = activeDevice();
    if (device?.state.robot && connected()) revealControl(device, "points");
    else {
      openPanel("control");
      ui.toast("info", t("palette.points.requires"));
    }
  },
});
registerAction({
  id: "device.stop",
  titleKey: "palette.device.stop",
  groupKey: GROUP,
  keywords: ["stop", "halt", "dừng"],
  when: connected,
  run: () => run((d) => api.stopDevice(d.config.id)),
});
registerAction({
  id: "device.home",
  titleKey: "palette.device.home",
  groupKey: GROUP,
  keywords: ["home", "homing", "g28", "về gốc"],
  when: () => {
    const state = activeDevice()?.state;
    const axis = state?.robot ?? state?.slider;
    return manual() && !!axis && axis.homed !== "homing";
  },
  run: () => run((d) => api.deviceAction(d.config.id, { type: d.state.slider ? "sliderHome" : "home" })),
});
registerAction({
  id: "device.readPosition",
  titleKey: "palette.device.readPosition",
  groupKey: GROUP,
  keywords: ["position", "where", "vị trí"],
  when: () => connected() && activeDevice()?.state.robot != null,
  run: () => run((d) => api.deviceAction(d.config.id, { type: "queryPosition" })),
});
registerAction({
  id: "device.toolOn",
  titleKey: "palette.device.toolOn",
  groupKey: GROUP,
  keywords: ["tool", "vacuum", "gripper", "pick", "m03", "dụng cụ", "đầu công tác", "hút", "kẹp", "bật"],
  when: () => robot()?.endEffector.on === false,
  run: () => run((d) => api.deviceAction(d.config.id, { type: "setEndEffector", on: true, value: null })),
});
registerAction({
  id: "device.toolOff",
  titleKey: "palette.device.toolOff",
  groupKey: GROUP,
  keywords: ["tool", "vacuum", "gripper", "release", "m05", "dụng cụ", "đầu công tác", "nhả", "tắt"],
  when: () => robot()?.endEffector.on === true,
  run: () => run((d) => api.deviceAction(d.config.id, { type: "setEndEffector", on: false, value: null })),
});
registerAction({
  id: "device.connect",
  titleKey: "palette.device.connect",
  groupKey: GROUP,
  keywords: ["connect", "reconnect", "kết nối"],
  when: () => {
    const state = activeDevice()?.connection;
    return state === "disconnected" || state === "lost";
  },
  run: () => run((d) => api.connectDevice(d.config.id)),
});
registerAction({
  id: "device.disconnect",
  titleKey: "palette.device.disconnect",
  groupKey: GROUP,
  keywords: ["disconnect", "ngắt"],
  when: connected,
  run: () => run((d) => api.disconnectDevice(d.config.id)),
});
registerAction({
  id: "device.simulator",
  titleKey: "palette.device.simulator",
  groupKey: GROUP,
  keywords: ["simulator", "demo", "try", "mô phỏng", "giả lập", "thử"],
  run: () => {
    api
      .startDemo()
      .then((device) => ui.showWorkbench(device.config.id))
      .catch(ui.toastError);
  },
});
