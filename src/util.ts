// Pure helpers, kept apart from the Tauri calls so tests can run in Node.

/** "3 GB", "512 MB", "1.4 GB". */
export function formatBytes(n: number): string {
  if (n >= 1 << 30) return `${(n / (1 << 30)).toFixed(n >= 10 * (1 << 30) ? 0 : 1)} GB`;
  if (n >= 1 << 20) return `${Math.round(n / (1 << 20))} MB`;
  return `${Math.max(1, Math.round(n / 1024))} KB`;
}

/** 0:07, 1:42, 12:03 */
export function formatClock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Maps a point on the shown screen to framebuffer pixels. */
export function toFramebuffer(clientX: number, clientY: number, rect: { left: number; top: number; width: number; height: number }, fbW: number, fbH: number): [number, number] {
  const x = ((clientX - rect.left) / rect.width) * fbW;
  const y = ((clientY - rect.top) / rect.height) * fbH;
  return [Math.min(fbW - 1, Math.max(0, x)), Math.min(fbH - 1, Math.max(0, y))];
}

/** VNC button mask from PointerEvent.buttons (left, middle, right). */
export function buttonMask(buttons: number): number {
  return (buttons & 1 ? 1 : 0) | (buttons & 4 ? 2 : 0) | (buttons & 2 ? 4 : 0);
}
