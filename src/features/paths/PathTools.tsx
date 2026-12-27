// The path tools' dialogs, mounted once for the whole app. A dialog is created when it
// opens, so it starts from the project as it is then. OWNER: ui-paths.
import type { ReactNode } from "react";
import { DrawingDialog } from "./DrawingDialog";
import { TrayDialog } from "./TrayDialog";
import { usePathsUi } from "./pathsUi";

export function PathTools({ forArm }: { forArm?: ReactNode }) {
  const tool = usePathsUi((s) => s.tool);
  if (tool === "tray") return <TrayDialog forArm={forArm} />;
  if (tool === "drawing") return <DrawingDialog />;
  return null;
}
