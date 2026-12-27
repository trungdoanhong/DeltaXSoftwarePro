// The sealed frame a plugin's page runs in, and the window's side of its calls.
//
// `sandbox="allow-scripts"` without `allow-same-origin`: the page has no origin of its own,
// so it cannot read the app's window, storage or commands. In the app the shell serves it
// at `dxplugin://` with a policy that allows no network; the browser mock gives the page
// itself. Only messages from this frame's own window are answered (`bridge.ts`).
// OWNER: ui-plugins.

import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { modeBlock } from "../../api/motionReadiness";
import { toApiError } from "../../api/errors";
import { ErrorNote } from "../../components/ErrorNote";
import { previewCore, previews, type Preview } from "./remotePreview";
import { projectCore } from "./remoteProject";
import { sourceReady } from "./replay";
import { api } from "../../api";
import type { ApiError, CellState, DeviceId, DryRunReport, JogLease, PluginFrameSource, PluginInfo, ProgramId } from "../../api/types";
import { PLUGIN_SDK } from "../../api/pluginTypes";
import { t, useT } from "../../i18n";
import { withEscStop } from "./escStop";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { openPanel } from "../../workspace/panels";
import type { DryScene } from "../dryview/load";
import { plannedReport } from "../dryview/model";
import { dryView, useDryView } from "../dryview/store";
import { robot3dUi } from "../robot3d/robot3dStore";
import { DoorConfirm } from "../access/DoorConfirm";
import { phoneDrive } from "../phone/drive";
import { phoneCall, watchPhone } from "../phone/forPlugins";
import { useTouch } from "../touch/touchStore";
import { stopEverything, useStop } from "../stop/stop";
import { DX, PAGE_COLORS, answer, parseRequest, type Host, type PluginContext } from "./bridge";

const SampleView = lazy(() => import("../robot3d/Robot3DView"));

function currentColors(): { theme: "light" | "dark"; colors: Record<string, string> } {
  const style = getComputedStyle(document.documentElement);
  const colors: Record<string, string> = {};
  for (const name of PAGE_COLORS) colors[name] = style.getPropertyValue(`--${name}`).trim();
  return { theme: style.colorScheme.includes("dark") ? "dark" : "light", colors };
}

/** Bumps when the light / dark look of the window changes (the setting or the OS). */
function useThemeKey(): number {
  const theme = useApp((s) => s.settings?.theme);
  const [os, setOs] = useState(0);
  useEffect(() => {
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const changed = () => setOs((n) => n + 1);
    media.addEventListener("change", changed);
    return () => media.removeEventListener("change", changed);
  }, []);
  return useMemo(() => os + (theme === "dark" ? 1000 : theme === "light" ? 2000 : 0), [os, theme]);
}

/**
 * What a page reading the project would see change: the robots (added, connected, homed,
 * renamed, tools and frames edited) and the taught points. Not positions, which change all the time: a page asks
 * for those when it needs them.
 */
function projectKeyOf(s: ReturnType<typeof useApp.getState>): string {
  const robots = s.deviceOrder.map((id) => {
    const d = s.devices[id];
    if (!d) return id;
    const o = d.config.options;
    const setup = JSON.stringify([o.frames, o.frameName, o.tools, o.toolName, o.toolLength, o.toolOffset]);
    return `${id}:${d.config.name}:${d.connection}:${d.state.robot?.homed ?? ""}:${setup}`;
  });
  const points = Object.values(s.vars)
    .filter((v) => v.value.type === "point3")
    .map((v) => `${v.name}=${JSON.stringify(v.value)}`)
    .sort();
  return `${s.project?.path ?? ""}|${robots.join(",")}|${points.join(",")}`;
}

function readySource(id: string) {
  return sourceReady(useApp.getState().devices[id as DeviceId]);
}

/** A plugin's dry run or planned path played on the robot in the Workspace panel's 3D view. */
function showIn3d(report: DryRunReport, name: string, device: DeviceId, scene: DryScene | null = null) {
  const source = scene?.weld?.sourceId;
  if (source && !readySource(source)) throw { code: "busy", message: t("dryview.weld.lost") };
  dryView.show({ report, program: "" as ProgramId, programName: name, device, scene });
  if (source) {
    const shown = useDryView.getState().shown;
    const off = useApp.subscribe(() => {
      if (useDryView.getState().shown === shown && !readySource(source)) {
        dryView.close();
        ui.toast("error", t("dryview.weld.lost"));
      }
    });
    const unwatch = useDryView.subscribe(s => {
      if (s.shown !== shown) { off(); unwatch(); }
    });
  }
  ui.setActiveDevice(device);
  robot3dUi.setShow(true);
  openPanel("workspace");
}

export function PluginFrame({ plugin, preview }: { plugin: PluginInfo; preview?: Preview }) {
  const t = useT();
  const frame = useRef<HTMLIFrameElement>(null);
  const [source, setSource] = useState<PluginFrameSource | null>(null);
  const [failed, setFailed] = useState<ApiError | null>(null);
  const language = useApp((s) => s.settings?.language ?? "en");
  const themeKey = useThemeKey();
  const touch = useTouch((s) => s.active);
  // A sample page never sees the project; the other bundled pages work on it.
  const sample = preview && !preview.live ? preview : undefined;
  const projectKey = useApp(sample ? () => "" : projectKeyOf);
  const sampleCore = useMemo(() => sample && previewCore(sample), [sample]);
  const id = plugin.manifest.id;
  const core = useMemo(
    () =>
      preview
        ? projectCore(plugin.manifest, previews.map((p) => p.plugin.manifest))
        : (method: string, params: unknown) => api.pluginCall(id, method, params),
    [preview, plugin.manifest, id],
  );

  useEffect(() => {
    let live = true;
    setSource(null);
    setFailed(null);
    (preview ? preview.load() : api.pluginFrame(id)).then(
      (next) => live && setSource(next),
      (e) => live && setFailed(toApiError(e)),
    );
    return () => {
      live = false;
    };
  }, [id, plugin.sha256, plugin.enabled, preview]);

  // The phone: told to the page from its first `phone.*` call, until it goes away.
  const owner = useMemo(() => Symbol(id), [id, plugin.sha256, plugin.enabled]);
  const loaded = useRef<HTMLIFrameElement | null>(null);
  const phoneWatch = useRef<(() => void) | null>(null);
  useEffect(
    () => () => {
      phoneWatch.current?.();
      phoneWatch.current = null;
    },
    [owner],
  );
  useEffect(() => {
    if (!plugin.control) phoneDrive.off(owner);
  }, [owner, plugin.control]);
  const controlAllowed = async () => {
    const { allowed, cell } = (await api.pluginCall(id, "control.state", null)) as { allowed: boolean; cell: CellState };
    if (cell.interlock) throw { code: "emergencyStop", message: cell.interlock.message } satisfies ApiError;
    const held = modeBlock(cell);
    if (held) {
      const code = held === "fault" ? "cellFaulted" : held === "programRunning" ? "cellAuto" : "busy";
      throw { code, message: "the cell is not ready for manual motion" } satisfies ApiError;
    }
    return allowed === true;
  };

  // The remote door opens only after the person at the computer said so.
  const [askDoor, setAskDoor] = useState(false);
  const doorAnswer = useRef<((open: boolean) => void) | null>(null);
  const answerDoor = (open: boolean) => {
    doorAnswer.current?.(open);
    doorAnswer.current = null;
    setAskDoor(false);
  };
  const openDoor = () =>
    new Promise<boolean>((resolve) => {
      doorAnswer.current?.(false);
      doorAnswer.current = resolve;
      setAskDoor(true);
    });
  // A page that went away gets no door.
  useEffect(() => () => answerDoor(false), [owner]);

  // The window's side: answer this frame's calls, nobody else's.
  const replaySource = useRef<string | undefined>(undefined);
  useEffect(() => {
    const stopReplay = () => {
      replaySource.current = undefined;
      frame.current?.contentWindow?.postMessage({ dx: DX, event: "stop" }, "*");
    };
    const unstop = useStop.subscribe((s, prev) => {
      if (s.sending > prev.sending) stopReplay();
    });
    const unwatch = useApp.subscribe(() => {
      if (replaySource.current && !readySource(replaySource.current)) stopReplay();
    });
    return () => { unstop(); unwatch(); replaySource.current = undefined; };
  }, [owner]);

  // Keep sample paths out of the live Workspace, even if a device has the same id.
  const [plot, setPlot] = useState<{ report: DryRunReport; name: string; scene: DryScene | null } | null>(null);
  const hostRef = useRef<Host | null>(null);
  const context = (): PluginContext => ({ sdk: PLUGIN_SDK, language, inlineReplay: true, ...currentColors() });
  const stop = () => void stopEverything();
  hostRef.current = sampleCore ? {
    plugin, t, context, stop,
    core: sampleCore,
    inlineReplay: () => {}, // Weld draws its own replay inside the frame.
    showDryRun: (report, name, _device, scene) => {
      if (report.devices[0]?.robot?.path?.length) setPlot({ report, name, scene });
    },
    showPath: path => {
      const robot = sample?.sample.robots.find(r => r.id === path.device && r.simulated);
      if (robot) setPlot({
        report: plannedReport(robot.id, robot.name, robot.model, path.points),
        name: path.name, scene: null,
      });
    },
    openProgram: () => { throw { code: "unsupported", message: t("plugins.previewOnly") }; },
  } : {
    plugin,
    t,
    context,
    core: async (method, params) => {
      const stop = useStop.getState();
      const result = await core(method, params);
      if (method === "programs.dryRun" && (stop.sending || useStop.getState() !== stop)) {
        throw { code: "cancelled", message: t("stop.sent") };
      }
      // A project event to the frame is debounced. Guard Workspace replay here too.
      if (method === "programs.dryRun" && projectKey !== projectKeyOf(useApp.getState())) {
        throw { code: "cancelled", message: t("error.cancelled") };
      }
      return result;
    },
    openProgram: (program) => {
      ui.setActiveProgram(program);
      openPanel("program");
    },
    stop,
    pickOpen: async (extensions) => (await api.pickFiles({ title: plugin.manifest.name.en, extensions })).at(0) ?? null,
    pickSave: (name, extension) => api.pickSaveFile({ title: plugin.manifest.name.en, defaultName: name, extension }),
    pickFolder: () => api.pickFolder(plugin.manifest.name.en),
    inlineReplay: (scene) => {
      const source = scene?.weld?.sourceId;
      if (source && !readySource(source)) throw { code: "busy", message: t("dryview.weld.lost") };
      replaySource.current = source;
    },
    showDryRun: (report, name, device, scene) => {
      const robot = device ?? report.devices.find((d) => d.robot?.path?.length)?.id ?? null;
      if (robot) showIn3d(report, `${plugin.manifest.name.en}: ${name}`, robot, scene);
    },
    phone: (method, params) => {
      phoneWatch.current ??= watchPhone(
        owner,
        (view) => frame.current?.contentWindow?.postMessage({ dx: DX, event: "phone", data: view }, "*"),
        controlAllowed,
      );
      return phoneCall(method, params, {
        owner,
        controlAllowed,
        openDoor,
        follow: async (request) => (await api.pluginCall(id, "phone.follow", request)) as JogLease,
      });
    },
    showPath: (path) => {
      const info = useApp.getState().devices[path.device];
      const label = path.name || plugin.manifest.name.en;
      const report = plannedReport(path.device, info?.config.name ?? path.device, info?.config.profile ?? "", path.points);
      showIn3d(report, `${plugin.manifest.name.en}: ${label}`, path.device);
    },
  };

  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const win = frame.current?.contentWindow;
      if (!win || event.source !== win) return;
      const request = parseRequest(event.data);
      const host = hostRef.current;
      if (!request || !host) return;
      void answer(request, host).then((reply) => {
        // The frame may have gone (closed panel) or loaded something else.
        if (frame.current?.contentWindow === win) win.postMessage(reply, "*");
      });
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, []);

  // Tell the page the language and the look, now and whenever they change.
  const sendContext = () => {
    const host = hostRef.current;
    frame.current?.contentWindow?.postMessage({ dx: DX, event: "context", data: host?.context() }, "*");
  };
  useEffect(sendContext, [language, themeKey, touch]);

  // Tell it the project changed; it reads what it may (`project.info` checks the permission).
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    const timer = window.setTimeout(() => frame.current?.contentWindow?.postMessage({ dx: DX, event: "project" }, "*"), 300);
    return () => window.clearTimeout(timer);
  }, [projectKey]);

  if (failed) return <ErrorNote error={failed} />;
  if (!source) return <div className="plg-frame-note muted">{t("plugins.frame.loading")}</div>;
  const page = (
    <iframe
      ref={frame}
      className="plg-frame"
      title={plugin.manifest.name.en}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      allow=""
      onLoad={(event) => {
        // Reloading a document can keep the iframe and its WindowProxy alive.
        if (loaded.current === event.currentTarget) phoneDrive.release(owner);
        loaded.current = event.currentTarget;
        sendContext();
      }}
      {...("src" in source ? { src: source.src } : { srcDoc: withEscStop(source.srcdoc) })}
    />
  );
  const device = plot?.report.devices[0];
  const path = device?.robot?.path;
  return <>
    {page}
    <DoorConfirm open={askDoor} plugin={plugin.manifest.name[language] ?? plugin.manifest.name.en} onDone={(status) => answerDoor(status !== null)} />
    {sample && plot && device && path && (
      <div className="plg-plot scroll">
        <div className="row">
          <strong className="grow">{plot.name}</strong>
          <button className="btn" onClick={() => setPlot(null)}>{t("common.close")}</button>
        </div>
        <Suspense fallback={t("plugins.frame.loading")}>
          <SampleView profile={device.profile} profileName={device.name} geometry={null}
            pos={path[0]} ws={null} points={[]} axes={[]} playback={{ path, hits: [] }}
            load={plot.scene ? { scene: plot.scene, path } : null} />
        </Suspense>
      </div>
    )}
  </>;
}
