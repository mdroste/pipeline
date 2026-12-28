// Development-only full-app fixture. See app-full-shim.ts for the fake IPC.
import "./app-full-shim";
import { useEffect } from "react";
import { router, restoreRoute } from "../src/lib/router";
import { createRoot } from "react-dom/client";
import App from "../src/App";
import ErrorBoundary from "../src/components/ErrorBoundary";
import DialogService from "../src/components/DialogService";
import "katex/dist/katex.min.css";
import "../src/App.css";

// Visit the requested fixture page independently of the normal startup preference.
function VisitPage() {
  useEffect(() => {
    const query = new URLSearchParams(location.search);
    if ((query.has("reviews") || query.has("returning")) && query.has("page")) {
      const route = restoreRoute(localStorage);
      if (route) void router.navigate(route);
    }
  }, []);
  return null;
}

createRoot(document.getElementById("root")!).render(
  <ErrorBoundary>
    <DialogService>
      <App />
      <VisitPage />
    </DialogService>
  </ErrorBoundary>,
);
