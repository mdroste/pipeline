import { Suspense, type ReactNode } from "react";
import Spinner from "../../ui/Spinner";
import ErrorBoundary from "../ErrorBoundary";
import {
  clearRouteFailure,
  markRouteFailed,
  serializeRoute,
  type AppRoute,
} from "../../lib/router";
import { routeLocation } from "./routeLocation";

/** What the spinner says while a destination's code loads. */
export function loadingLabel(route: AppRoute) {
  if (route.page === "workspace") return "Loading project…";
  if (route.page === "main" && route.runKey) return "Loading review…";
  return `Loading ${routeLocation(route).title}…`;
}

/**
 * Renders the current destination's lazy page. A destination that fails to
 * render stays inside the content pane, so the sidebar and the rest of the
 * shell remain usable. Going to another destination clears the error, and the
 * next launch does not reopen the failed one.
 */
export default function RouteBoundary({
  route,
  onHome,
  children,
}: {
  route: AppRoute;
  onHome: () => void;
  children: ReactNode;
}) {
  return (
    <ErrorBoundary
      nested
      resetOn={serializeRoute(route)}
      onError={() => markRouteFailed(route)}
      onRetry={clearRouteFailure}
      onBack={route.page === "home" ? undefined : onHome}
      backLabel="Go to Home"
    >
      <Suspense fallback={<Spinner label={loadingLabel(route)} />}>
        {children}
      </Suspense>
    </ErrorBoundary>
  );
}
