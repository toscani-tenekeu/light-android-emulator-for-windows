// A small VNC (RFB 3.8) client for QEMU's built-in VNC server, reached over
// QEMU's WebSocket listener on 127.0.0.1. It handles what QEMU sends with
// the encodings we ask for: Raw, CopyRect and DesktopSize, plus QEMU's
// extended key events (scan codes, so the keyboard layout doesn't matter).

export const ENC_RAW = 0;
export const ENC_COPYRECT = 1;
export const ENC_DESKTOP_SIZE = -223;
export const ENC_QEMU_EXT_KEY = -258;

/** Growing byte queue the parser reads from. */
export class ByteQueue {
  private buf = new Uint8Array(1 << 16);
  private start = 0;
  private end = 0;

  get length(): number {
    return this.end - this.start;
  }

  push(chunk: Uint8Array): void {
    if (this.end + chunk.length > this.buf.length) {
      const live = this.length;
      if (live + chunk.length <= this.buf.length && this.start > 0) {
        this.buf.copyWithin(0, this.start, this.end);
      } else {
        let size = this.buf.length;
        while (size < live + chunk.length) size *= 2;
        const next = new Uint8Array(size);
        next.set(this.buf.subarray(this.start, this.end));
        this.buf = next;
      }
      this.start = 0;
      this.end = live;
    }
    this.buf.set(chunk, this.end);
    this.end += chunk.length;
  }

  /** A view of the next n bytes without consuming them, or null. */
  peek(n: number): Uint8Array | null {
    return this.length >= n ? this.buf.subarray(this.start, this.start + n) : null;
  }

  skip(n: number): void {
    this.start += n;
    if (this.start === this.end) this.start = this.end = 0;
  }

  u8(at = 0): number {
    return this.buf[this.start + at];
  }
  u16(at = 0): number {
    return (this.buf[this.start + at] << 8) | this.buf[this.start + at + 1];
  }
  u32(at = 0): number {
    return ((this.buf[this.start + at] << 24) >>> 0) + (this.buf[this.start + at + 1] << 16) + (this.buf[this.start + at + 2] << 8) + this.buf[this.start + at + 3];
  }
  s32(at = 0): number {
    return this.u32(at) | 0;
  }
}

export interface Surface {
  /** The framebuffer changed size. */
  resize(width: number, height: number): void;
  /** Raw pixels, 4 bytes each in R G B X order. */
  raw(x: number, y: number, w: number, h: number, pixels: Uint8Array): void;
  copy(sx: number, sy: number, x: number, y: number, w: number, h: number): void;
  /** One whole update has arrived. */
  flush(): void;
}

type Phase = "version" | "security" | "secresult" | "init" | "normal" | "closed";

export function pixelFormatMessage(): Uint8Array {
  // SetPixelFormat: 32 bpp, depth 24, little endian, true colour, R G B shifts 0 8 16.
  return new Uint8Array([0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]);
}

export function encodingsMessage(encodings: number[]): Uint8Array {
  const m = new Uint8Array(4 + encodings.length * 4);
  const v = new DataView(m.buffer);
  m[0] = 2;
  v.setUint16(2, encodings.length);
  encodings.forEach((e, i) => v.setInt32(4 + i * 4, e));
  return m;
}

export function updateRequest(incremental: boolean, w: number, h: number): Uint8Array {
  const m = new Uint8Array(10);
  const v = new DataView(m.buffer);
  m[0] = 3;
  m[1] = incremental ? 1 : 0;
  v.setUint16(6, w);
  v.setUint16(8, h);
  return m;
}

export function pointerMessage(mask: number, x: number, y: number): Uint8Array {
  const m = new Uint8Array(6);
  const v = new DataView(m.buffer);
  m[0] = 5;
  m[1] = mask;
  v.setUint16(2, Math.max(0, Math.round(x)));
  v.setUint16(4, Math.max(0, Math.round(y)));
  return m;
}

export function keyMessage(down: boolean, keysym: number): Uint8Array {
  const m = new Uint8Array(8);
  const v = new DataView(m.buffer);
  m[0] = 4;
  m[1] = down ? 1 : 0;
  v.setUint32(4, keysym >>> 0);
  return m;
}

/** QEMU extended key event: client message 255, sub-type 0. */
export function qemuKeyMessage(down: boolean, keysym: number, scancode: number): Uint8Array {
  const m = new Uint8Array(12);
  const v = new DataView(m.buffer);
  m[0] = 255;
  m[1] = 0;
  v.setUint16(2, down ? 1 : 0);
  v.setUint32(4, keysym >>> 0);
  v.setUint32(8, scancode >>> 0);
  return m;
}

/**
 * The protocol state machine, free of WebSocket and canvas so it can be
 * tested with plain byte arrays.
 */
export class RfbParser {
  phase: Phase = "version";
  width = 0;
  height = 0;
  name = "";
  extKeys = false;
  error: string | null = null;
  private q = new ByteQueue();
  // Inside a FramebufferUpdate:
  private rectsLeft = 0;
  private rect: { x: number; y: number; w: number; h: number; enc: number } | null = null;

  private surface: Surface;
  private send: (m: Uint8Array) => void;

  constructor(surface: Surface, send: (m: Uint8Array) => void) {
    this.surface = surface;
    this.send = send;
  }

  feed(chunk: Uint8Array): void {
    this.q.push(chunk);
    while (this.phase !== "closed" && this.step()) {
      /* keep going while whole messages are available */
    }
  }

  private fail(msg: string): false {
    this.error = msg;
    this.phase = "closed";
    return false;
  }

  /** Handles one unit of input; false when more bytes are needed. */
  private step(): boolean {
    const q = this.q;
    switch (this.phase) {
      case "version": {
        const b = q.peek(12);
        if (!b) return false;
        const text = String.fromCharCode(...b);
        if (!text.startsWith("RFB ")) return this.fail("Not a VNC server");
        q.skip(12);
        this.send(new TextEncoder().encode("RFB 003.008\n"));
        this.phase = "security";
        return true;
      }
      case "security": {
        if (q.length < 1) return false;
        const n = q.u8();
        if (n === 0) {
          if (q.length < 5) return false;
          const len = q.u32(1);
          const r = q.peek(5 + len);
          if (!r) return false;
          return this.fail(new TextDecoder().decode(r.subarray(5)));
        }
        const types = q.peek(1 + n);
        if (!types) return false;
        const list = Array.from(types.subarray(1));
        q.skip(1 + n);
        if (!list.includes(1)) return this.fail("The VNC server wants a password");
        this.send(new Uint8Array([1]));
        this.phase = "secresult";
        return true;
      }
      case "secresult": {
        if (q.length < 4) return false;
        const r = q.u32();
        q.skip(4);
        if (r !== 0) return this.fail("VNC security handshake failed");
        this.send(new Uint8Array([1])); // ClientInit, shared
        this.phase = "init";
        return true;
      }
      case "init": {
        if (q.length < 24) return false;
        const nameLen = q.u32(20);
        const all = q.peek(24 + nameLen);
        if (!all) return false;
        this.width = q.u16(0);
        this.height = q.u16(2);
        this.name = new TextDecoder().decode(all.subarray(24));
        q.skip(24 + nameLen);
        this.surface.resize(this.width, this.height);
        this.send(pixelFormatMessage());
        this.send(encodingsMessage([ENC_RAW, ENC_COPYRECT, ENC_DESKTOP_SIZE, ENC_QEMU_EXT_KEY]));
        this.send(updateRequest(false, this.width, this.height));
        this.phase = "normal";
        return true;
      }
      case "normal":
        return this.message();
      default:
        return false;
    }
  }

  private message(): boolean {
    const q = this.q;
    if (this.rectsLeft > 0 || this.rect) return this.rectStep();
    if (q.length < 1) return false;
    switch (q.u8()) {
      case 0: {
        // FramebufferUpdate
        if (q.length < 4) return false;
        this.rectsLeft = q.u16(2);
        q.skip(4);
        if (this.rectsLeft === 0) this.updateDone();
        return true;
      }
      case 1: {
        // SetColourMapEntries (not used with true colour): skip it.
        if (q.length < 6) return false;
        const n = q.u16(4);
        if (q.length < 6 + n * 6) return false;
        q.skip(6 + n * 6);
        return true;
      }
      case 2:
        q.skip(1); // Bell
        return true;
      case 3: {
        // ServerCutText
        if (q.length < 8) return false;
        const len = q.u32(4);
        if (q.length < 8 + len) return false;
        q.skip(8 + len);
        return true;
      }
      default:
        return this.fail(`Unknown VNC message ${q.u8()}`);
    }
  }

  private rectStep(): boolean {
    const q = this.q;
    if (!this.rect) {
      if (q.length < 12) return false;
      this.rect = { x: q.u16(0), y: q.u16(2), w: q.u16(4), h: q.u16(6), enc: q.s32(8) };
      q.skip(12);
    }
    const r = this.rect;
    switch (r.enc) {
      case ENC_RAW: {
        const n = r.w * r.h * 4;
        const px = q.peek(n);
        if (!px) return false;
        this.surface.raw(r.x, r.y, r.w, r.h, px);
        q.skip(n);
        break;
      }
      case ENC_COPYRECT: {
        if (q.length < 4) return false;
        this.surface.copy(q.u16(0), q.u16(2), r.x, r.y, r.w, r.h);
        q.skip(4);
        break;
      }
      case ENC_DESKTOP_SIZE:
        this.width = r.w;
        this.height = r.h;
        this.surface.resize(r.w, r.h);
        break;
      case ENC_QEMU_EXT_KEY:
        this.extKeys = true;
        break;
      default:
        return this.fail(`Unsupported VNC encoding ${r.enc}`);
    }
    this.rect = null;
    this.rectsLeft--;
    if (this.rectsLeft === 0) this.updateDone();
    return true;
  }

  private updateDone(): void {
    this.surface.flush();
    this.send(updateRequest(true, this.width, this.height));
  }
}

/** Draws the framebuffer into a canvas, repainting only what changed. */
export class CanvasSurface implements Surface {
  private ctx: CanvasRenderingContext2D;
  private image: ImageData | null = null;
  private dirty: [number, number, number, number] | null = null;
  private frame = 0;
  onResize: (w: number, h: number) => void = () => {};

  private canvas: HTMLCanvasElement;

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d", { alpha: false })!;
  }

  resize(width: number, height: number): void {
    this.canvas.width = width;
    this.canvas.height = height;
    this.image = this.ctx.createImageData(width, height);
    this.image.data.fill(255);
    this.ctx.fillStyle = "#000";
    this.ctx.fillRect(0, 0, width, height);
    this.dirty = null;
    this.onResize(width, height);
  }

  private mark(x: number, y: number, w: number, h: number): void {
    if (!this.dirty) {
      this.dirty = [x, y, x + w, y + h];
    } else {
      const d = this.dirty;
      d[0] = Math.min(d[0], x);
      d[1] = Math.min(d[1], y);
      d[2] = Math.max(d[2], x + w);
      d[3] = Math.max(d[3], y + h);
    }
  }

  raw(x: number, y: number, w: number, h: number, px: Uint8Array): void {
    const img = this.image;
    if (!img) return;
    const data = img.data;
    const W = img.width;
    for (let row = 0; row < h; row++) {
      const src = row * w * 4;
      let dst = ((y + row) * W + x) * 4;
      for (let i = 0; i < w * 4; i += 4, dst += 4) {
        data[dst] = px[src + i];
        data[dst + 1] = px[src + i + 1];
        data[dst + 2] = px[src + i + 2];
        data[dst + 3] = 255;
      }
    }
    this.mark(x, y, w, h);
  }

  copy(sx: number, sy: number, x: number, y: number, w: number, h: number): void {
    const img = this.image;
    if (!img) return;
    const W = img.width;
    const data = img.data;
    // Copy rows in an order that is safe when the areas overlap.
    const rows = sy < y ? Array.from({ length: h }, (_, i) => h - 1 - i) : Array.from({ length: h }, (_, i) => i);
    for (const row of rows) {
      const from = ((sy + row) * W + sx) * 4;
      data.copyWithin(((y + row) * W + x) * 4, from, from + w * 4);
    }
    this.mark(x, y, w, h);
  }

  flush(): void {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      const d = this.dirty;
      if (!d || !this.image) return;
      this.dirty = null;
      this.ctx.putImageData(this.image, 0, 0, d[0], d[1], d[2] - d[0], d[3] - d[1]);
    });
  }
}

export interface Connection {
  close(): void;
  pointer(mask: number, x: number, y: number): void;
  key(down: boolean, keysym: number, scancode: number): void;
  readonly parser: RfbParser;
}

/** Connects to QEMU's VNC WebSocket and starts drawing into the canvas. */
export function connect(port: number, surface: Surface, events: { onOpen?: () => void; onClose?: (reason: string | null) => void }): Connection {
  const ws = new WebSocket(`ws://127.0.0.1:${port}`, ["binary"]);
  ws.binaryType = "arraybuffer";
  const send = (m: Uint8Array) => {
    if (ws.readyState === WebSocket.OPEN) ws.send(m);
  };
  const parser = new RfbParser(surface, send);
  let closed = false;
  ws.onopen = () => events.onOpen?.();
  ws.onmessage = (e) => parser.feed(new Uint8Array(e.data as ArrayBuffer));
  ws.onclose = () => {
    if (!closed) events.onClose?.(parser.error);
    closed = true;
  };
  ws.onerror = () => {};
  return {
    parser,
    close() {
      closed = true;
      ws.close();
    },
    pointer(mask, x, y) {
      if (parser.phase === "normal") send(pointerMessage(mask, x, y));
    },
    key(down, keysym, scancode) {
      if (parser.phase !== "normal") return;
      if (parser.extKeys && scancode) send(qemuKeyMessage(down, keysym, scancode));
      else if (keysym) send(keyMessage(down, keysym));
    },
  };
}
