import { test } from "node:test";
import assert from "node:assert/strict";
import { buttonMask, formatBytes, formatClock, toFramebuffer } from "./util.ts";

test("formatBytes", () => {
  assert.equal(formatBytes(512 * 1024), "512 KB");
  assert.equal(formatBytes(5 * 1024 * 1024), "5 MB");
  assert.equal(formatBytes(1.5 * 1024 ** 3), "1.5 GB");
});

test("formatClock", () => {
  assert.equal(formatClock(7.9), "0:07");
  assert.equal(formatClock(102), "1:42");
});

test("toFramebuffer scales and clamps", () => {
  const rect = { left: 10, top: 20, width: 360, height: 640 };
  assert.deepEqual(toFramebuffer(190, 340, rect, 720, 1280), [360, 640]);
  assert.deepEqual(toFramebuffer(0, 0, rect, 720, 1280), [0, 0]);
  assert.deepEqual(toFramebuffer(9999, 9999, rect, 720, 1280), [719, 1279]);
});

test("buttonMask swaps middle and right", () => {
  assert.equal(buttonMask(1), 1);
  assert.equal(buttonMask(2), 4);
  assert.equal(buttonMask(4), 2);
});
