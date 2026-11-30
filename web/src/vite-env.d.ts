/// <reference types="vite/client" />
declare const __SCENE_BUILD_FINGERPRINT__: string;

interface ImportMetaEnv {
  /**
   * Camera redraw cap of the Vello engine worker (layouts are not capped): `60` (default), `120` or `display`
   * (every animation frame). `?maxDrawHz=` overrides it (`web/src/engine/drawPacing.ts`).
   */
  readonly VITE_FAGENT_MAX_DRAW_HZ?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
