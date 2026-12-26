// Bootstrap: subscribe to core events, load the first snapshot, keep stores and buffers
// current. OWNER: lead (contract).

import { api } from "../api";
import type { CoreEvent, Settings } from "../api/types";
import { access, watchRemoteRole } from "../features/access/accessStore";
import { connectProjectDevices } from "../features/project/projectActions";
import { setLanguage } from "../i18n";
import { applyEvents, useApp } from "./app";
import { flushBuffers, logBuffer, outputBuffer } from "./buffers";
import { dispatchCoreEvents } from "./events";
import { ui, useUi } from "./ui";
import { refreshVision } from "./vision";

function byId<T>(items: T[], key: (item: T) => string): Record<string, T> {
  return Object.fromEntries(items.map((item) => [key(item), item]));
}

/** Theme and language live on <html> so plain CSS and every module can follow them. */
export function applyAppearance(settings: Settings) {
  const root = document.documentElement;
  if (settings.theme === "system") delete root.dataset.theme;
  else root.dataset.theme = settings.theme;
  root.lang = settings.language;
  setLanguage(settings.language);
}

/** Everything that belongs to the open project; reloaded when the project changes. */
async function loadProjectData() {
  const [project, devices, programs, workers, vars, cell, operator] = await Promise.all([
    api.projectInfo(),
    api.listDevices(),
    api.listPrograms(),
    api.listWorkers(),
    api.listVars(),
    api.cellState(),
    api.operatorSetup(),
  ]);
  useApp.setState({
    project,
    devices: byId(devices, (d) => d.config.id),
    deviceOrder: devices.map((d) => d.config.id),
    programs: byId(programs, (p) => p.id),
    workers: byId(workers, (w) => w.program),
    vars: byId(vars, (v) => v.name),
    cell,
    operator,
  });
  const active = useUi.getState().activeDevice;
  if (!active || !devices.some((d) => d.config.id === active)) {
    ui.setActiveDevice(devices[0]?.config.id ?? null);
  }
  return devices;
}

/** Highest log `seq` already in `logBuffer`: every line enters the buffer exactly once. */
let lastLogSeq = 0;

function onBatch(batch: CoreEvent[]) {
  applyEvents(batch);
  let projectChanged = false;
  let operatorChanged = false;
  let visionChanged = false;
  for (const e of batch) {
    if (e.kind === "log") {
      if (e.line.seq > lastLogSeq) {
        lastLogSeq = e.line.seq;
        logBuffer.push(e.line);
      }
    } else if (e.kind === "workerOutput") outputBuffer(e.output.program).push(e.output);
    else if (e.kind === "settings") applyAppearance(e.settings);
    else if (e.kind === "project") projectChanged = true;
    else if (e.kind === "operator") operatorChanged = true;
    else if (e.kind === "vision") visionChanged = true;
  }
  flushBuffers();
  dispatchCoreEvents(batch);
  if (projectChanged || visionChanged) void refreshVision();
  if (projectChanged) void loadProjectData().catch(ui.toastError);
  // The product changed from elsewhere (a PLC, a program): the operator screen shows it.
  else if (operatorChanged) void api.operatorSetup().then((operator) => useApp.setState({ operator }), ui.toastError);
}

export async function bootstrap({ directOperator = false } = {}) {
  // The window opens while the core is still starting (macOS may be asking for access to
  // Documents): the loading screen stays until it is up.
  await api.waitUntilReady();
  // Who is here: the app's own window, or a paired browser (an operator until it unlocks).
  const who = await access.load();
  await api.subscribeEvents(onBatch);
  const [appInfo, settings, profiles, ports, mcp] = await Promise.all([
    api.appInfo(),
    api.getSettings(),
    api.listProfiles(),
    api.listPorts().catch(() => []),
    api.mcpStatus(),
  ]);
  applyAppearance(settings);
  useApp.setState({ appInfo, settings, profiles, ports, mcp });
  await loadProjectData();
  // Listing cameras may take a moment: the window does not wait for it.
  void refreshVision();
  const openOperator = useApp.getState().operator?.openAtStart === true;
  // Events are already flowing: keep the lines that arrived after the snapshot was taken
  // and drop the ones the snapshot also holds.
  const log = await api.logQuery({ limit: 2000 });
  const snapshotLast = log.lines.length ? log.lines[log.lines.length - 1].seq : 0;
  const newer = logBuffer.all().filter((line) => line.seq > snapshotLast);
  logBuffer.reset([...log.lines, ...newer]);
  lastLogSeq = Math.max(lastLogSeq, snapshotLast);
  // Every start shows the start screen, so it is always clear which project is open; a cell
  // set up for its operators opens on their screen instead.
  const forced = new URLSearchParams(window.location.search).get("view");
  if (who.role === "operator") {
    // Still an operator (a paired browser, or the window was reloaded on the operator
    // screen): the operator screen, until the engineer unlocks it.
    ui.showOperator();
  } else if (forced === "operator" || (openOperator && who.door === "local" && forced !== "workbench" && forced !== "start")) {
    await access.enterOperator();
  } else if (forced === "workbench" || who.door === "remote") {
    // An engineer in a browser came to work: the workbench, not the start screen.
    ui.showWorkbench();
  }
  if (who.door === "remote") watchRemoteRole();
  useApp.setState({ ready: true });
  // The devices of the project connect again (the window is already usable meanwhile).
  // Opening a LAN link must not reconnect devices the operator disconnected.
  if (!directOperator) void connectProjectDevices();
}
