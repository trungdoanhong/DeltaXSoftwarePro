// Registers the built-in panels. Import this once (main.tsx) before rendering.
// OWNER: lead (contract). Each panel's folder belongs to the agent named below.

import { IconAdjustmentsHorizontal, IconCode, IconEye, IconRadar2, IconTerminal2, IconVariable } from "@tabler/icons-react";
import { registerPanel } from "../workspace/panels";
import { ConsolePanel } from "./console/ConsolePanel"; // ui-core
import { ControlPanel } from "./control/ControlPanel"; // ui-core
import { ProgramPanel } from "./program/ProgramPanel"; // ui-program
import { VariablesPanel } from "./variables/VariablesPanel"; // ui-program
import { VisionPanel } from "./vision/VisionPanel"; // ui-vision
import { WorkspacePanel } from "./workspace/WorkspacePanel"; // ui-core

registerPanel({
  id: "control",
  titleKey: "panel.control.title",
  icon: IconAdjustmentsHorizontal,
  component: ControlPanel,
  defaultPosition: "center",
  defaultOpen: true,
});
registerPanel({
  id: "program",
  titleKey: "panel.program.title",
  icon: IconCode,
  component: ProgramPanel,
  defaultPosition: "center",
  defaultOpen: true,
});
registerPanel({
  id: "console",
  titleKey: "panel.console.title",
  icon: IconTerminal2,
  component: ConsolePanel,
  defaultPosition: "bottom",
  // Raw command traffic is for troubleshooting: one click away under "+ Add panel".
  defaultOpen: false,
});
registerPanel({
  id: "variables",
  titleKey: "panel.variables.title",
  icon: IconVariable,
  component: VariablesPanel,
  defaultPosition: "right",
  defaultOpen: false,
});
registerPanel({
  id: "workspace",
  titleKey: "panel.workspace.title",
  icon: IconRadar2,
  component: WorkspacePanel,
  defaultPosition: "right",
  defaultOpen: true,
});
registerPanel({
  id: "vision",
  titleKey: "panel.vision.title",
  icon: IconEye,
  component: VisionPanel,
  defaultPosition: "center",
  // One click away under "+ Add panel": not every cell has a camera.
  defaultOpen: false,
});
