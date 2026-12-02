// Project operations shared by the project menu, the palette and the import wizard.
// OWNER: ui-workspace.

import { create } from "zustand";
import { api } from "../../api";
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
