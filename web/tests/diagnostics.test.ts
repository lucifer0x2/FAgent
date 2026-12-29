import assert from "node:assert/strict";
import test from "node:test";
import {
  diagnosticLabel,
  pageDiagnostics,
  previewDiagnostics,
} from "../src/diagnostics.ts";

test("viewer labels mixed legacy and structured diagnostics without exposing evidence", () => {
  const labels = [
    "legacy resource warning",
    {
      code: "TEXT_CONTENT_OUTSIDE_BOX",
      nodeId: "instance/label",
      message: "Measured text exceeds its box.",
      examples: [{ privateSource: "do not display" }],
    },
    {
      code: "TEXT_OVERFLOW_SUMMARY",
      sourceSceneKey: "key",
      reportedNodes: 12,
      omittedNodes: 3,
      provenance: { fontManifestHash: "do not display" },
    },
    null,
    { code: 7, message: ["unexpected"] },
  ].map(diagnosticLabel);
  assert.deepEqual(labels, [
    "legacy resource warning",
    "TEXT_CONTENT_OUTSIDE_BOX (instance/label): Measured text exceeds its box.",
    "TEXT_OVERFLOW_SUMMARY: 12 reported, 3 omitted",
    "Design diagnostic",
    "Design diagnostic",
  ]);
  assert.ok(labels.every((label) => !label.includes("[object Object]")));
  assert.ok(labels.every((label) => !label.includes("do not display")));
});

test("a page that draws the scene itself drops the server's note about its PNG only", () => {
  assert.deepEqual(
    pageDiagnostics([
      "VECTOR_NOT_DRAWN node=search 12 vector nodes are missing from this PNG",
      "VECTOR_OUTSIDE_VIEW_BOX node=search",
      { code: "FONT_MISSING", nodeId: "title" },
    ]),
    ["VECTOR_OUTSIDE_VIEW_BOX node=search", "FONT_MISSING (title)"],
  );
});

test("the preview draws what Canvas2D leaves out, so only the viewer says so", () => {
  const values = [
    { code: "CANVAS_NOT_DRAWN", property: "fontFeatures", count: 2, nodeIds: ["a", "b"] },
    "VECTOR_NOT_DRAWN node=search 12 vector nodes are missing from this PNG",
    "MISSING_GLYPH node=title",
  ];
  assert.deepEqual(previewDiagnostics(values), ["MISSING_GLYPH node=title"]);
  assert.deepEqual(pageDiagnostics(values), ["CANVAS_NOT_DRAWN", "MISSING_GLYPH node=title"]);
});
