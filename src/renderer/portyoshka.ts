/**
 * Tauri replacement for the Electron preload bridge.
 *
 * The renderer was written against `window.portyoshka` (see `api.ts`), which
 * Electron's contextBridge populated from `src/preload.ts`. Tauri has no
 * preload script, so this module builds the exact same `PortyoshkaApi` object on
 * top of `@tauri-apps/api` and installs it before the React app is imported.
 *
 * Command names, argument shapes and event names are frozen in
 * `docs/rust-port-plan.md`.
 */
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import type {
  AppErrorInfo,
  ErrorCode,
  IpcResult,
  LibraryEntry,
  MainEvent,
  ModCatalog,
  PortConfig,
  PortyoshkaApi,
  RomStatus,
  SettingsData,
  UpdateCheckResponse,
} from '../shared/types';

/**
 * Tauri rejects `invoke` with the serialised `AppErrorInfo` (commands return
 * `Result<T, AppErrorInfo>`), or with a plain string for transport-level
 * failures such as an unknown command. Both are folded back into the shape the
 * Electron handlers used to produce.
 */
function normalizeError(err: unknown): AppErrorInfo {
  if (typeof err === 'string') {
    return { code: 'UNKNOWN', message: err };
  }
  if (err !== null && typeof err === 'object') {
    const candidate = err as Partial<AppErrorInfo>;
    if (typeof candidate.code === 'string' && typeof candidate.message === 'string') {
      return {
        code: candidate.code as ErrorCode,
        message: candidate.message,
        ...(typeof candidate.detail === 'string' ? { detail: candidate.detail } : {}),
      };
    }
  }
  return { code: 'UNKNOWN', message: String(err) };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<IpcResult<T>> {
  try {
    return { ok: true, data: await invoke<T>(cmd, args) };
  } catch (err) {
    return { ok: false, error: normalizeError(err) };
  }
}

/**
 * Same result wrapping for the window APIs, which live in the Tauri window
 * plugin rather than in an `invoke` command.
 */
async function callWindow<T>(operation: () => Promise<T>): Promise<IpcResult<T>> {
  try {
    return { ok: true, data: await operation() };
  } catch (err) {
    return { ok: false, error: normalizeError(err) };
  }
}

/** Chunked `btoa`, so large icons cannot blow the argument/stack limits. */
function toBase64(data: ArrayBuffer): string {
  const bytes = new Uint8Array(data);
  const chunkSize = 0x8000;
  let binary = '';
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunkSize));
  }
  return btoa(binary);
}

/**
 * `listen` resolves to an async unlisten function, while `PortyoshkaApi` expects
 * a synchronous disposer. This adapts the two and tolerates `unlisten` being
 * called before the subscription finished registering.
 */
function subscribe<T>(event: string, cb: (payload: T) => void): () => void {
  let unlisten: UnlistenFn | null = null;
  let disposed = false;
  void listen<T>(event, (e) => cb(e.payload))
    .then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    })
    .catch(() => {
      // Without a Tauri runtime (plain `vite` in a browser) there is no event bus.
    });
  return () => {
    disposed = true;
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  };
}

const api: PortyoshkaApi = {
  getLibrary: () => call<LibraryEntry[]>('library_get'),
  getCatalog: () => call<PortConfig[]>('catalog_get'),
  checkForUpdates: (force = false) => call<UpdateCheckResponse>('updates_check', { force }),
  installUpdate: () => call<null>('update_install'),
  startInstall: (portId) => call<null>('install_start', { portId }),
  cancelInstall: (portId) => call<null>('install_cancel', { portId }),
  pickRom: (portId) => call<RomStatus>('rom_pick', { portId }),
  importRom: (portId, filePath) => call<RomStatus>('rom_import', { portId, filePath }),
  getRomStatus: (portId) => call<RomStatus>('rom_status', { portId }),
  launch: (portId) => call<null>('launch_start', { portId }),
  stopLaunch: (portId) => call<null>('launch_stop', { portId }),
  showFolder: (portId) => call<null>('port_show_folder', { portId }),
  openRepo: (portId) => call<null>('port_open_repo', { portId }),
  openExternal: (url) => call<null>('shell_open_external', { url }),
  addSteamShortcut: (portId, iconData) =>
    call<string>('steam_add_shortcut', {
      portId,
      iconData: iconData ? toBase64(iconData) : null,
    }),
  removeSteamShortcut: (portId) => call<null>('steam_remove_shortcut', { portId }),
  uninstall: (portId, keepSettings) => call<null>('uninstall_start', { portId, keepSettings }),
  exportLog: (portId, content) => call<string | null>('log_export', { portId, content }),
  getMods: (portId) => call<ModCatalog>('mods_get', { portId }),
  installMod: (portId, modId) => call<ModCatalog>('mods_install', { portId, modId }),
  uninstallMod: (portId, modId) => call<ModCatalog>('mods_uninstall', { portId, modId }),
  getSettings: () => call<SettingsData>('settings_get'),
  setSettings: (patch) => call<SettingsData>('settings_set', { patch }),
  setPortDirOverride: (portId, dir) =>
    call<SettingsData>('settings_set_port_dir_override', { portId, dir }),
  pickDirectory: () => call<string | null>('dialog_pick_directory'),
  minimizeWindow: () =>
    callWindow(async () => {
      await getCurrentWindow().minimize();
      return null;
    }),
  toggleMaximizeWindow: () =>
    callWindow(async () => {
      await getCurrentWindow().toggleMaximize();
      return null;
    }),
  closeWindow: () =>
    callWindow(async () => {
      await getCurrentWindow().close();
      return null;
    }),
  getWindowMaximized: () => callWindow(() => getCurrentWindow().isMaximized()),
  onWindowStateChange: (cb) => subscribe<boolean>('portyoshka:windowState', cb),
  onEvent: (cb) => subscribe<MainEvent>('portyoshka:event', cb),
  // WebView2 swallows native file drops, so an HTML5 File has no path here.
  // Paths instead arrive through `onDragDropEvent` below.
  getPathForFile: () => '',
};

const DRAG_OVER_EVENT = 'portyoshka:drag-over';
const DRAG_LEAVE_EVENT = 'portyoshka:drag-leave';
const ROM_DROP_EVENT = 'portyoshka:rom-drop';

interface DragDetail {
  portId?: string;
  paths?: string[];
}

/**
 * Tauri intercepts native drag-and-drop, so `dataTransfer.files` is empty in
 * the webview. Subscribe once to the native drag-drop stream, translate the
 * physical cursor position into CSS pixels, hit-test for the card under the
 * pointer and re-broadcast DOM CustomEvents that `useRomDrop` listens for.
 */
function initNativeDragDrop(): void {
  if (!isTauri()) return;
  void getCurrentWebview()
    .onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type === 'leave') {
        window.dispatchEvent(new CustomEvent(DRAG_LEAVE_EVENT));
        return;
      }
      const ratio = window.devicePixelRatio || 1;
      const x = payload.position.x / ratio;
      const y = payload.position.y / ratio;
      const target = document.elementFromPoint(x, y)?.closest('[data-port-id]');
      const portId = (target as HTMLElement | null)?.dataset.portId;
      if (payload.type === 'drop') {
        if (!portId) return;
        window.dispatchEvent(
          new CustomEvent<DragDetail>(ROM_DROP_EVENT, { detail: { portId, paths: payload.paths } }),
        );
        return;
      }
      // Enter/over: always re-broadcast, with `portId` undefined when the
      // pointer is not above a card. `useRomDrop` clears the highlight for
      // every card whose id does not match, so moving off a card stops it
      // glowing instead of leaving a stale drop hint.
      window.dispatchEvent(new CustomEvent<DragDetail>(DRAG_OVER_EVENT, { detail: { portId } }));
    })
    .catch(() => {
      // Drag-and-drop is a nicety; a failed subscription must not break the app.
    });
}

(window as unknown as { portyoshka: PortyoshkaApi }).portyoshka = api;

initNativeDragDrop();
