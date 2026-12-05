// Project operations shared by the project menu, the palette and the import wizard.
// OWNER: ui-workspace.

import { create } from "zustand";
import { api } from "../../api";
import { PROJECT_FILE_EXTENSION } from "../../api/commands";
import type { ProjectInfo } from "../../api/types";
import { t } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { flushLayoutSave } from "../../screens/workbench/layoutStore";

/** Which project dialog is open (they are global so the palette can open them anywhere). */
export const useProjectUi = create<{ dialog: "new" | "rename" | null }>(() => ({ dialog: null }));

export const projectUi = {
  openNew: () => useProjectUi.setState({ dialog: "new" }),
  openRename: () => useProjectUi.setState({ dialog: "rename" }),
  close: () => useProjectUi.setState({ dialog: null }),
};

/**
 * Run a call that changes the open project. The current layout is written first: after the
 * switch a late save would land in the other project.
 */
export async function switchProject(change: () => Promise<ProjectInfo>): Promise<ProjectInfo | null> {
  flushLayoutSave();
  try {
    const project = await change();
    ui.showWorkbench();
    // The devices of the project it opened connect again (after the switch, not awaited:
    // a robot that is off must not hold the window).
    void connectProjectDevices();
    return project;
  } catch (e) {
    ui.toastError(e);
    return null;
  }
}

export async function openProjectFromDisk(): Promise<void> {
  let path: string | null;
  try {
    path = await api.pickFolder(t("project.open.pick"));
  } catch (e) {
    ui.toastError(e);
    return;
  }
  if (!path) return;
  if (path === useApp.getState().project?.path) {
    ui.showWorkbench();
    return;
  }
  const project = await switchProject(() => api.openProject(path));
  if (project) ui.toast("success", t("project.opened", { name: project.name }));
}

export async function openRecentProject(path: string): Promise<void> {
  const project = await switchProject(() => api.openProject(path));
  if (project) ui.toast("success", t("project.opened", { name: project.name }));
}

export async function revealProjectFolder(): Promise<void> {
  const path = useApp.getState().project?.path;
  if (!path) return;
  try {
    await api.revealPath(path);
  } catch (e) {
    ui.toastError(e);
  }
}

/**
 * Connect every device of the open project marked "Connect when the project opens", finding
 * each again on its USB adapter when its port has another name. Says what did not connect.
 */
export async function connectProjectDevices(): Promise<void> {
  let results;
  try {
    results = await api.connectProjectDevices();
  } catch (e) {
    ui.toastError(e);
    return;
  }
  const name = (id: string) => useApp.getState().devices[id]?.config.name ?? id;
  for (const r of results) {
    if (r.error) {
      ui.toast("warning", t("project.devices.notConnected", { name: name(r.device) }), r.error.message);
    } else if (r.movedFrom && r.port) {
      ui.toast("info", t("project.devices.moved", { name: name(r.device), from: r.movedFrom, to: r.port }));
    }
  }
}

/** Save the open project as one file, to carry to another computer. */
export async function exportProjectToFile(): Promise<void> {
  const project = useApp.getState().project;
  if (!project) return;
  flushLayoutSave();
  try {
    const dest = await api.pickSaveFile({
      title: t("project.export.pick"),
      defaultName: `${project.name}.${PROJECT_FILE_EXTENSION}`,
      extension: PROJECT_FILE_EXTENSION,
    });
    if (!dest) return;
    await api.exportProject(dest);
    ui.toast("success", t("project.exported", { name: project.name }), dest);
  } catch (e) {
    ui.toastError(e);
  }
}

/** Open a project file saved on this or another computer: it is unpacked next to the others. */
export async function openProjectFile(): Promise<void> {
  let paths: string[];
  try {
    paths = await api.pickFiles({ title: t("project.openFile.pick"), extensions: [PROJECT_FILE_EXTENSION] });
  } catch (e) {
    ui.toastError(e);
    return;
  }
  const file = paths[0];
  if (!file) return;
  const project = await switchProject(() => api.openProject(file));
  if (project) ui.toast("success", t("project.opened", { name: project.name }), project.path);
}
