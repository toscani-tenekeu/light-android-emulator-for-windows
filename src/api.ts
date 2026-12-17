import { invoke } from "@tauri-apps/api/core";

export type Profile = "phone" | "tablet";
export type Accel = "auto" | "whpx" | "kvm" | "tcg";

export interface Settings {
  profile: Profile;
  memoryMb: number;
  cpus: number;
  accel: Accel;
}

export type Phase = "stopped" | "starting" | "booting" | "running" | "stopping" | "error";

export interface VmState {
  phase: Phase;
  accel?: string | null;
  wsPort?: number | null;
  width: number;
  height: number;
  message?: string | null;
  bootSeconds?: number | null;
  accelError?: string | null;
}

export interface HwStatus {
  state: "ready" | "firmware_off" | "feature_off" | "hypervisor_off" | "unsupported";
  firmware?: boolean | null;
  feature: boolean;
  hypervisor: boolean;
}

export interface AppInfo {
  version: string;
  repo: string;
  dataDir: string;
  hostCpus: number;
}

export interface InstallEvent {
  id: number;
  name: string;
  phase: "progress" | "installing" | "done" | "error";
  sent: number;
  total: number;
  message?: string | null;
}

export type Key = "home" | "back" | "recents" | "volume_up" | "volume_down" | "power" | "menu";

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<Settings>("set_settings", { settings }),
  prepareRuntime: () => invoke<void>("prepare_runtime"),
  vmState: () => invoke<VmState>("vm_state"),
  start: () => invoke<void>("start_vm"),
  stop: () => invoke<void>("stop_vm"),
  reset: () => invoke<void>("reset_vm"),
  key: (key: Key) => invoke<void>("press_key", { key }),
  rotate: () => invoke<number>("rotate"),
  install: (path: string) => invoke<number>("install_apk", { path }),
  listApps: () => invoke<string[]>("list_apps"),
  launch: (pkg: string) => invoke<void>("launch_app", { package: pkg }),
  uninstall: (pkg: string) => invoke<void>("uninstall_app", { package: pkg }),
  saveScreenshot: (png: Uint8Array) => invoke<string>("save_screenshot", png),
  reveal: (path: string) => invoke<void>("reveal", { path }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openWindowsFeatures: () => invoke<void>("open_windows_features"),
  hwStatus: () => invoke<HwStatus>("hw_status"),
  wipeData: () => invoke<void>("wipe_data"),
};
