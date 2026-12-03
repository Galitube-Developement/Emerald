import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import "./styles.css";
import "./ripple";

async function start() {
  // `npm run dev:mock` runs the interface in a browser without the Rust side.
  if (import.meta.env.VITE_MOCK === "1") (await import("./mock")).installMock();
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}
void start();
