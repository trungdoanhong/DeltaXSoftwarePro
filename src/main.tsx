// OWNER: ui-core.
import React from "react";
import ReactDOM from "react-dom/client";
import "./styles/tokens.css";
import "./styles/base.css";
import "./panels";
import "./panels/control/actions";
import { App } from "./App";
import { OnScreenKeyboard } from "./features/touch/OnScreenKeyboard";
import { start } from "./features/access/start";
import { ui } from "./store/ui";
import { useAccess } from "./features/access/accessStore";
import { stopEverything } from "./features/stop/stop";
import { installStopShortcut } from "./features/stop/shortcut";

// The paired operator screen has no command palette. Both doors need the same STOP.
const removeStopShortcut = installStopShortcut(window, () => {
  if (!useAccess.getState().needsPairing) void stopEverything();
});
if (import.meta.hot) import.meta.hot.dispose(removeStopShortcut);

void start().catch(ui.toastError);

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
    <OnScreenKeyboard />
  </React.StrictMode>,
);
