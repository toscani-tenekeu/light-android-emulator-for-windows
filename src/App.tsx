import { For, Show, createEffect, createSignal, onCleanup, onMount, type JSX } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api, errorText, type AppInfo, type HwStatus, type InstallEvent, type Key, type Settings, type VmState } from "./api";
import { CanvasSurface, connect, type Connection } from "./rfb";
import { keysym, scancode } from "./keys";
import { buttonMask, formatBytes, formatClock, toFramebuffer } from "./util";

/* ---------- icons (20 x 20, stroked, like Rekko's) ---------- */

const Icon = (props: { children: JSX.Element; size?: number }) => (
  <svg viewBox="0 0 20 20" width={props.size ?? 18} height={props.size ?? 18} fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    {props.children}
  </svg>
);
const IconPower = () => <Icon><path d="M10 3v6.5" /><path d="M6.2 5.6a6 6 0 1 0 7.6 0" /></Icon>;
const IconBack = () => <Icon><path d="M13 4.5 7 10l6 5.5" /></Icon>;
const IconHome = () => <Icon><circle cx="10" cy="10" r="5.5" /></Icon>;
const IconRecents = () => <Icon><rect x="5" y="5" width="10" height="10" rx="1.5" /></Icon>;
const IconVolUp = () => <Icon><path d="M3.5 8h2.5l3.5-3v10L6 12H3.5z" /><path d="M13 7.5a3.5 3.5 0 0 1 0 5" /><path d="M15.2 5.5a6.5 6.5 0 0 1 0 9" /></Icon>;
const IconVolDown = () => <Icon><path d="M4.5 8H7l3.5-3v10L7 12H4.5z" /><path d="M14 7.5a3.5 3.5 0 0 1 0 5" /></Icon>;
const IconRotate = () => <Icon><path d="M15.5 9.5A5.5 5.5 0 1 1 13.6 5" /><path d="M14 2.5v3h-3" /></Icon>;
const IconShot = () => <Icon><path d="M3.5 7V5.5a2 2 0 0 1 2-2H7M13 3.5h1.5a2 2 0 0 1 2 2V7M16.5 13v1.5a2 2 0 0 1-2 2H13M7 16.5H5.5a2 2 0 0 1-2-2V13" /><circle cx="10" cy="10" r="2.5" /></Icon>;
const IconApk = () => <Icon><path d="M10 3.5v9" /><path d="m6.5 9 3.5 3.5L13.5 9" /><path d="M4 14.5v1a1.5 1.5 0 0 0 1.5 1.5h9a1.5 1.5 0 0 0 1.5-1.5v-1" /></Icon>;
const IconApps = () => <Icon><rect x="3.5" y="3.5" width="5" height="5" rx="1.2" /><rect x="11.5" y="3.5" width="5" height="5" rx="1.2" /><rect x="3.5" y="11.5" width="5" height="5" rx="1.2" /><rect x="11.5" y="11.5" width="5" height="5" rx="1.2" /></Icon>;
const IconPin = () => <Icon><path d="M7.5 3h5M8.5 3v4.5L6 10.5h8l-2.5-3V3M10 10.5V17" /></Icon>;
const IconUnpin = () => <Icon><path d="M7.5 3h5M8.5 3v4.5L6 10.5h8l-2.5-3V3M10 10.5V17M3.5 3.5l13 13" /></Icon>;
// Settings: three sliders, so it can't be mistaken for a brightness control.
const IconGear = () => <Icon><path d="M3.5 5.5h13M3.5 10h13M3.5 14.5h13" /><circle cx="7" cy="5.5" r="1.8" fill="var(--surface)" /><circle cx="13" cy="10" r="1.8" fill="var(--surface)" /><circle cx="8.5" cy="14.5" r="1.8" fill="var(--surface)" /></Icon>;
const IconX = () => <Icon><path d="m5 5 10 10M15 5 5 15" /></Icon>;
const IconPlay = () => <Icon><path d="M7 5v10l8-5z" /></Icon>;
const IconTrash = () => <Icon><path d="M4 6h12M8 6V4.5h4V6M6 6l.7 9.5h6.6L14 6" /></Icon>;
const IconRefresh = () => <Icon><path d="M15.5 9.5A5.5 5.5 0 1 1 13.6 5" /><path d="M14 2.5v3h-3" /></Icon>;
const IconFolder = () => <Icon><path d="M3 6.5v8a1.5 1.5 0 0 0 1.5 1.5h11a1.5 1.5 0 0 0 1.5-1.5V8a1.5 1.5 0 0 0-1.5-1.5H10L8.5 4.5h-4A1.5 1.5 0 0 0 3 6z" /></Icon>;

type View = "device" | "apps" | "settings";

interface Toast {
  id: number;
  title: string;
  detail?: string;
  progress?: number;
  kind: "info" | "error" | "done";
  path?: string;
}

interface ConfirmReq {
  title: string;
  body: string;
  ok: string;
  danger?: boolean;
  resolve: (ok: boolean) => void;
}

let toastSeq = 1;

export default function App() {
  const [info, setInfo] = createSignal<AppInfo | null>(null);
  const [settings, setSettings] = createSignal<Settings | null>(null);
  const [vm, setVm] = createSignal<VmState>({ phase: "stopped", width: 720, height: 1280 });
  const [runtime, setRuntime] = createSignal<"checking" | "unpacking" | "ready" | "error">("checking");
  const [runtimeError, setRuntimeError] = createSignal("");
  const [unpack, setUnpack] = createSignal({ done: 0, total: 0 });
  const [view, setView] = createSignal<View>("device");
  const [hw, setHw] = createSignal<HwStatus | null>(null);
  // Dark or light, kept between runs. The title bar follows too.
  const [theme, setThemeSignal] = createSignal<"dark" | "light">(localStorage.getItem("lae.theme") === "light" ? "light" : "dark");
  createEffect(() => {
    const t = theme();
    document.documentElement.dataset.theme = t;
    localStorage.setItem("lae.theme", t);
    getCurrentWindow().setTheme(t).catch(() => {});
  });
  // Check hardware speed-up each time Settings opens or Android starts.
  createEffect(() => {
    if (view() === "settings" || vm().phase === "booting") api.hwStatus().then(setHw).catch(() => {});
  });
  // The side menu hides itself and slides out when the mouse comes to the
  // left edge, unless it is locked open. The choice is kept between runs.
  const [railPinned, setRailPinned] = createSignal(localStorage.getItem("lae.menuLocked") === "1");
  const [railHover, setRailHover] = createSignal(false);
  let railTimer = 0;
  const railOpen = () => railPinned() || railHover() || view() !== "device";
  const railEnter = () => {
    clearTimeout(railTimer);
    setRailHover(true);
  };
  const railLeave = () => {
    clearTimeout(railTimer);
    railTimer = window.setTimeout(() => setRailHover(false), 280);
  };
  const toggleRailPin = () => {
    const next = !railPinned();
    setRailPinned(next);
    localStorage.setItem("lae.menuLocked", next ? "1" : "0");
    if (!next) setRailHover(false);
  };
  const [toasts, setToasts] = createStore<Toast[]>([]);
  const [dropping, setDropping] = createSignal(false);
  const [confirmReq, setConfirmReq] = createSignal<ConfirmReq | null>(null);
  const [now, setNow] = createSignal(Date.now());
  const [phaseSince, setPhaseSince] = createSignal(Date.now());

  const tick = setInterval(() => setNow(Date.now()), 500);
  onCleanup(() => clearInterval(tick));

  const busy = () => ["starting", "booting", "stopping"].includes(vm().phase);
  const running = () => vm().phase === "running";
  const on = () => vm().phase !== "stopped" && vm().phase !== "error";

  function toast(t: Omit<Toast, "id">, ms = 4500): number {
    const id = toastSeq++;
    setToasts((list) => [...list.slice(-3), { ...t, id }]);
    if (ms) setTimeout(() => dismiss(id), ms);
    return id;
  }
  const dismiss = (id: number) => setToasts((list) => list.filter((t) => t.id !== id));

  function ask(req: Omit<ConfirmReq, "resolve">): Promise<boolean> {
    return new Promise((resolve) => setConfirmReq({ ...req, resolve }));
  }

  async function prepare() {
    setRuntime("unpacking");
    try {
      await api.prepareRuntime();
      setRuntime("ready");
    } catch (e) {
      setRuntimeError(errorText(e));
      setRuntime("error");
    }
  }

  onMount(async () => {
    const unlisteners = await Promise.all([
      listen<VmState>("vm-state", (e) => {
        if (e.payload.phase !== vm().phase) setPhaseSince(Date.now());
        setVm(e.payload);
      }),
      listen<{ done: number; total: number }>("runtime-progress", (e) => setUnpack(e.payload)),
      listen<InstallEvent>("install", (e) => onInstall(e.payload)),
      getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter" || p.type === "over") setDropping(true);
        else if (p.type === "leave") setDropping(false);
        else if (p.type === "drop") {
          setDropping(false);
          void installFiles(p.paths);
        }
      }),
    ]);
    onCleanup(() => unlisteners.forEach((u) => u()));
    setInfo(await api.appInfo());
    setSettings(await api.getSettings());
    setVm(await api.vmState());
    await prepare();
    if (runtime() === "ready" && vm().phase === "stopped") void start();
  });

  async function start() {
    try {
      await api.start();
    } catch (e) {
      toast({ title: "Android didn't start", detail: errorText(e), kind: "error" }, 8000);
    }
  }

  async function stop() {
    try {
      await api.stop();
    } catch (e) {
      toast({ title: "Couldn't stop Android", detail: errorText(e), kind: "error" });
    }
  }

  async function press(key: Key) {
    try {
      await api.key(key);
    } catch (e) {
      toast({ title: errorText(e), kind: "error" }, 2500);
    }
  }

  /* ---------- installing APKs ---------- */

  const installToast = new Map<number, number>();

  function onInstall(ev: InstallEvent) {
    const tid = installToast.get(ev.id);
    if (ev.phase === "progress" || ev.phase === "installing") {
      const update = { title: `Installing ${ev.name}`, detail: ev.phase === "installing" ? "Android is installing it" : `${formatBytes(ev.sent)} of ${formatBytes(ev.total)}`, progress: ev.total ? ev.sent / ev.total : 0, kind: "info" as const };
      if (tid === undefined) installToast.set(ev.id, toast(update, 0));
      else setToasts((t) => t.id === tid, produce((t) => Object.assign(t, update)));
      return;
    }
    if (tid !== undefined) dismiss(tid);
    installToast.delete(ev.id);
    if (ev.phase === "done") {
      toast({ title: `${ev.name} is installed`, detail: "Find it in the app drawer or under Apps.", kind: "done" });
      if (view() === "apps") void loadApps();
    } else {
      toast({ title: `${ev.name} wasn't installed`, detail: ev.message ?? undefined, kind: "error" }, 10000);
    }
  }

  const [pendingApks, setPendingApks] = createSignal<string[]>([]);
  createEffect(() => {
    if (running() && pendingApks().length) {
      const apks = pendingApks();
      setPendingApks([]);
      void installFiles(apks);
    }
  });

  async function installFiles(paths: string[]) {
    const apks = paths.filter((p) => p.toLowerCase().endsWith(".apk"));
    if (!apks.length) {
      toast({ title: "Only APK files can be installed", kind: "error" });
      return;
    }
    if (!running()) {
      // Keep them and install once Android is up, so a drop never gets lost.
      const queued = [...pendingApks(), ...apks.filter((p) => !pendingApks().includes(p))];
      setPendingApks(queued);
      const n = queued.length;
      toast({ title: n === 1 ? "1 app will be installed" : `${n} apps will be installed`, detail: "As soon as Android has started.", kind: "info" });
      return;
    }
    for (const p of apks) {
      try {
        await api.install(p);
      } catch (e) {
        toast({ title: "Couldn't install", detail: errorText(e), kind: "error" });
      }
    }
  }

  async function pickApk() {
    const picked = await openDialog({ multiple: true, filters: [{ name: "Android apps", extensions: ["apk"] }] });
    if (picked) await installFiles(Array.isArray(picked) ? picked : [picked]);
  }

  /* ---------- apps ---------- */

  const [apps, setApps] = createSignal<string[] | null>(null);
  const [appsError, setAppsError] = createSignal("");

  async function loadApps() {
    setAppsError("");
    try {
      setApps(await api.listApps());
    } catch (e) {
      setApps(null);
      setAppsError(errorText(e));
    }
  }

  createEffect(() => {
    if (view() === "apps" && running()) void loadApps();
  });

  async function removeApp(pkg: string) {
    const ok = await ask({ title: "Uninstall this app?", body: `${pkg} and its data will be removed from Android.`, ok: "Uninstall", danger: true });
    if (!ok) return;
    try {
      await api.uninstall(pkg);
      toast({ title: "App removed", detail: pkg, kind: "done" });
      void loadApps();
    } catch (e) {
      toast({ title: "Couldn't remove it", detail: errorText(e), kind: "error" });
    }
  }

  /* ---------- screenshot ---------- */

  let canvasRef: HTMLCanvasElement | undefined;

  async function screenshot() {
    if (!canvasRef || !on()) return;
    const blob = await new Promise<Blob | null>((r) => canvasRef!.toBlob(r, "image/png"));
    if (!blob) return;
    try {
      const path = await api.saveScreenshot(new Uint8Array(await blob.arrayBuffer()));
      toast({ title: "Screenshot saved", detail: path.split(/[\\/]/).pop(), kind: "done", path });
    } catch (e) {
      toast({ title: "Couldn't save the screenshot", detail: errorText(e), kind: "error" });
    }
  }

  /* ---------- settings ---------- */

  async function saveSettings(patch: Partial<Settings>) {
    const cur = settings();
    if (!cur) return;
    try {
      setSettings(await api.setSettings({ ...cur, ...patch }));
    } catch (e) {
      toast({ title: "Couldn't save the setting", detail: errorText(e), kind: "error" });
    }
  }

  async function wipe() {
    const ok = await ask({
      title: "Erase Android?",
      body: "Every app, account and file inside the emulator is deleted. Android starts fresh next time.",
      ok: "Erase",
      danger: true,
    });
    if (!ok) return;
    try {
      if (on()) await api.stop();
      await api.wipeData();
      toast({ title: "Android was erased", kind: "done" });
    } catch (e) {
      toast({ title: "Couldn't erase it", detail: errorText(e), kind: "error" });
    }
  }

  const elapsed = () => formatClock((now() - phaseSince()) / 1000);

  return (
    <div class="app" classList={{ dropping: dropping() }}>
      <div class="body">
        <Show when={!railPinned()}>
          <div class="rail-edge" classList={{ hidden: railOpen() }} onMouseEnter={railEnter} onMouseLeave={railLeave} aria-hidden="true" />
        </Show>
        <nav class="rail" classList={{ pinned: railPinned(), open: railOpen() }} aria-label="Device controls" onMouseEnter={railEnter} onMouseLeave={railLeave} onFocusIn={railEnter} onFocusOut={railLeave}>
          <RailBtn label={on() ? "Turn off" : "Turn on"} onClick={() => (on() ? stop() : start())} disabled={runtime() !== "ready" || vm().phase === "stopping"} class={on() ? "live" : ""}>
            <IconPower />
          </RailBtn>
          <span class="rail-gap" />
          <RailBtn label="Volume up" onClick={() => press("volume_up")} disabled={!running()}><IconVolUp /></RailBtn>
          <RailBtn label="Volume down" onClick={() => press("volume_down")} disabled={!running()}><IconVolDown /></RailBtn>
          <RailBtn label="Rotate" onClick={() => api.rotate().catch((e) => toast({ title: errorText(e), kind: "error" }))} disabled={!running()}><IconRotate /></RailBtn>
          <RailBtn label="Screenshot" onClick={screenshot} disabled={!on()}><IconShot /></RailBtn>
          <span class="rail-gap" />
          <RailBtn label="Install APK" onClick={pickApk} disabled={!running()}><IconApk /></RailBtn>
          <RailBtn label="Apps" onClick={() => setView(view() === "apps" ? "device" : "apps")} class={view() === "apps" ? "open" : ""}><IconApps /></RailBtn>
          <span class="rail-fill" />
          <RailBtn label="Settings" onClick={() => setView(view() === "settings" ? "device" : "settings")} class={view() === "settings" ? "open" : ""}><IconGear /></RailBtn>
          <RailBtn label={railPinned() ? "Hide the menu automatically" : "Lock the menu open"} onClick={toggleRailPin} class={railPinned() ? "open" : ""}>
            {railPinned() ? <IconUnpin /> : <IconPin />}
          </RailBtn>
        </nav>
        <main class="stage">
          <Show when={runtime() === "ready"} fallback={<Setup state={runtime()} error={runtimeError()} progress={unpack()} onRetry={prepare} />}>
            <Show
              when={on()}
              fallback={
                <div class="deck">
                  <button type="button" class="power-btn" onClick={start} aria-label="Start Android">
                    <span class="core"><IconPower /></span>
                  </button>
                  <div class="time">Android 9</div>
                  <div class="caption">{vm().phase === "error" ? "Android stopped" : "Press to start"}</div>
                  <Show when={vm().phase === "error" && vm().message}>
                    <div class="banner error"><span>{vm().message}</span></div>
                  </Show>
                </div>
              }
            >
              <Screen vm={vm()} canvas={(c) => (canvasRef = c)} running={running()} press={press} />
              <Show when={busy()}>
                <div class="chip">
                  <span class="spinner" />
                  <span>{vm().phase === "stopping" ? "Shutting down" : vm().phase === "starting" ? "Starting the virtual machine" : "Android is starting"}</span>
                  <span class="mono">{elapsed()}</span>
                </div>
              </Show>
            </Show>
          </Show>
          <Show when={dropping()}>
            <div class="drop">
              <IconApk />
              <span>Drop to install</span>
            </div>
          </Show>
        </main>


        <Show when={view() === "apps"}>
          <aside class="sheet">
            <header class="sheet-head">
              <h1>Apps</h1>
              <button type="button" class="head-btn push" onClick={pickApk} disabled={!running()}>Install APK</button>
              <button type="button" class="icon-btn" onClick={() => void loadApps()} disabled={!running()} aria-label="Refresh"><IconRefresh /></button>
              <button type="button" class="icon-btn" onClick={() => setView("device")} aria-label="Close"><IconX /></button>
            </header>
            <Show when={running()} fallback={<div class="empty"><p>Android isn't running</p><small>Start it to see and manage apps.</small></div>}>
              <Show when={!appsError()} fallback={<div class="banner error"><span>{appsError()}</span></div>}>
                <Show when={apps()} fallback={<div class="empty"><span class="spinner" /></div>}>
                  <Show when={apps()!.length} fallback={<div class="empty"><p>No apps installed yet</p><small>Drag an APK file onto the window, or press Install APK.</small></div>}>
                    <ul class="list">
                      <For each={apps()!}>
                        {(pkg) => (
                          <li class="item">
                            <span class="item-text">
                              <span class="item-name">{appLabel(pkg)}</span>
                              <small>{pkg}</small>
                            </span>
                            <button type="button" class="icon-btn" onClick={() => api.launch(pkg).then(() => setView("device")).catch((e) => toast({ title: errorText(e), kind: "error" }))} aria-label={`Open ${pkg}`} title="Open"><IconPlay /></button>
                            <button type="button" class="icon-btn danger" onClick={() => removeApp(pkg)} aria-label={`Uninstall ${pkg}`} title="Uninstall"><IconTrash /></button>
                          </li>
                        )}
                      </For>
                    </ul>
                  </Show>
                </Show>
              </Show>
            </Show>
            <p class="note">Android 9 for x86. Apps built only for ARM phones don't install.</p>
          </aside>
        </Show>

        <Show when={view() === "settings" && settings()}>
          <aside class="sheet settings">
            <header class="sheet-head">
              <h1>Settings</h1>
              <button type="button" class="icon-btn push" onClick={() => setView("device")} aria-label="Close"><IconX /></button>
            </header>
            <Field label="Device">
              <Choice value={settings()!.profile} options={[["phone", "Phone"], ["tablet", "Tablet"]]} onChange={(profile) => saveSettings({ profile })} />
            </Field>
            <Field label="Memory">
              <Choice value={String(settings()!.memoryMb)} options={[["2048", "2 GB"], ["3072", "3 GB"], ["4096", "4 GB"], ["6144", "6 GB"]]} onChange={(v) => saveSettings({ memoryMb: Number(v) })} />
            </Field>
            <Field label="Processor cores">
              <Choice value={String(settings()!.cpus)} options={[1, 2, 4, 6, 8].filter((n) => n <= (info()?.hostCpus ?? 4)).map((n) => [String(n), String(n)] as [string, string])} onChange={(v) => saveSettings({ cpus: Number(v) })} />
            </Field>
            <Field label="Speed-up">
              <Choice value={settings()!.accel === "tcg" ? "tcg" : "auto"} options={[["auto", "Hardware"], ["tcg", "Software only"]]} onChange={(v) => saveSettings({ accel: v as Settings["accel"] })} />
              <small class="note">
                <Show when={hw()?.state === "ready" && vm().accel === "whpx"}>
                  <b class="ok">Hardware speed-up is on.</b>
                </Show>
                <Show when={hw()?.state === "ready" && vm().accel !== "whpx"}>
                  Windows Hypervisor Platform is on and running.{" "}
                  <Show when={vm().accel === "tcg" && vm().accelError}>
                    <b>But QEMU couldn't use it, so Android runs slowly: {vm().accelError}</b>
                  </Show>
                </Show>
                <Show when={hw()?.state === "feature_off"}>
                  <b>Virtualization is on, but the Windows feature "Windows Hypervisor Platform" is off.</b> Task Manager's "Virtualization: Enabled" only covers the BIOS setting. Turn the feature on and restart the PC for full speed.
                </Show>
                <Show when={hw()?.state === "hypervisor_off"}>
                  <b>Windows Hypervisor Platform is installed, but the Windows hypervisor isn't running.</b> Restart the PC. If that doesn't help, run <code>bcdedit /set hypervisorlaunchtype auto</code> in a terminal opened as administrator, then restart.
                </Show>
                <Show when={hw()?.state === "firmware_off"}>
                  <b>Virtualization is off in the BIOS.</b> Turn on SVM (AMD) or VT-x (Intel) in the BIOS/UEFI setup, then turn on Windows Hypervisor Platform.
                </Show>
                <Show when={!hw() || hw()?.state === "unsupported"}>
                  Hardware speed-up uses Windows Hypervisor Platform. Without it, Android runs, but slowly.
                </Show>
              </small>
              <Show when={hw()?.state === "feature_off" || hw()?.state === "firmware_off"}>
                <button type="button" class="path" onClick={() => api.openWindowsFeatures().catch((e) => toast({ title: errorText(e), kind: "error" }))}>
                  <IconFolder />
                  <span>Open Windows Features (asks for admin), tick Windows Hypervisor Platform, restart the PC</span>
                </button>
              </Show>
            </Field>
            <Field label="Theme">
              <Choice value={theme()} options={[["dark", "Dark"], ["light", "Light"]]} onChange={(v) => setThemeSignal(v as "dark" | "light")} />
            </Field>
            <small class="note">Device, memory and core changes apply the next time Android starts.</small>
            <Field label="Storage">
              <button type="button" class="btn danger" onClick={wipe}>Erase Android</button>
              <small class="note">Kept in {info()?.dataDir}</small>
            </Field>
            <div class="about">
              <img src="/icon.png" alt="" width="32" height="32" />
              <div class="about-text">
                <span class="about-name">Light Android Emulator<span class="about-ver">{info()?.version}</span></span>
                <button type="button" class="link" onClick={() => info() && api.openUrl(info()!.repo)}>Source code and licenses on GitHub</button>
              </div>
            </div>
          </aside>
        </Show>
      </div>

      <div class="toasts">
        <For each={toasts}>
          {(t) => (
            <div class="toast" classList={{ error: t.kind === "error", done: t.kind === "done" }}>
              <div class="toast-text">
                <span class="toast-title">{t.title}</span>
                <Show when={t.detail}><small>{t.detail}</small></Show>
                <Show when={t.progress !== undefined}>
                  <div class="bar"><span style={{ width: `${Math.round((t.progress ?? 0) * 100)}%` }} /></div>
                </Show>
              </div>
              <Show when={t.path}>
                <button type="button" class="icon-btn" onClick={() => api.reveal(t.path!)} aria-label="Show in folder" title="Show in folder"><IconFolder /></button>
              </Show>
              <button type="button" class="icon-btn" onClick={() => dismiss(t.id)} aria-label="Dismiss"><IconX /></button>
            </div>
          )}
        </For>
      </div>

      <Show when={confirmReq()}>
        {(req) => (
          <div class="scrim" onClick={(e) => e.target === e.currentTarget && (req().resolve(false), setConfirmReq(null))}>
            <div class="dialog" role="alertdialog" aria-modal="true">
              <h2>{req().title}</h2>
              <p>{req().body}</p>
              <div class="dialog-actions">
                <button type="button" class="btn" onClick={() => (req().resolve(false), setConfirmReq(null))}>Cancel</button>
                <button type="button" class="btn" classList={{ danger: req().danger, primary: !req().danger }} onClick={() => (req().resolve(true), setConfirmReq(null))}>{req().ok}</button>
              </div>
            </div>
          </div>
        )}
      </Show>
    </div>
  );
}

/** com.example.my_app -> "My app" (a readable guess; APK labels need the APK). */
function appLabel(pkg: string): string {
  const last = pkg.split(".").pop() ?? pkg;
  const words = last.replace(/[_-]+/g, " ").replace(/([a-z])([A-Z])/g, "$1 $2").trim();
  return words ? words[0].toUpperCase() + words.slice(1) : pkg;
}

function RailBtn(props: { label: string; onClick: () => void; disabled?: boolean; class?: string; children: JSX.Element }) {
  return (
    <button type="button" class={`rail-btn ${props.class ?? ""}`} onClick={props.onClick} disabled={props.disabled} aria-label={props.label} title={props.label}>
      {props.children}
    </button>
  );
}

function Field(props: { label: string; children: JSX.Element }) {
  return (
    <div class="field">
      <span class="label">{props.label}</span>
      {props.children}
    </div>
  );
}

function Choice<T extends string>(props: { value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <div class="choice" role="radiogroup">
      <For each={props.options}>
        {([v, label]) => (
          <button type="button" role="radio" aria-checked={props.value === v} classList={{ on: props.value === v }} onClick={() => props.onChange(v)}>
            {label}
          </button>
        )}
      </For>
    </div>
  );
}

function Setup(props: { state: string; error: string; progress: { done: number; total: number }; onRetry: () => void }) {
  const pct = () => (props.progress.total ? Math.min(100, Math.round((props.progress.done / props.progress.total) * 100)) : 0);
  return (
    <div class="setup">
      <Show
        when={props.state !== "error"}
        fallback={
          <>
            <div class="banner error"><span>{props.error}</span></div>
            <button type="button" class="btn primary" onClick={props.onRetry}>Try again</button>
          </>
        }
      >
        <span class="spinner big" />
        <h1>Setting up Android</h1>
        <Show when={props.progress.total} fallback={<p class="note">Checking the files</p>}>
          <div class="bar wide"><span style={{ width: `${pct()}%` }} /></div>
          <p class="note">
            {formatBytes(props.progress.done)} of {formatBytes(props.progress.total)}. This happens only the first time.
          </p>
        </Show>
      </Show>
    </div>
  );
}

/** The device screen: VNC frames drawn to a canvas, mouse and keys sent back. */
// The phone body around the screen: side bezel and the navigation bar below it.
const PHONE_PAD = 10;
const NAV_H = 50;

function Screen(props: { vm: VmState; canvas: (c: HTMLCanvasElement) => void; running: boolean; press: (k: Key) => void }) {
  let canvas!: HTMLCanvasElement;
  let frame!: HTMLDivElement;
  const [fb, setFb] = createSignal({ w: props.vm.width || 720, h: props.vm.height || 1280 });
  const [box, setBox] = createSignal({ w: 0, h: 0 });
  const [connected, setConnected] = createSignal(false);
  let conn: Connection | null = null;
  let retry = 0;
  let buttons = 0;

  // Fit the screen into the space left by the rail, keeping its shape.
  onMount(() => {
    props.canvas(canvas);
    const stage = frame.parentElement!;
    const ro = new ResizeObserver(() => {
      const pad = 24;
      const aw = stage.clientWidth - pad * 2 - PHONE_PAD * 2;
      const ah = stage.clientHeight - pad * 2 - PHONE_PAD - NAV_H;
      const { w, h } = fb();
      const scale = Math.min(aw / w, ah / h);
      setBox({ w: Math.max(0, Math.floor(w * scale)), h: Math.max(0, Math.floor(h * scale)) });
    });
    ro.observe(stage);
    createEffect(() => {
      fb();
      ro.disconnect();
      ro.observe(stage);
    });
    onCleanup(() => ro.disconnect());
  });

  function open(port: number) {
    const surface = new CanvasSurface(canvas);
    surface.onResize = (w, h) => setFb({ w, h });
    conn = connect(port, surface, {
      onOpen: () => setConnected(true),
      onClose: () => {
        setConnected(false);
        conn = null;
        // QEMU may not be listening yet, or the VM restarted: try again.
        retry = window.setTimeout(() => {
          if (props.vm.wsPort === port) open(port);
        }, 700);
      },
    });
  }

  createEffect(() => {
    const port = props.vm.wsPort;
    clearTimeout(retry);
    conn?.close();
    conn = null;
    if (port) open(port);
  });
  onCleanup(() => {
    clearTimeout(retry);
    conn?.close();
  });

  const point = (e: PointerEvent | WheelEvent) => toFramebuffer(e.clientX, e.clientY, canvas.getBoundingClientRect(), fb().w, fb().h);

  function onPointer(e: PointerEvent) {
    if (!conn) return;
    if (e.type === "pointerdown") {
      canvas.focus();
      canvas.setPointerCapture(e.pointerId);
    }
    buttons = buttonMask(e.buttons);
    const [x, y] = point(e);
    conn.pointer(buttons, x, y);
    e.preventDefault();
  }

  function onWheel(e: WheelEvent) {
    if (!conn) return;
    const [x, y] = point(e);
    const bit = e.deltaY < 0 ? 8 : 16;
    conn.pointer(buttons | bit, x, y);
    conn.pointer(buttons, x, y);
    e.preventDefault();
  }

  function onKey(e: KeyboardEvent) {
    if (!conn) return;
    // Let Windows keep Alt+F4 and Alt+Tab.
    if (e.altKey && (e.key === "F4" || e.key === "Tab")) return;
    conn.key(e.type === "keydown", keysym(e.key), scancode(e.code));
    e.preventDefault();
  }

  return (
    <div class="phone" ref={frame} style={{ padding: `${PHONE_PAD}px ${PHONE_PAD}px 0` }}>
    <div class="bezel" style={{ width: `${box().w}px`, height: `${box().h}px` }}>
      <canvas
        ref={canvas}
        class="screen"
        tabIndex={0}
        onPointerDown={onPointer}
        onPointerMove={onPointer}
        onPointerUp={onPointer}
        onWheel={onWheel}
        onKeyDown={onKey}
        onKeyUp={onKey}
        onContextMenu={(e) => e.preventDefault()}
      />
      <Show when={!connected()}>
        <div class="screen-wait"><span class="spinner" /></div>
      </Show>
    </div>
    <nav class="navbar" style={{ height: `${NAV_H}px` }} aria-label="Android navigation">
      <button type="button" class="nav-btn" onClick={() => props.press("back")} disabled={!props.running} aria-label="Back" title="Back"><IconBack /></button>
      <button type="button" class="nav-btn" onClick={() => props.press("home")} disabled={!props.running} aria-label="Home" title="Home"><IconHome /></button>
      <button type="button" class="nav-btn" onClick={() => props.press("recents")} disabled={!props.running} aria-label="Recent apps" title="Recent apps"><IconRecents /></button>
    </nav>
    </div>
  );
}
