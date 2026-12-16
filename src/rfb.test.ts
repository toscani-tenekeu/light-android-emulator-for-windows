import { test } from "node:test";
import assert from "node:assert/strict";
import { RfbParser, pointerMessage, qemuKeyMessage, type Surface } from "./rfb.ts";

function u16(n: number) {
  return [(n >> 8) & 255, n & 255];
}
function u32(n: number) {
  return [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
}
function i32(n: number) {
  return u32(n >>> 0);
}

class Recorder implements Surface {
  calls: string[] = [];
  resize(w: number, h: number) {
    this.calls.push(`resize ${w}x${h}`);
  }
  raw(x: number, y: number, w: number, h: number, px: Uint8Array) {
    this.calls.push(`raw ${x},${y} ${w}x${h} ${Array.from(px.slice(0, 4)).join(",")}`);
  }
  copy(sx: number, sy: number, x: number, y: number, w: number, h: number) {
    this.calls.push(`copy ${sx},${sy}->${x},${y} ${w}x${h}`);
  }
  flush() {
    this.calls.push("flush");
  }
}

function handshake() {
  const surface = new Recorder();
  const sent: Uint8Array[] = [];
  const p = new RfbParser(surface, (m) => sent.push(m));
  const name = [..."QEMU"].map((c) => c.charCodeAt(0));
  const serverInit = [...u16(4), ...u16(2), ...new Array(16).fill(0), ...u32(name.length), ...name];
  // Arrives split across chunks on purpose.
  const all = new Uint8Array([...new TextEncoder().encode("RFB 003.008\n"), 1, 1, ...u32(0), ...serverInit]);
  for (let i = 0; i < all.length; i += 5) p.feed(all.slice(i, i + 5));
  return { p, surface, sent };
}

test("handshake picks no auth and asks for the whole screen", () => {
  const { p, surface, sent } = handshake();
  assert.equal(p.error, null);
  assert.equal(p.phase, "normal");
  assert.equal(p.width, 4);
  assert.equal(p.height, 2);
  assert.equal(p.name, "QEMU");
  assert.equal(new TextDecoder().decode(sent[0]), "RFB 003.008\n");
  assert.deepEqual(Array.from(sent[1]), [1]); // security type None
  assert.deepEqual(Array.from(sent[2]), [1]); // shared session
  assert.ok(surface.calls.includes("resize 4x2"));
  const last = sent[sent.length - 1];
  assert.equal(last[0], 3); // FramebufferUpdateRequest
  assert.equal(last[1], 0); // not incremental
});

test("raw and copyrect rectangles reach the surface, then an incremental request", () => {
  const { p, surface, sent } = handshake();
  surface.calls = [];
  const before = sent.length;
  const raw = [...u16(1), ...u16(0), ...u16(2), ...u16(1), ...i32(0), 10, 20, 30, 0, 40, 50, 60, 0];
  const copy = [...u16(0), ...u16(1), ...u16(2), ...u16(1), ...i32(1), ...u16(1), ...u16(0)];
  p.feed(new Uint8Array([0, 0, ...u16(2), ...raw, ...copy]));
  assert.deepEqual(surface.calls, ["raw 1,0 2x1 10,20,30,0", "copy 1,0->0,1 2x1", "flush"]);
  const req = sent[sent.length - 1];
  assert.ok(sent.length > before);
  assert.equal(req[0], 3);
  assert.equal(req[1], 1);
});

test("desktop size changes resize the surface", () => {
  const { p, surface } = handshake();
  surface.calls = [];
  p.feed(new Uint8Array([0, 0, ...u16(1), ...u16(0), ...u16(0), ...u16(1280), ...u16(720), ...i32(-223)]));
  assert.ok(surface.calls.includes("resize 1280x720"));
  assert.equal(p.width, 1280);
});

test("a server asking for a password is refused with a message", () => {
  const p = new RfbParser(new Recorder(), () => {});
  p.feed(new Uint8Array([...new TextEncoder().encode("RFB 003.008\n"), 1, 2]));
  assert.equal(p.phase, "closed");
  assert.ok(p.error);
});

test("pointer and QEMU key messages are laid out as RFB expects", () => {
  assert.deepEqual(Array.from(pointerMessage(1, 300.6, 2)), [5, 1, 1, 45, 0, 2]);
  const k = qemuKeyMessage(true, 0x61, 0x1e);
  assert.deepEqual(Array.from(k), [255, 0, 0, 1, 0, 0, 0, 0x61, 0, 0, 0, 0x1e]);
});
