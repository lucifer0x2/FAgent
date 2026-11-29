import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import { RouteBoundary, routeModule } from "../src/app/RouteBoundary";

declare global {
  interface Window {
    __routeLoads: number;
    __openRoute: () => void;
    __settleRoute: () => void;
  }
}

// The loader settles only when the test releases it, so the pending status is observable.
const fail = new URLSearchParams(location.search).has("fail");
window.__routeLoads = 0;
const Route = routeModule(() => {
  window.__routeLoads++;
  return new Promise((resolve, reject) => {
    window.__settleRoute = () =>
      fail
        ? reject(new Error("chunk failed"))
        : resolve(() => <p>Route ready</p>);
  });
});

function Gate() {
  const [open, setOpen] = useState(false);
  window.__openRoute = () => setOpen(true);
  return open ? (
    <RouteBoundary>
      <Route />
    </RouteBoundary>
  ) : (
    <p>Route closed</p>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Gate />
  </StrictMode>,
);
