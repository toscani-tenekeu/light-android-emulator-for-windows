import { test } from "node:test";
import assert from "node:assert/strict";
import { keysym, scancode } from "./keys.ts";

test("scan codes for plain and extended keys", () => {
  assert.equal(scancode("KeyA"), 0x1e);
  assert.equal(scancode("KeyQ"), 0x10);
  assert.equal(scancode("KeyM"), 0x32);
  assert.equal(scancode("Digit1"), 0x02);
  assert.equal(scancode("Digit0"), 0x0b);
  assert.equal(scancode("F1"), 0x3b);
  assert.equal(scancode("ArrowUp"), 0xc8);
  assert.equal(scancode("ControlRight"), 0x9d);
  assert.equal(scancode("NoSuchKey"), 0);
});

test("keysyms for characters and named keys", () => {
  assert.equal(keysym("a"), 0x61);
  assert.equal(keysym("Enter"), 0xff0d);
  assert.equal(keysym("F5"), 0xffc2);
  assert.equal(keysym("é"), 0xe9);
});
