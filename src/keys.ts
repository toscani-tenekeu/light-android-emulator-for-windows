// Keyboard: browser key events to X11 keysyms and PC (XT) scan codes.

const LETTERS = "QWERTYUIOP ASDFGHJKL ZXCVBNM";

const XT: Record<string, number> = (() => {
  const m: Record<string, number> = {
    Escape: 0x01, Minus: 0x0c, Equal: 0x0d, Backspace: 0x0e, Tab: 0x0f, BracketLeft: 0x1a, BracketRight: 0x1b,
    Enter: 0x1c, ControlLeft: 0x1d, Semicolon: 0x27, Quote: 0x28, Backquote: 0x29, ShiftLeft: 0x2a, Backslash: 0x2b,
    Comma: 0x33, Period: 0x34, Slash: 0x35, ShiftRight: 0x36, NumpadMultiply: 0x37, AltLeft: 0x38, Space: 0x39,
    CapsLock: 0x3a, NumLock: 0x45, ScrollLock: 0x46, Numpad7: 0x47, Numpad8: 0x48, Numpad9: 0x49, NumpadSubtract: 0x4a,
    Numpad4: 0x4b, Numpad5: 0x4c, Numpad6: 0x4d, NumpadAdd: 0x4e, Numpad1: 0x4f, Numpad2: 0x50, Numpad3: 0x51,
    Numpad0: 0x52, NumpadDecimal: 0x53, IntlBackslash: 0x56, F11: 0x57, F12: 0x58,
    NumpadEnter: 0xe01c, ControlRight: 0xe01d, NumpadDivide: 0xe035, AltRight: 0xe038, Home: 0xe047, ArrowUp: 0xe048,
    PageUp: 0xe049, ArrowLeft: 0xe04b, ArrowRight: 0xe04d, End: 0xe04f, ArrowDown: 0xe050, PageDown: 0xe051,
    Insert: 0xe052, Delete: 0xe053, MetaLeft: 0xe05b, MetaRight: 0xe05c, ContextMenu: 0xe05d,
  };
  for (let i = 1; i <= 9; i++) m[`Digit${i}`] = 0x01 + i;
  m.Digit0 = 0x0b;
  for (let i = 1; i <= 10; i++) m[`F${i}`] = 0x3a + i;
  // Letter rows start at Q=0x10, A=0x1e, Z=0x2c.
  const rows = LETTERS.split(" ");
  const starts = [0x10, 0x1e, 0x2c];
  rows.forEach((row, r) => [...row].forEach((ch, i) => (m[`Key${ch}`] = starts[r] + i)));
  return m;
})();

/** The scan code QEMU expects: extended (0xe0) keys get bit 7 set. */
export function scancode(code: string): number {
  const xt = XT[code];
  if (!xt) return 0;
  return xt > 0xff ? (xt & 0x7f) | 0x80 : xt;
}

const KEYSYM: Record<string, number> = {
  Backspace: 0xff08, Tab: 0xff09, Enter: 0xff0d, Escape: 0xff1b, Delete: 0xffff, Home: 0xff50, ArrowLeft: 0xff51,
  ArrowUp: 0xff52, ArrowRight: 0xff53, ArrowDown: 0xff54, PageUp: 0xff55, PageDown: 0xff56, End: 0xff57,
  Insert: 0xff63, Shift: 0xffe1, Control: 0xffe3, Alt: 0xffe9, Meta: 0xffeb, CapsLock: 0xffe5, ContextMenu: 0xff67,
};

export function keysym(key: string): number {
  if (KEYSYM[key]) return KEYSYM[key];
  const f = /^F([1-9]|1[0-2])$/.exec(key);
  if (f) return 0xffbd + Number(f[1]);
  const chars = [...key];
  if (chars.length === 1) {
    const cp = chars[0].codePointAt(0)!;
    return cp < 0x100 ? cp : 0x0100_0000 + cp;
  }
  return 0;
}
