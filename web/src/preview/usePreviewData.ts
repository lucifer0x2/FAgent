import { useEffect, useState } from "react";
import { loadResources } from "../../../renderer/index";
import type { Resources, Scene } from "../../../renderer/types";
import { read } from "../api";
import { fetchSceneJob } from "../sceneJob";
import {
  madePictures,
  needsPictures,
  type MadePictures,
  type ScenePictures,
} from "./made";
import { declaredStates, frameSize, rootFrames } from "./model";
import type { PreviewSnapshot, StateName } from "./types";
import { previewDiagnostics } from "../diagnostics";

export interface PreviewScenes {
  status: "loading" | "ready" | "failed";
  scene?: Scene;
  states: Partial<Record<StateName, Scene>>;
  resources?: Resources;
  /** Of what a browser cannot paint; none for most designs. */
  made?: MadePictures;
  diagnostics: string[];
  error?: string;
}

export interface PreviewTarget {
  frameId: string;
  width?: number;
  height?: number;
}

const LOADING: PreviewScenes = {
  status: "loading",
  states: {},
  diagnostics: [],
};

/**
 * The default scene of the frame plus one scene per interaction state declared in it, and the
 * default scene's fonts and the images of all of them (fonts register in `document.fonts`).
 */
export function usePreviewScenes(
  snapshot: PreviewSnapshot | null,
  target: PreviewTarget,
): PreviewScenes {
  const [view, setView] = useState<PreviewScenes>(LOADING);
  const frame = snapshot
    ? rootFrames(snapshot.nodes).find((node) => node.id === target.frameId)
    : undefined;
  const size = frame ? frameSize(frame) : undefined;
  const width = target.width ?? size?.width ?? 0;
  const height = target.height ?? size?.height ?? 0;
  const key = snapshot
    ? `${snapshot.projectId}:${snapshot.revision}:${target.frameId}:${width}x${height}`
    : "";
  useEffect(() => {
    if (!snapshot || !frame) {
      setView(
        snapshot
          ? { ...LOADING, status: "failed", error: "Frame not found." }
          : LOADING,
      );
      return;
    }
    const controller = new AbortController();
    const request = {
      projectId: snapshot.projectId,
      revision: snapshot.revision,
      frameId: frame.id,
      width,
      height,
      hugHeight: size?.hugHeight,
    };
    setView(LOADING);
    const names = declaredStates(snapshot.nodes, frame.id);
    const load = async () => {
      const [base, ...variants] = await Promise.all([
        fetchSceneJob(request, controller.signal),
        ...names.map((name) => fetchSceneJob(request, controller.signal, name)),
      ]);
      const scene = base.scene!;
      // A state may fill with an image that nothing shows at rest.
      const all = [base, ...variants].flatMap((job) => job.scene?.assets ?? []);
      const assets = [...new Map(all.map((asset) => [asset.id, asset])).values()];
      const resources = await loadResources(scene.fonts, assets, {
        strict: false,
      });
      const drawn = [base, ...variants].filter((job) => job.scene && needsPictures(job.scene));
      const pictures = await Promise.all(
        drawn.map(async (job) => ({
          scene: job.scene!,
          pictures: await read<ScenePictures>(
            `/api/v1/jobs/${encodeURIComponent(job.jobId)}/pictures`,
            controller.signal,
          ),
        })),
      );
      if (controller.signal.aborted) return;
      const states: PreviewScenes["states"] = {};
      names.forEach((name, i) => (states[name] = variants[i].scene));
      setView({
        status: "ready",
        scene,
        states,
        resources,
        made: pictures.length ? madePictures(pictures) : undefined,
        diagnostics: [
          ...new Set(
            previewDiagnostics([
              ...scene.diagnostics,
              ...resources.diagnostics,
            ]),
          ),
        ],
      });
    };
    load().catch((cause: Error) => {
      if (!controller.signal.aborted)
        setView({ ...LOADING, status: "failed", error: cause.message });
    });
    return () => controller.abort();
    // `key` captures snapshot revision, frame and size.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return snapshot ? view : LOADING;
}
