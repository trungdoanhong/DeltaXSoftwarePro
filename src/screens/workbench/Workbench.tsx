// Workbench: top bar (project, cell state, always-visible STOP), fault banner, device rail
// and the dock of panels. The layout belongs to the project and saves itself.
// OWNER: ui-workspace.
import { useEffect } from "react";
import { useApp } from "../../store/app";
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
import "./workbench.css";

export function Workbench() {
  const guide = useGuideSession();
  const active = useDock(s => s.active);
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
      <TopBar />
      <FaultBanner />
      <FileProblems />
      <div className="wb-body">
        <DeviceRail />
        <Dock guided={!!guide?.step} />
        {guide && <Guide {...guide} active={active} setup={operatorSetupUi.open}/>}
      </div>
    </div>
  );
}
