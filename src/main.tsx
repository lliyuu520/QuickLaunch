import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import "./styles.css";

// The launcher is a single window: no reload gestures, no context menu.
document.addEventListener("contextmenu", (event) => event.preventDefault());

const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);

if (import.meta.env.DEV) {
  root.render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
} else {
  // Production build: no StrictMode double-invoke, no dev tooling.
  root.render(<App />);
}
