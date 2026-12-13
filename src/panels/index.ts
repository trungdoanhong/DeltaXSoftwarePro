// Registers the built-in panels. Import this once (main.tsx) before rendering.
// OWNER: lead (contract). Each panel's folder belongs to the agent named below.

import { IconAdjustmentsHorizontal, IconBook2, IconChartBar, IconCode, IconDeviceMobile, IconEye, IconPlugConnected, IconRadar2, IconTerminal2, IconVariable } from "@tabler/icons-react";
import { PhonePanel } from "../features/phone/PhonePanel"; // ui-phone
import { PluginsPanel } from "../features/plugins/PluginsPanel"; // ui-plugins
import { registerPanel } from "../workspace/panels";
import { ConsolePanel } from "./console/ConsolePanel"; // ui-core
import { ControlPanel } from "./control/ControlPanel"; // ui-core
import { ProductionPanel } from "./production/ProductionPanel"; // ui-production
import { ProgramPanel } from "./program/ProgramPanel"; // ui-program
import { ReferencePanel } from "./reference/ReferencePanel"; // ui-program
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
  // Open in a low strip: a newcomer sees what is sent and answered, and where to type a command.
  defaultOpen: true,
});
registerPanel({
  id: "variables",
  titleKey: "panel.variables.title",
  icon: IconVariable,
  component: VariablesPanel,
  defaultPosition: "right",
  // A tab next to Workspace: programs and taught points live in variables.
  defaultOpen: true,
});
registerPanel({
  id: "reference",
  titleKey: "panel.reference.title",
  icon: IconBook2,
  component: ReferencePanel,
  defaultPosition: "right",
  // Opened from the program editor's toolbar, or under "+ Add panel".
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
  // A tab of the default layout, so a newcomer sees that the app has a camera. Its live
  // picture pauses while the tab is hidden.
  defaultOpen: true,
});
registerPanel({
  id: "production",
  titleKey: "panel.production.title",
  icon: IconChartBar,
  component: ProductionPanel,
  defaultPosition: "center",
  // A tab of the default layout, so a newcomer finds the numbers of the runs.
  defaultOpen: true,
});
registerPanel({
  id: "plugins",
  titleKey: "panel.plugins.title",
  icon: IconPlugConnected,
  // Without parameters the list of plugins; opened for one plugin (`{ plugin, title }`, a
  // tab of its own), that plugin's page.
  component: PluginsPanel,
  defaultPosition: "center",
  // A tab of the default layout, so a newcomer finds the plugin store.
  defaultOpen: true,
});
registerPanel({
  id: "phone",
  titleKey: "panel.phone.title",
  icon: IconDeviceMobile,
  component: PhonePanel,
  defaultPosition: "center",
  // Under "+ Add panel": a phone tracked over a printed sheet moves a robot's tool (stage 39).
  defaultOpen: false,
});
