// OWNER: ui-core.
import React from "react";
import ReactDOM from "react-dom/client";
import "./styles/tokens.css";
import "./styles/base.css";
import "./panels";
import "./panels/control/actions";
import { App } from "./App";
import { start } from "./features/access/start";
import { ui } from "./store/ui";

void start().catch(ui.toastError);

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
