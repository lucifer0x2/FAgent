/** The characters of path data the Inspector shows of a node; a path may have 16 KiB. */
const SHOWN = 200;

/**
 * The authored `path` of a vector for display: its start and its length. The entries of a list
 * keep their paint and share the characters, bottom first.
 */
export function shownPath(path: unknown): unknown {
  let left = SHOWN;
  const start = (d: string) => {
    const shown = d.slice(0, left);
    left -= shown.length;
    return shown.length < d.length ? `${shown}… (${d.length} characters)` : d;
  };
  if (typeof path === "string") return start(path);
  if (!Array.isArray(path)) return path;
  return path.map((entry: unknown) =>
    typeof entry === "object" && entry !== null && "d" in entry && typeof entry.d === "string"
      ? { ...entry, d: start(entry.d) }
      : entry,
  );
}
