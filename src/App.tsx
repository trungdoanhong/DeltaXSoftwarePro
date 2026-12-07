// App root: start screen, workbench or operator screen, plus the global overlays.
// OWNER: ui-core.
import "./App.css";
import { useEffect } from "react";
import { Spinner } from "./components/Spinner";
import { Toasts } from "./components/Toasts";
import { ImportWizard } from "./features/import/ImportWizard";
import { CommandPalette } from "./features/palette/CommandPalette";
import { SafetyIntro } from "./features/safety/SafetyIntro";
import { SettingsModal } from "./features/settings/SettingsModal";
import { checkForUpdate } from "./features/settings/updates";
import { OperatorScreen } from "./screens/operator/OperatorScreen";
import { PathTools } from "./features/paths/PathTools";
import { OperatorSetupDialog } from "./screens/operator/OperatorSetupDialog";
import { StartScreen } from "./screens/start/StartScreen";
import { Workbench } from "./screens/workbench/Workbench";
import { useApp } from "./store/app";
import { useUi } from "./store/ui";
import { getPanel } from "./workspace/panels";

/** Dev aid: `?panel=<id>` shows one registered panel full-window (no workbench needed). */
const soloPanel = new URLSearchParams(window.location.search).get("panel");

function Main() {
  const view = useUi((s) => s.view);
  const solo = soloPanel ? getPanel(soloPanel) : undefined;
  if (solo) {
    const Panel = solo.component;
    return (
      <div className="app-solo">
        <Panel panelId={`solo-${solo.id}`} />
      </div>
    );
  }
  if (view === "operator") return <OperatorScreen />;
  return view === "start" ? <StartScreen /> : <Workbench />;
}

/** Seconds after start before release builds look for a newer version (quietly if offline). */
const UPDATE_CHECK_DELAY_MS = 5000;

export function App() {
  const ready = useApp((s) => s.ready);
  const releaseBuild = useApp((s) => s.appInfo?.debugBuild === false);
  useEffect(() => {
    if (!ready || !releaseBuild) return;
    const timer = setTimeout(() => void checkForUpdate(true), UPDATE_CHECK_DELAY_MS);
    return () => clearTimeout(timer);
  }, [ready, releaseBuild]);
  if (!ready) {
    // Toasts are up already: if the core cannot be reached, the reason is shown here.
    return (
      <>
        <div className="app-loading" role="status" aria-busy="true">
          <Spinner size={18} />
        </div>
        <Toasts />
      </>
    );
  }
  return (
    <>
      <Main />
      <SettingsModal />
      <ImportWizard />
      <OperatorSetupDialog />
      <PathTools />
      <SafetyIntro />
      <CommandPalette />
      <Toasts />
    </>
  );
}
