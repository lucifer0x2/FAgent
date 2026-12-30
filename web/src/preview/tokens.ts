import type { StyleDef, TokenDef } from "./types.ts";

/** Token and fill-style lookup at a scene node's effective design theme. */
export interface TokenTable {
  tokens: Map<string, TokenDef>;
  styles: Map<string, StyleDef>;
  theme: string;
}

export type Resolved<T> = { value: T } | { warning: string };

const MAX_ALIAS_DEPTH = 32;

export function tokenTable(
  tokens: TokenDef[] = [],
  styles: StyleDef[] = [],
  theme = "default",
): TokenTable {
  return {
    tokens: new Map(tokens.map((token) => [token.id, token])),
    styles: new Map(styles.map((style) => [style.id, style])),
    theme,
  };
}

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Every alias target uses the same concrete theme, with its own default fallback. */
function tokenValue(
  table: TokenTable,
  id: string,
  type: string,
): Resolved<unknown> {
  let token = table.tokens.get(id);
  for (let depth = 0; depth < MAX_ALIAS_DEPTH; depth++) {
    if (!token) return { warning: `token "${id}" does not exist` };
    if (token.type !== type)
      return { warning: `token "${token.id}" is ${token.type}, not ${type}` };
    let value = token.value;
    if (isObject(value) && "default" in value) {
      const themes = isObject(value.themes) ? value.themes : {};
      value = themes[table.theme] ?? value.default;
    }
    if (isObject(value) && typeof value.aliasId === "string") {
      token = table.tokens.get(value.aliasId);
      continue;
    }
    return { value };
  }
  return { warning: `token "${id}" alias chain is too deep` };
}

/** A number literal or `{tokenId}` of a number token. */
export function resolveNumber(
  table: TokenTable,
  value: unknown,
): Resolved<number> {
  if (typeof value === "number" && Number.isFinite(value)) return { value };
  if (isObject(value) && typeof value.tokenId === "string") {
    const resolved = tokenValue(table, value.tokenId, "number");
    if ("warning" in resolved) return resolved;
    return typeof resolved.value === "number"
      ? { value: resolved.value }
      : { warning: `token "${value.tokenId}" has no number value` };
  }
  return { warning: `unsupported number value ${JSON.stringify(value)}` };
}

/** `color`, hex, with `opacity` in its alpha, as the server has it. */
function faded(color: string, opacity: number): string {
  const hex = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(color)?.[0].slice(1);
  if (!hex || opacity >= 1) return color;
  const digits = hex.length < 6 ? [...hex].map((digit) => digit + digit).join("") : hex;
  const alpha = parseInt(digits.slice(6) || "ff", 16) * Math.max(0, opacity);
  return `#${digits.slice(0, 6)}${Math.round(alpha).toString(16).padStart(2, "0")}`;
}

/** A color literal, `{tokenId}` of a color token or `{styleId}` of a fill style. */
export function resolveColor(
  table: TokenTable,
  value: unknown,
): Resolved<string> {
  if (typeof value === "string") return { value };
  if (isObject(value) && typeof value.tokenId === "string") {
    const resolved = tokenValue(table, value.tokenId, "color");
    if ("warning" in resolved) return resolved;
    return typeof resolved.value === "string"
      ? { value: resolved.value }
      : { warning: `token "${value.tokenId}" has no color value` };
  }
  if (isObject(value) && typeof value.styleId === "string") {
    const style = table.styles.get(value.styleId);
    if (!style) return { warning: `style "${value.styleId}" does not exist` };
    if (style.kind !== "fill")
      return { warning: `style "${style.id}" is not a fill style` };
    if (isObject(style.value) && "styleId" in style.value)
      return { warning: `style "${style.id}" aliases another style` };
    if (isObject(style.value) && style.value.type === "solid") {
      const { color, opacity = 1 } = style.value;
      if (isObject(color) && "styleId" in color)
        return { warning: `style "${style.id}" aliases another style` };
      const [own, alpha] = [resolveColor(table, color), resolveNumber(table, opacity)];
      if ("warning" in own) return own;
      return "warning" in alpha ? alpha : { value: faded(own.value, alpha.value) };
    }
    return resolveColor(table, style.value);
  }
  return { warning: `unsupported color value ${JSON.stringify(value)}` };
}
