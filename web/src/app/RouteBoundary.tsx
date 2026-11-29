import {
  Component,
  Suspense,
  useEffect,
  useReducer,
  type ComponentType,
  type ReactNode,
} from "react";

export function LoadingViewer() {
  return (
    <main className="viewer-access-status">
      <p role="status">Loading viewer…</p>
    </main>
  );
}

type RouteState =
  | { status: "idle" }
  | { status: "pending"; promise: Promise<void> }
  | { status: "ready"; component: ComponentType }
  | { status: "failed"; error: unknown };

/**
 * A route chunk revealed with a plain state update. React holds a retry commit for 300 ms
 * after a committed Suspense fallback, so the route never suspends: it renders the pending
 * status itself and re-renders once the module settles. The import starts on the route's
 * first render, so it stays behind ViewerGate exactly like `lazy`.
 */
export function routeModule(load: () => Promise<ComponentType>) {
  let state: RouteState = { status: "idle" };
  const start = () => {
    if (state.status !== "idle") return;
    const promise = load().then(
      (component) => {
        state = { status: "ready", component };
      },
      (error: unknown) => {
        state = { status: "failed", error };
      },
    );
    state = { status: "pending", promise };
  };

  return function Route() {
    start();
    const [, force] = useReducer((count: number) => count + 1, 0);
    const pending = state.status === "pending" ? state.promise : null;
    useEffect(() => {
      if (!pending) return;
      // The module may have settled between this render and the effect.
      if (state.status !== "pending") return force();
      let live = true;
      const settle = () => {
        if (live) force();
      };
      void pending.then(settle);
      return () => {
        live = false;
      };
    }, [pending]);

    if (state.status === "failed") throw state.error;
    if (state.status === "ready") {
      const Loaded = state.component;
      return <Loaded />;
    }
    return <LoadingViewer />;
  };
}

/** Chunk loading stays behind ViewerGate; retry reloads failed cached module imports. */
export class RouteBoundary extends Component<
  { children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    if (this.state.failed)
      return (
        <main className="viewer-access-status">
          <p role="alert">Could not load this viewer.</p>
          <button type="button" onClick={() => window.location.reload()}>
            Try again
          </button>
        </main>
      );
    // Route modules never suspend; this fallback is only a safety net.
    return (
      <Suspense fallback={<LoadingViewer />}>{this.props.children}</Suspense>
    );
  }
}
