import assert from "node:assert/strict";
import test from "node:test";

import { mergeBounds, redrawCanvas } from "./canvas-renderer.js";

test("mergeBounds returns the enclosing rectangle", () => {
  assert.deepEqual(
    mergeBounds(
      { x: 0, y: 0, width: 10, height: 10 },
      { x: -2, y: 5, width: 4, height: 10 },
    ),
    { x: -2, y: 0, width: 12, height: 15 },
  );
});

test("redrawCanvas renders committed, selected, and search geometry", () => {
  const calls = [];
  const context = new Proxy(
    {},
    {
      get(target, property) {
        if (!(property in target)) {
          target[property] = (...args) => calls.push([property, ...args]);
        }
        return target[property];
      },
      set(target, property, value) {
        target[property] = value;
        return true;
      },
    },
  );
  const item = {
    stroke_id: "stroke_1",
    layer: "writing",
    color: "#000000",
    width: 4,
    opacity: 1,
    points: [
      { x: 2, y: 3 },
      { x: 12, y: 13 },
    ],
    bounding_box: { x: 2, y: 3, width: 10, height: 10 },
  };

  redrawCanvas({
    canvas: { getBoundingClientRect: () => ({ width: 100, height: 80 }) },
    context,
    committedItems: new Map([[item.stroke_id, item]]),
    previewItems: new Map(),
    selectedStrokeIds: new Set([item.stroke_id]),
    searchBoxes: [{ x: 1, y: 2, width: 3, height: 4 }],
  });

  assert.ok(calls.some(([name]) => name === "clearRect"));
  assert.ok(calls.some(([name]) => name === "stroke"));
  assert.equal(calls.filter(([name]) => name === "strokeRect").length, 2);
});
