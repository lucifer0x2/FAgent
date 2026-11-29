import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { ViewerGate } from "./auth/ViewerGate";
import { RouteBoundary, routeModule } from "./app/RouteBoundary";
import { isPreviewPath } from "./preview/route";
import { SessionDataProvider } from "./data/SessionDataProvider";
import "./styles.css";

const App = routeModule(() => import("./App").then((module) => module.App));
const PreviewApp = routeModule(() =>
  import("./preview/PreviewApp").then((module) => module.PreviewApp),
);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ViewerGate>
      <SessionDataProvider>
        <RouteBoundary>
          {isPreviewPath(location.pathname) ? <PreviewApp /> : <App />}
        </RouteBoundary>
      </SessionDataProvider>
    </ViewerGate>
  </StrictMode>,
);
