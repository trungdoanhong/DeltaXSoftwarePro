// App root: start screen, workbench or operator screen, plus the global overlays.
// OWNER: ui-core.
import "./App.css";
import { useEffect } from "react";
import { Spinner } from "./components/Spinner";
import { Toasts } from "./components/Toasts";
import { isRemoteOperator, useAccess } from "./features/access/accessStore";
import { OfflineBanner } from "./features/access/OfflineBanner";
import { PairScreen } from "./features/access/PairScreen";
import { CommandPalette } from "./features/palette/CommandPalette";
import { SafetyIntro } from "./features/safety/SafetyIntro";
import { SettingsModal } from "./features/settings/SettingsModal";
import { checkForUpdate } from "./features/settings/updates";
import { OperatorScreen } from "./screens/operator/OperatorScreen";
import { PathTools } from "./features/paths/PathTools";
import { PalletInstead } from "./features/plugins/PalletInstead";
import { OperatorSetupDialog } from "./screens/operator/OperatorSetupDialog";
import { StartScreen } from "./screens/start/StartScreen";
import { Workbench } from "./screens/workbench/Workbench";
import { useApp } from "./store/app";
import { useUi } from "./store/ui";
import { getPanel } from "./workspace/panels";

/** Dev aid: `?panel=<id>` shows one registered panel full-window (no workbench needed). */
const soloPanel = new URLSearchParams(window.location.search).get("panel");

function Main({ operatorOnly }: { operatorOnly: boolean }) {
  const view = useUi((s) => s.view);
  const solo = soloPanel ? getPanel(soloPanel) : undefined;
  // A paired browser that is an operator gets the operator screen, whatever was showing.
  if (operatorOnly) return <OperatorScreen />;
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
  const needsPairing = useAccess((s) => s.needsPairing);
  const status = useAccess((s) => s.status);
  // The app updates itself only at its own window, never from a browser at the remote door.
  const atTheApp = status?.door === "local";
  useEffect(() => {
    if (!ready || !releaseBuild || !atTheApp) return;
    const timer = setTimeout(() => void checkForUpdate(true), UPDATE_CHECK_DELAY_MS);
    return () => clearTimeout(timer);
  }, [ready, releaseBuild, atTheApp]);
  if (needsPairing) {
    // A browser at the remote door that is not paired: nothing of the cell is shown.
    return (
      <>
        <PairScreen />
        <Toasts />
      </>
    );
  }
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
  if (isRemoteOperator(status)) {
    return (
      <>
        <Main operatorOnly />
        <OfflineBanner />
        <Toasts />
      </>
    );
  }
  return (
    <>
      <Main operatorOnly={false} />
      <SettingsModal />
      <OperatorSetupDialog />
      <PathTools forArm={<PalletInstead />} />
      <SafetyIntro />
      <CommandPalette />
      <OfflineBanner />
      <Toasts />
    </>
  );
}
