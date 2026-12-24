import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import ErrorBoundary from "./components/ErrorBoundary";
import DialogService from "./components/DialogService";
import { installBrowserKeyFilter } from "./lib/browserKeys";
import { installContextMenuFilter } from "./lib/nativeContextMenu";
import { clearRouteFailure, markRouteFailed, router } from "./lib/router";
import "./App.css";

async function renderApp() {
  if (import.meta.env.MODE === "e2e") {
    await import("@wdio/tauri-plugin");
  }
  installContextMenuFilter();
  installBrowserKeyFilter();

  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      {/* An interface failure outside a page can leave the app on Home. */}
      <ErrorBoundary
        onError={() => markRouteFailed(router.route)}
        onRetry={clearRouteFailure}
        onBack={(reset) => {
          router.restartAt({ page: "home" });
          reset();
        }}
        backLabel="Go to Home"
      >
        <DialogService>
          <App />
        </DialogService>
      </ErrorBoundary>
    </React.StrictMode>,
  );
}

void renderApp();
