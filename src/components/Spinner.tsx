// A small rotating "busy" mark. OWNER: ui-core.
import { IconLoader2 } from "@tabler/icons-react";
import "./components.css";

export function Spinner({ size = 14 }: { size?: number }) {
  return <IconLoader2 className="ui-spin" size={size} aria-hidden />;
}
