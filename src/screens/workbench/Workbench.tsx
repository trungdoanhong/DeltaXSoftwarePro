// Workbench: top bar (project, cell state, always-visible STOP), fault banner, device rail
// and the dock of panels. The layout belongs to the project and saves itself.
// OWNER: ui-workspace.
import { useEffect, useState } from "react";
import { useApp } from "../../store/app";
import { setTaskStrip } from "../../store/taskStrip";
import { onCoreEvent } from "../../store/events";
import { Guide, useGuideSession } from "../../features/academy/Guide";
import { FileProblems } from "../../features/project/FileProblems";
import { operatorSetupUi } from "../operator/OperatorSetupDialog";
import { useDock } from "../../workspace/dockHost";
import { DeviceRail } from "./DeviceRail";
import { Dock } from "./Dock";
import { FaultBanner } from "./FaultBanner";
import { loadLayout } from "../../workspace/layoutStore";
import { TopBar } from "./TopBar";
import { usePhone } from "./useNarrow";
import "./workbench.css";

export function Workbench() {
  const guide = useGuideSession();
  const active = useDock(s => s.active);
  const phone = usePhone();
  const [drawer, setDrawer] = useState(false);
  // Read the project's layout when the workbench opens and whenever another project is
  // opened. A rename keeps the folder, so the panels on screen stay as they are.
  useEffect(() => {
    let path = useApp.getState().project?.path ?? null;
    void loadLayout({ fresh: true });
    return onCoreEvent("project", (e) => {
      if (e.project.path === path) return;
      path = e.project.path;
      void loadLayout();
    });
  }, []);

  return (
    <div className="wb">
      <TopBar devicesOpen={drawer} onDevices={() => setDrawer((open) => !open)} />
      <FaultBanner />
      <FileProblems />
      <div className="wb-strip" ref={setTaskStrip} />
      <div className="wb-body">
        <DeviceRail drawer={phone ? drawer : null} onClose={() => setDrawer(false)} />
        <Dock guided={!!guide?.step} />
        {guide && <Guide {...guide} active={active} setup={operatorSetupUi.open}/>}
      </div>
    </div>
  );
}
