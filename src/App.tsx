// App root: start screen or workbench, plus the global overlays.
// OWNER: ui-core.
import "./App.css";
import { Spinner } from "./components/Spinner";
import { Toasts } from "./components/Toasts";
import { ImportWizard } from "./features/import/ImportWizard";
import { CommandPalette } from "./features/palette/CommandPalette";
import { SettingsModal } from "./features/settings/SettingsModal";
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
  return view === "start" ? <StartScreen /> : <Workbench />;
}

export function App() {
  const ready = useApp((s) => s.ready);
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
      <CommandPalette />
      <Toasts />
    </>
  );
}
