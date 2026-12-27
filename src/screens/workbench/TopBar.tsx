// Top bar of the workbench: back to start, project menu, cell state, AI chip, "+ Add panel",
// palette, settings — and STOP, which is always visible.
// OWNER: ui-workspace.
import { useEffect, useRef, useState } from "react";
import {
  IconArrowLeft,
  IconChevronDown,
  IconDeviceDesktop,
  IconFileExport,
  IconFileZip,
  IconFolder,
  IconFolderOpen,
  IconFolderPlus,
  IconFolderSearch,
  IconLayoutBoardSplit,
  IconPencil,
  IconPlayerStopFilled,
  IconPlugConnected,
  IconPlus,
  IconRestore,
  IconSearch,
  IconSettings,
  IconSparkles,
} from "@tabler/icons-react";
import { api } from "../../api";
import type { CellMode, RecentProject } from "../../api/types";
import {
  exportProjectToFile,
  openProjectFile,
  openProjectFromDisk,
  openRecentProject,
  projectUi,
  revealProjectFolder,
} from "../../features/project/projectActions";
import { operatorSetupUi } from "../operator/OperatorSetupDialog";
import { access } from "../../features/access/accessStore";
import { localText } from "../../features/plugins/bridge";
import { openPlugin, useInstalledPlugins, usePanelPlugins } from "../../features/plugins/catalog";
import { STOP_SHORTCUT, stopEverything, useStop } from "../../features/stop/stop";
import { Menu, type MenuEntry } from "../../components/Menu";
import { clockTime, modShortcut } from "../../components/platform";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import { listPanels } from "../../workspace/panels";
import { programName } from "../../api/programState";
import { openPanel, resetDockLayout, useDock } from "../../workspace/dockHost";
import { panelTitle } from "../../workspace/panelTitle";
import { isQuarantined } from "../../api/motionReadiness";
import { DeviceIcon } from "../../components/DeviceIcon";
import { deviceTone } from "./deviceText";
import { usePhone } from "./useNarrow";
import { readinessHint } from "./readiness";
import { RunProjectButton } from "./RunProject";

export function TopBar({ devicesOpen, onDevices }: { devicesOpen: boolean; onDevices(): void }) {
  const t = useT();
  const phone = usePhone();
  return (
    <header className="wb-top">
      <button type="button" className="ws-icon-btn" onClick={ui.showStart} aria-label={t("wb.back")} title={t("wb.back")}>
        <IconArrowLeft size={17} />
      </button>
      <ProjectButton />
      <CellChip />
      <div className="wb-top-space" />
      {phone && <DevicesButton open={devicesOpen} onClick={onDevices} />}
      <AiChip />
      <PluginControlChip />
      <AddPanelButton />
      <button type="button" className="wb-top-btn" onClick={ui.openPalette} title={t("wb.palette.hint")} aria-label={t("wb.palette.hint")}>
        <IconSearch size={15} />
        <span className="wb-top-label">{t("wb.palette")}</span>
        <span className="kbd">{modShortcut("K")}</span>
      </button>
      <button
        type="button"
        className="ws-icon-btn"
        onClick={() => ui.openSettings()}
        aria-label={t("common.settings")}
        title={t("common.settings")}
      >
        <IconSettings size={17} />
      </button>
      {/* Tools on the left of the line, running the cell on the right of it. */}
      <span className="wb-top-sep" aria-hidden />
      <OperatorButton />
      <RunProjectButton />
      <StopButton />
    </header>
  );
}

// ── devices (a phone has no room for the rail) ──

function DevicesButton({ open, onClick }: { open: boolean; onClick(): void }) {
  const t = useT();
  const id = useUi((s) => s.activeDevice);
  const device = useApp((s) => (id ? s.devices[id] : undefined));
  const held = useApp((s) => device !== undefined && isQuarantined(device, s.cell));
  const name = device?.config.name ?? t("rail.title");
  return (
    <button type="button" className="wb-top-btn wb-devices" aria-expanded={open} aria-controls="wb-rail" title={t("rail.title")} onClick={onClick}>
      <span className="wb-device-icon" aria-hidden>
        <DeviceIcon kind={device?.config.kind ?? "robot"} />
        {device && <span className={`wb-device-dot is-${deviceTone(device, held)}`} />}
      </span>
      <span className="wb-devices-name">{name}</span>
      <IconChevronDown size={13} aria-hidden />
    </button>
  );
}

// ── operator screen ──

function OperatorButton() {
  const t = useT();
  const ref = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const items: MenuEntry[] = [
    { id: "open", label: t("op.menu.open"), icon: <IconDeviceDesktop size={15} />, onSelect: () => void access.enterOperator() },
    { id: "setup", label: t("op.menu.setup"), icon: <IconPencil size={15} />, onSelect: operatorSetupUi.open },
  ];
  return (
    <>
      <button
        ref={ref}
        type="button"
        className="wb-top-btn"
        aria-haspopup="menu"
        aria-expanded={open}
        title={t("op.open.hint")}
        onClick={() => setOpen((v) => !v)}
      >
        <IconDeviceDesktop size={15} aria-hidden />
        <span className="wb-top-label">{t("op.open")}</span>
        <IconChevronDown size={13} aria-hidden />
      </button>
      <Menu open={open} onClose={() => setOpen(false)} anchor={ref.current} items={items} align="end" label={t("op.open")} />
    </>
  );
}

// ── project ──

function ProjectButton() {
  const t = useT();
  const project = useApp((s) => s.project);
  const ref = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [recent, setRecent] = useState<RecentProject[]>([]);

  useEffect(() => {
    if (!open) return;
    let alive = true;
    api.recentProjects().then(
      (list) => alive && setRecent(list),
      () => alive && setRecent([]),
    );
    return () => {
      alive = false;
    };
  }, [open]);

  const others = recent.filter((r) => r.path !== project?.path).slice(0, 6);
  const items: MenuEntry[] = [
    { id: "rename", label: t("project.menu.rename"), icon: <IconPencil size={15} />, onSelect: projectUi.openRename },
    { id: "reveal", label: t("project.menu.reveal"), icon: <IconFolderSearch size={15} />, onSelect: () => void revealProjectFolder() },
    {
      id: "export",
      label: t("project.menu.export"),
      icon: <IconFileExport size={15} />,
      onSelect: () => void exportProjectToFile(),
    },
    "separator",
    { id: "new", label: t("project.menu.new"), icon: <IconFolderPlus size={15} />, onSelect: projectUi.openNew },
    { id: "open", label: t("project.menu.open"), icon: <IconFolderOpen size={15} />, onSelect: () => void openProjectFromDisk() },
    { id: "openFile", label: t("project.menu.openFile"), icon: <IconFileZip size={15} />, onSelect: () => void openProjectFile() },
    ...(others.length > 0
      ? [
          { heading: t("project.menu.recent") } as MenuEntry,
          ...others.map<MenuEntry>((r) => ({
            id: `recent:${r.path}`,
            label: r.name,
            icon: <IconFolder size={15} />,
            hint: r.missing ? t("project.menu.missing") : undefined,
            disabled: r.missing,
            title: r.path,
            onSelect: () => void openRecentProject(r.path),
          })),
        ]
      : []),
  ];

  return (
    <>
      <button
        ref={ref}
        type="button"
        className="wb-project"
        aria-haspopup="menu"
        aria-expanded={open}
        title={project ? `${project.name}\n${project.path}` : undefined}
        onClick={() => setOpen((v) => !v)}
      >
        <IconFolder size={15} aria-hidden />
        <span className="wb-project-name">{project?.name ?? "…"}</span>
        <IconChevronDown size={13} aria-hidden />
      </button>
      <Menu open={open} onClose={() => setOpen(false)} anchor={ref.current} items={items} label={t("project.menu")} />
    </>
  );
}

// ── cell state ──

const CELL_TONE: Record<CellMode, string> = {
  ready: "ok",
  autoRunning: "accent",
  stopping: "warn",
  faulted: "bad",
  recovering: "warn",
};

function CellChip() {
  const t = useT();
  const cell = useApp((s) => s.cell);
  const programs = useApp((s) => s.programs);
  const names = cell.running.map((id) => (programs[id] ? programName(programs[id]) : id));
  const hint = useApp((s) => s.cell.mode === "ready"
    ? readinessHint(Object.values(s.devices), s.settings?.safety.requireHome ?? true)
    : null);
  const lock = cell.interlock ?? null;
  const label = lock ? t("cell.locked") : hint ? t(hint) : t(`cell.${cell.mode}`);
  return (
    <span
      className={`chip ${lock ? "bad" : hint ? "warn" : CELL_TONE[cell.mode]} wb-cell`}
      role="status"
      title={lock ? lock.message : names.length ? `${label}: ${names.join(", ")}` : t("wb.cell.hint", { state: label })}
    >
      <span className={`wb-dot${cell.mode === "autoRunning" || cell.mode === "stopping" || cell.mode === "recovering" ? " is-live" : ""}`} aria-hidden />
      <span>{label}</span>
      {names.length > 0 && (
        <span className="wb-cell-programs">
          {names[0]}
          {names.length > 1 ? ` +${names.length - 1}` : ""}
        </span>
      )}
    </span>
  );
}

// ── AI activity ──

function AiChip() {
  const t = useT();
  const mcp = useApp((s) => s.mcp);
  const activity = useApp((s) => s.mcpActivity);
  const last = activity.length ? activity[activity.length - 1] : null;
  // Light up only for calls that arrive while the chip is on screen, not for old ones.
  const seen = useRef(last?.ts ?? 0);
  const [pulse, setPulse] = useState(0);
  const [lit, setLit] = useState(false);

  useEffect(() => {
    if (!last || last.ts === seen.current) return;
    seen.current = last.ts;
    setPulse((n) => n + 1);
    setLit(true);
    const id = setTimeout(() => setLit(false), 1800);
    return () => clearTimeout(id);
  }, [last]);

  if (!mcp?.enabled) return null;
  const problem = !mcp.running && mcp.lastError;
  const title = problem
    ? t("wb.ai.error", { error: mcp.lastError ?? "" })
    : last
      ? t("wb.ai.last", { tool: last.tool, time: clockTime(last.ts) })
      : t(mcp.allowControl ? "wb.ai.onControl" : "wb.ai.onReadOnly");
  return (
    <button
      type="button"
      className={`wb-ai${mcp.allowControl ? " is-control" : ""}${lit ? " is-lit" : ""}${problem ? " is-error" : ""}`}
      onClick={() => ui.openSettings("ai")}
      title={title}
      aria-label={title}
    >
      {pulse > 0 && <span key={pulse} className="wb-ai-pulse" aria-hidden />}
      <IconSparkles size={14} aria-hidden />
      <span>{t(mcp.allowControl ? "wb.ai.control" : "wb.ai.readOnly")}</span>
    </button>
  );
}

// ── plugins in control ──

/** Which plugin the person at the computer let control the cell: always in sight while it may. */
function PluginControlChip() {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const controlling = useInstalledPlugins().filter((p) => p.control);
  if (controlling.length === 0) return null;
  const names = controlling.map((p) => localText(p.manifest.name, lang));
  const name = names.length > 1 ? `${names[0]} +${names.length - 1}` : names[0];
  const title = t("plugins.control.chipHint", { name: names.join(", ") });
  return (
    <button type="button" className="wb-ai is-control wb-plugin-control" onClick={() => openPanel("plugins")} title={title} aria-label={title}>
      <IconPlugConnected size={14} aria-hidden />
      <span>{t("plugins.control.chip", { name })}</span>
    </button>
  );
}

// ── panels ──

function AddPanelButton() {
  const t = useT();
  const ref = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const openKinds = useDock((s) => s.openKinds);
  const openIds = useDock((s) => s.openIds);
  const lang = useApp((s) => s.settings?.language ?? "en");
  const pluginPanels = usePanelPlugins();
  const items: MenuEntry[] = [
    ...listPanels().map<MenuEntry>((def) => {
      const Icon = def.icon;
      return {
        id: def.id,
        label: panelTitle(def),
        icon: <Icon size={15} stroke={1.8} />,
        checked: openKinds.includes(def.id),
        onSelect: () => openPanel(def.id),
      };
    }),
    ...pluginPanels.flatMap<MenuEntry>((p, i) => [
      ...(i === 0 ? (["separator"] as const) : []),
      {
        id: `plugin:${p.manifest.id}`,
        label: localText(p.manifest.name, lang),
        icon: <IconPlugConnected size={15} stroke={1.8} />,
        checked: openIds.includes(`plugins#${p.manifest.id}`),
        onSelect: () => openPlugin(p, lang),
      },
    ]),
    "separator",
    { id: "reset", label: t("dock.reset"), icon: <IconRestore size={15} />, onSelect: resetDockLayout },
  ];
  return (
    <>
      <button
        ref={ref}
        type="button"
        className="wb-top-btn"
        aria-haspopup="menu"
        aria-expanded={open}
        title={t("dock.addPanel.hint")}
        aria-label={t("dock.addPanel")}
        onClick={() => setOpen((v) => !v)}
      >
        <IconPlus size={15} className="wb-top-plus" />
        <IconLayoutBoardSplit size={15} className="wb-top-alt" />
        <span className="wb-top-label">{t("dock.addPanel")}</span>
      </button>
      <Menu open={open} onClose={() => setOpen(false)} anchor={ref.current} align="end" items={items} label={t("dock.addPanel")} />
    </>
  );
}

// ── STOP ──

function StopButton() {
  const t = useT();
  const lastAt = useStop((s) => s.lastAt);
  const [flash, setFlash] = useState(false);

  useEffect(() => {
    if (!lastAt) return;
    setFlash(true);
    const id = setTimeout(() => setFlash(false), 600);
    return () => clearTimeout(id);
  }, [lastAt]);

  return (
    <button
      type="button"
      className={`btn danger wb-stop${flash ? " is-flash" : ""}`}
      onClick={() => void stopEverything()}
      title={t("wb.stop.hint", { key: STOP_SHORTCUT })}
      aria-keyshortcuts="Escape"
    >
      <IconPlayerStopFilled size={16} aria-hidden />
      <span>{t("common.stopAll")}</span>
      <span className="kbd wb-stop-kbd" aria-hidden>
        {STOP_SHORTCUT}
      </span>
    </button>
  );
}
