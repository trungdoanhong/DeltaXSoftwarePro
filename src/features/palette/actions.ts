// The workbench shell's own palette actions. Registered when this module is first imported
// (the palette imports it); panel actions are re-synced each time the palette opens so
// panels registered later still appear.
// OWNER: ui-workspace.

import type { Language, Theme } from "../../api/types";
import { operatorSetupUi } from "../../screens/operator/OperatorSetupDialog";
import { openPanel, resetDockLayout } from "../../screens/workbench/dockHost";
import { panelTitleKey } from "../../screens/workbench/panelTitle";
import { useApp } from "../../store/app";
import { SETTINGS_SECTIONS, ui, useUi, type SettingsSection } from "../../store/ui";
import { registerAction } from "../../workspace/actions";
import { listPanels } from "../../workspace/panels";
import { access } from "../access/accessStore";
import { robot3dUi } from "../robot3d/robot3dStore";
import { pathsUi } from "../paths/pathsUi";
import { exportProjectToFile, openProjectFile, openProjectFromDisk, projectUi, revealProjectFolder } from "../project/projectActions";
import { patchSettings } from "../settings/settingsStore";
import { STOP_SHORTCUT, stopEverything } from "../stop/stop";
import { modShortcut } from "../../components/platform";

const GROUP = {
  safety: "palette.group.safety",
  view: "palette.group.view",
  panels: "palette.group.panels",
  project: "palette.group.project",
  settings: "palette.group.settings",
  app: "palette.group.app",
};

const inWorkbench = () => useUi.getState().view === "workbench";
const settings = () => useApp.getState().settings;

function registerShellActions() {
  registerAction({
    id: "cell.stopAll",
    titleKey: "palette.stopAll",
    groupKey: GROUP.safety,
    keywords: ["stop", "halt", "abort", "emergency", "dừng", "dừng khẩn"],
    shortcut: STOP_SHORTCUT,
    run: stopEverything,
  });

  registerAction({
    id: "view.start",
    titleKey: "palette.goStart",
    groupKey: GROUP.view,
    keywords: ["start", "devices", "connect", "màn hình đầu", "bắt đầu"],
    when: inWorkbench,
    run: () => ui.showStart(),
  });
  registerAction({
    id: "view.workbench",
    titleKey: "palette.goWorkbench",
    groupKey: GROUP.view,
    keywords: ["workbench", "panels", "bàn làm việc"],
    when: () => !inWorkbench(),
    run: () => ui.showWorkbench(),
  });
  registerAction({
    id: "layout.reset",
    titleKey: "palette.resetLayout",
    groupKey: GROUP.view,
    keywords: ["layout", "default", "panels", "reset", "bố cục", "mặc định"],
    when: inWorkbench,
    run: () => resetDockLayout(),
  });
  registerAction({
    id: "view.operator",
    titleKey: "op.menu.open",
    groupKey: GROUP.view,
    keywords: ["operator", "production", "kiosk", "vận hành", "sản xuất"],
    run: () => void access.enterOperator(),
  });
  registerAction({
    id: "operator.setup",
    titleKey: "op.menu.setup",
    groupKey: GROUP.project,
    keywords: ["operator", "products", "pin", "vận hành", "sản phẩm"],
    run: () => operatorSetupUi.open(),
  });

  registerAction({
    id: "paths.tray",
    titleKey: "palette.paths.tray",
    groupKey: GROUP.project,
    keywords: ["tray", "pallet", "grid", "rows", "columns", "khay", "hàng", "cột"],
    run: () => pathsUi.open("tray"),
  });
  registerAction({
    id: "paths.drawing",
    titleKey: "palette.paths.draw",
    groupKey: GROUP.project,
    keywords: ["svg", "dxf", "draw", "drawing", "glue", "logo", "import", "vẽ", "bản vẽ", "keo"],
    run: () => pathsUi.open("drawing"),
  });

  registerAction({
    id: "project.new",
    titleKey: "palette.project.new",
    groupKey: GROUP.project,
    keywords: ["project", "create", "dự án", "tạo"],
    run: () => projectUi.openNew(),
  });
  registerAction({
    id: "project.open",
    titleKey: "palette.project.open",
    groupKey: GROUP.project,
    keywords: ["project", "folder", "dự án", "thư mục", "mở"],
    run: openProjectFromDisk,
  });
  registerAction({
    id: "project.openFile",
    titleKey: "palette.project.openFile",
    groupKey: GROUP.project,
    keywords: ["project", "file", "import", "dxproject", "dự án", "file", "mở", "nhập"],
    run: openProjectFile,
  });
  registerAction({
    id: "project.export",
    titleKey: "palette.project.export",
    groupKey: GROUP.project,
    keywords: ["project", "file", "export", "backup", "share", "dự án", "file", "lưu", "xuất", "sao lưu"],
    run: exportProjectToFile,
  });
  registerAction({
    id: "project.rename",
    titleKey: "palette.project.rename",
    groupKey: GROUP.project,
    keywords: ["project", "name", "dự án", "tên"],
    run: () => projectUi.openRename(),
  });
  registerAction({
    id: "project.reveal",
    titleKey: "palette.project.reveal",
    groupKey: GROUP.project,
    keywords: ["folder", "files", "finder", "explorer", "thư mục"],
    run: revealProjectFolder,
  });
  registerAction({
    id: "view.robot3d",
    titleKey: "robot3d.label",
    groupKey: GROUP.panels,
    keywords: ["3d", "model", "mô hình"],
    run: () => {
      robot3dUi.setShow(true);
      openPanel("workspace");
    },
  });

  const sections: Record<SettingsSection, string[]> = {
    general: ["preferences", "options", "jog", "console", "cài đặt", "tuỳ chọn"],
    safety: ["timeout", "homing", "home", "an toàn", "về gốc"],
    access: ["password", "engineer", "operator", "remote", "phone", "browser", "pair", "mật khẩu", "kỹ sư", "từ xa", "ghép đôi"],
    ai: ["mcp", "claude", "assistant", "token", "ai", "trợ lý"],
    line: ["plc", "modbus", "button", "emergency", "estop", "start", "stop", "nút", "dừng khẩn"],
    about: ["version", "licence", "license", "docs", "phiên bản", "giấy phép"],
  };
  for (const section of SETTINGS_SECTIONS) {
    registerAction({
      id: `settings.open.${section}`,
      titleKey: `palette.settings.${section}`,
      groupKey: GROUP.settings,
      keywords: ["settings", ...sections[section]],
      shortcut: section === "general" ? modShortcut(",") : undefined,
      run: () => ui.openSettings(section),
    });
  }

  const languages: Language[] = ["en", "vi"];
  for (const language of languages) {
    registerAction({
      id: `app.language.${language}`,
      titleKey: `palette.language.${language}`,
      groupKey: GROUP.app,
      keywords: ["language", "ngôn ngữ", "english", "vietnamese", "tiếng việt", "tiếng anh"],
      when: () => settings()?.language !== language,
      run: () => void patchSettings((s) => ({ ...s, language })),
    });
  }
  const themes: Theme[] = ["light", "dark", "system"];
  for (const theme of themes) {
    registerAction({
      id: `app.theme.${theme}`,
      titleKey: `palette.theme.${theme}`,
      groupKey: GROUP.app,
      keywords: ["theme", "appearance", "dark", "light", "giao diện", "sáng", "tối"],
      when: () => settings()?.theme !== theme,
      run: () => void patchSettings((s) => ({ ...s, theme })),
    });
  }
}

/** One "open panel" action per registered panel (idempotent). */
export function syncPanelActions(extra: Record<string, string[]> = {}) {
  for (const def of listPanels()) {
    registerAction({
      id: `panel.open.${def.id}`,
      titleKey: panelTitleKey(def),
      aliases: [...(def.aliases ?? []), ...(extra[def.id] ?? [])],
      groupKey: GROUP.panels,
      keywords: ["panel", "open", "show", "add", def.id, "bảng", "mở"],
      run: () => openPanel(def.id),
    });
  }
}

registerShellActions();
syncPanelActions();
