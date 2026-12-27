// Device rail: every device of the project with its state at a glance. Click selects the
// device the panels work with; the menu holds connect / rename / edit link / change model /
// remove.
// Collapses to icons (by hand, and by itself on narrow windows).
// OWNER: ui-workspace.
import { useEffect, useRef, useState, type MouseEvent as ReactMouseEvent } from "react";
import { isQuarantined } from "../../api/motionReadiness";
import {
  IconDots,
  IconLayoutSidebarLeftCollapse,
  IconLayoutSidebarLeftExpand,
  IconLink,
  IconPencil,
  IconPlug,
  IconPlugConnected,
  IconPlugConnectedX,
  IconPlus,
  IconReplace,
  IconTrash,
} from "@tabler/icons-react";
import { api } from "../../api";
import type { DeviceInfo } from "../../api/types";
import { errorText } from "../../components/format";
import { Menu, type MenuEntry } from "../../components/Menu";
import { useT } from "../../i18n";
import { useApp, useDevices } from "../../store/app";
import { simulatorSizes } from "./deviceForm";
import { ui, useUi } from "../../store/ui";
import { AddDeviceDialog } from "./AddDeviceDialog";
import { ChangeModelDialog, EditLinkDialog, RemoveDeviceDialog, RenameDeviceDialog } from "./DeviceDialogs";
import { DeviceIcon } from "../../components/DeviceIcon";
import { describeLink } from "../../components/format";
import { deviceTone } from "./deviceText";
import { setRailCollapsed, useLayout } from "../../workspace/layoutStore";
import { useNarrow } from "./useNarrow";

type DeviceDialog = { type: "rename" | "link" | "model" | "remove"; id: string } | null;

/** `drawer`: on a phone, whether the rail is open over the panels; null where it always shows. */
export function DeviceRail({ drawer = null, onClose }: { drawer?: boolean | null; onClose?(): void }) {
  const t = useT();
  const devices = useDevices();
  const active = useUi((s) => s.activeDevice);
  const cell = useApp((s) => s.cell);
  const profiles = useApp((s) => s.profiles);
  const byHand = useLayout((s) => s.railCollapsed);
  const narrow = useNarrow();
  const inDrawer = drawer !== null;
  const collapsed = !inDrawer && (byHand || narrow);
  const adding = useUi((s) => s.addDeviceOpen);
  const [dialog, setDialog] = useState<DeviceDialog>(null);
  const [menu, setMenu] = useState<{ id: string; anchor: HTMLElement } | null>(null);
  const [pending, setPending] = useState<Record<string, boolean>>({});

  const menuDevice = menu ? devices.find((d) => d.config.id === menu.id) : undefined;
  const dialogDevice = dialog ? devices.find((d) => d.config.id === dialog.id) : undefined;

  // A dialog about a device that disappeared has nothing left to show.
  useEffect(() => {
    if (dialog && !dialogDevice) setDialog(null);
  }, [dialog, dialogDevice]);

  /** Run one connection call for a device; the result arrives as device events. */
  const act = async (id: string, call: () => Promise<unknown>) => {
    setPending((p) => ({ ...p, [id]: true }));
    try {
      await call();
    } catch (e) {
      ui.toastError(e);
    } finally {
      setPending((p) => {
        const next = { ...p };
        delete next[id];
        return next;
      });
    }
  };

  const menuItems = (device: DeviceInfo): MenuEntry[] => {
    const id = device.config.id;
    const held = isQuarantined(device, cell);
    const busy = pending[id] === true;
    const items: MenuEntry[] = [];
    if (held) {
      items.push({
        id: "reconnect",
        label: t("rail.menu.reconnect"),
        icon: <IconPlugConnected size={15} />,
        disabled: busy,
        onSelect: () => void act(id, () => api.cellRecoverDevice(id)),
      });
    } else if (device.connection === "disconnected" || device.connection === "lost") {
      items.push({
        id: "connect",
        label: t("common.connect"),
        icon: <IconPlug size={15} />,
        disabled: busy,
        onSelect: () => void act(id, () => api.connectDevice(id)),
      });
    }
    if (device.connection !== "disconnected") {
      items.push({
        id: "disconnect",
        label: t(device.connection === "connected" || device.connection === "lost" ? "common.disconnect" : "rail.menu.cancelConnect"),
        icon: <IconPlugConnectedX size={15} />,
        onSelect: () => void act(id, () => api.disconnectDevice(id)),
      });
    }
    items.push(
      "separator",
      {
        id: "autoConnect",
        label: t("rail.menu.autoConnect"),
        checked: device.config.autoConnect,
        title: t("rail.menu.autoConnect.hint"),
        onSelect: () =>
          void act(id, () => api.updateDevice({ ...device.config, autoConnect: !device.config.autoConnect })),
      },
      { id: "rename", label: t("rail.menu.rename"), icon: <IconPencil size={15} />, onSelect: () => setDialog({ type: "rename", id }) },
      { id: "link", label: t("rail.menu.link"), icon: <IconLink size={15} />, onSelect: () => setDialog({ type: "link", id }) },
      {
        id: "model",
        label: t(simulatorSizes(profiles, device.config).length > 0 ? "rail.menu.size" : "rail.menu.model"),
        icon: <IconReplace size={15} />,
        onSelect: () => setDialog({ type: "model", id }),
      },
      "separator",
      {
        id: "remove",
        label: t("rail.menu.remove"),
        icon: <IconTrash size={15} />,
        danger: true,
        onSelect: () => setDialog({ type: "remove", id }),
      },
    );
    return items;
  };

  const openMenu = (id: string, anchor: HTMLElement) => setMenu((m) => (m?.id === id ? null : { id, anchor }));

  return (
    <>
    {drawer && <div className="wb-rail-shade" onClick={onClose} />}
    <aside
      id="wb-rail"
      className={`wb-rail${collapsed ? " is-collapsed" : ""}${inDrawer ? " is-drawer" : ""}`}
      hidden={drawer === false}
      aria-label={t("rail.title")}
    >
      <div className="wb-rail-head">
        {!collapsed && <span className="wb-rail-title">{t("rail.title")}</span>}
        {!narrow && (
          <button
            type="button"
            className="ws-icon-btn sm"
            onClick={() => setRailCollapsed(!byHand)}
            aria-expanded={!collapsed}
            aria-label={t(collapsed ? "rail.expand" : "rail.collapse")}
            title={t(collapsed ? "rail.expand" : "rail.collapse")}
          >
            {collapsed ? <IconLayoutSidebarLeftExpand size={15} /> : <IconLayoutSidebarLeftCollapse size={15} />}
          </button>
        )}
      </div>

      {devices.length === 0 ? (
        !collapsed && (
          <div className="wb-rail-empty">
            <div className="wb-rail-empty-title">{t("rail.empty.title")}</div>
            <div>{t("rail.empty.hint")}</div>
          </div>
        )
      ) : (
        <ul className="wb-rail-list">
          {devices.map((device) => (
            <DeviceRow
              key={device.config.id}
              device={device}
              active={device.config.id === active}
              held={isQuarantined(device, cell)}
              collapsed={collapsed}
              menuOpen={menu?.id === device.config.id}
              onSelect={() => {
                ui.setActiveDevice(device.config.id);
                onClose?.();
              }}
              onMenu={(anchor) => openMenu(device.config.id, anchor)}
            />
          ))}
        </ul>
      )}

      <div className="wb-rail-foot">
        <button
          type="button"
          className={collapsed ? "ws-icon-btn" : "btn wb-rail-add"}
          onClick={() => {
            useUi.setState({ addDeviceOpen: true });
            onClose?.();
          }}
          aria-label={collapsed ? t("rail.add") : undefined}
          title={collapsed ? t("rail.add") : undefined}
        >
          <IconPlus size={15} aria-hidden />
          {!collapsed && t("rail.add")}
        </button>
      </div>
    </aside>

      <Menu
        open={menu !== null && menuDevice !== undefined}
        onClose={() => setMenu(null)}
        anchor={menu?.anchor ?? null}
        items={menuDevice ? menuItems(menuDevice) : []}
        label={menuDevice ? t("rail.menu", { name: menuDevice.config.name }) : undefined}
      />
      {adding && <AddDeviceDialog onClose={ui.closeAddDevice} />}
      {dialog?.type === "rename" && dialogDevice && <RenameDeviceDialog device={dialogDevice} onClose={() => setDialog(null)} />}
      {dialog?.type === "link" && dialogDevice && <EditLinkDialog device={dialogDevice} onClose={() => setDialog(null)} />}
      {dialog?.type === "model" && dialogDevice && <ChangeModelDialog device={dialogDevice} onClose={() => setDialog(null)} />}
      {dialog?.type === "remove" && dialogDevice && <RemoveDeviceDialog device={dialogDevice} onClose={() => setDialog(null)} />}
    </>
  );
}

function DeviceRow({
  device,
  active,
  held,
  collapsed,
  menuOpen,
  onSelect,
  onMenu,
}: {
  device: DeviceInfo;
  active: boolean;
  held: boolean;
  collapsed: boolean;
  menuOpen: boolean;
  onSelect(): void;
  onMenu(anchor: HTMLElement): void;
}) {
  const t = useT();
  const mainRef = useRef<HTMLButtonElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  const tone = deviceTone(device, held);
  const state = held ? t("rail.state.held") : t(`connection.${device.connection}`);
  const where = describeLink(device.config.link, t);
  const summary = `${device.config.name} — ${state} (${where})`;

  const onContextMenu = (e: ReactMouseEvent) => {
    e.preventDefault();
    onMenu((collapsed ? mainRef.current : moreRef.current) ?? (e.currentTarget as HTMLElement));
  };

  return (
    <li className={`wb-device${active ? " is-active" : ""}${menuOpen ? " is-menu" : ""}`} onContextMenu={onContextMenu}>
      <button
        ref={mainRef}
        type="button"
        className="wb-device-main"
        aria-pressed={active}
        aria-label={collapsed ? summary : undefined}
        title={collapsed ? summary : held ? (device.queue.quarantineReason ?? undefined) : (device.lastError ? errorText(device.lastError, t) : undefined)}
        onClick={onSelect}
      >
        <span className="wb-device-icon" aria-hidden>
          <DeviceIcon kind={device.config.kind} />
          <span className={`wb-device-dot is-${tone}`} />
        </span>
        {!collapsed && (
          <span className="wb-device-text">
            <span className="wb-device-name">{device.config.name}</span>
            <span className={`wb-device-state is-${tone}`}>
              {held ? (
                <span className="chip warn">{t("rail.badge.held")}</span>
              ) : device.connection === "lost" ? (
                <span className="chip bad">{t("rail.badge.lost")}</span>
              ) : (
                state
              )}
              <span className="wb-device-where">{where}</span>
            </span>
          </span>
        )}
      </button>
      {!collapsed && (
        <button
          ref={moreRef}
          type="button"
          className="ws-icon-btn sm wb-device-more"
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          aria-label={t("rail.menu", { name: device.config.name })}
          title={t("rail.more")}
          onClick={(e) => onMenu(e.currentTarget)}
        >
          <IconDots size={15} />
        </button>
      )}
    </li>
  );
}
