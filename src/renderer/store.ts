import { create } from 'zustand';
import { api } from './api';
import { iconUrl } from './icons';
import type {
  AppErrorInfo,
  InstallProgress,
  LibraryEntry,
  ModCatalog,
  SelfUpdateInfo,
  SelfUpdateProgress,
  SettingsData,
  UpdateCheckResult,
} from '../shared/types';

export interface LogLine {
  stream: 'stdout' | 'stderr';
  data: string;
}

export interface ToastItem {
  id: string;
  kind: 'error' | 'success';
  message: string;
  detail?: string;
  code?: string;
}

export type View = 'library' | 'mods' | 'downloads';

export type LibraryFilter = 'all' | 'installed' | 'not-installed' | 'attention';

export type LibrarySort = 'recent' | 'title' | 'version' | 'playtime';

export interface DownloadRecord {
  id: string;
  portId: string;
  name: string;
  sizeBytes: number;
  finishedAt: number;
  ok: boolean;
}

// The last known library/settings/update state is cached so the window paints
// its real content immediately on the next launch instead of the empty "no
// ports" state while the IPC round-trips complete.
const SNAPSHOT_KEY = 'portyoshka:snapshot:v1';
const SNAPSHOT_VERSION = 1;

interface Snapshot {
  version: number;
  library: LibraryEntry[];
  settings: SettingsData | null;
  updateInfo: UpdateCheckResult[];
  selfUpdate: SelfUpdateInfo | null;
}

type SnapshotSource = Pick<AppState, 'library' | 'settings' | 'updateInfo' | 'selfUpdate'>;

function readSnapshot(): Partial<SnapshotSource> {
  try {
    const raw = localStorage.getItem(SNAPSHOT_KEY);
    if (!raw) {
      return {};
    }
    const parsed = JSON.parse(raw) as Snapshot;
    if (!parsed || parsed.version !== SNAPSHOT_VERSION || !Array.isArray(parsed.library)) {
      return {};
    }
    return {
      library: parsed.library.filter((entry) => Boolean(entry?.port?.id && entry?.port?.displayName)),
      settings: parsed.settings ?? null,
      updateInfo: Array.isArray(parsed.updateInfo) ? parsed.updateInfo : [],
      selfUpdate: parsed.selfUpdate ?? null,
    };
  } catch {
    return {};
  }
}

function writeSnapshot(state: SnapshotSource): void {
  try {
    const snapshot: Snapshot = {
      version: SNAPSHOT_VERSION,
      library: state.library,
      // Never duplicate the GitHub token into localStorage.
      settings: state.settings ? { ...state.settings, githubToken: '' } : null,
      updateInfo: state.updateInfo,
      selfUpdate: state.selfUpdate,
    };
    localStorage.setItem(SNAPSHOT_KEY, JSON.stringify(snapshot));
  } catch {
    // Storage can be unavailable or full; the cache is only an optimisation.
  }
}

const cachedSnapshot = readSnapshot();

interface AppState {
  view: View;
  library: LibraryEntry[];
  installs: Record<string, InstallProgress>;
  busyInstalls: Record<string, boolean>;
  updateInfo: UpdateCheckResult[];
  selfUpdate: SelfUpdateInfo | null;
  selfUpdateProgress: SelfUpdateProgress | null;
  checkingUpdates: boolean;
  settings: SettingsData | null;
  logs: Record<string, LogLine[]>;
  lastExit: Record<string, { code: number | null; signal: string | null; failed: boolean }>;
  errors: ToastItem[];
  romPrompt: { portId: string; autoLaunch: boolean } | null;
  uninstallPrompt: string | null;
  updateDialogOpen: boolean;
  settingsDialogOpen: boolean;
  libraryQuery: string;
  libraryFilter: LibraryFilter;
  librarySort: LibrarySort;
  downloadsLog: DownloadRecord[];
  init(): Promise<void>;
  refresh(): Promise<void>;
  setView(view: View): void;
  setLibraryQuery(query: string): void;
  setLibraryFilter(filter: LibraryFilter): void;
  setLibrarySort(sort: LibrarySort): void;
  clearDownloadsLog(): void;
  checkUpdates(force: boolean): Promise<void>;
  installUpdate(): Promise<void>;
  install(portId: string): Promise<void>;
  cancelInstall(portId: string): Promise<void>;
  attachRom(portId: string, filePath?: string): Promise<boolean>;
  launch(portId: string): Promise<void>;
  stopLaunch(portId: string): Promise<void>;
  openRomPrompt(portId: string, autoLaunch: boolean): void;
  closeRomPrompt(): void;
  openUninstallPrompt(portId: string): void;
  closeUninstallPrompt(): void;
  uninstall(portId: string, keepSettings: boolean): Promise<void>;
  showFolder(portId: string): Promise<void>;
  openRepo(portId: string): Promise<void>;
  addToSteam(portId: string): Promise<void>;
  removeFromSteam(portId: string): Promise<void>;
  setUpdateDialogOpen(open: boolean): void;
  setSettingsDialogOpen(open: boolean): void;
  saveSettings(patch: Partial<Pick<SettingsData, 'rootInstallDir' | 'githubToken'>>): Promise<void>;
  setPortDirOverride(portId: string, dir: string | null): Promise<void>;
  pickDirectory(): Promise<string | null>;
  pushError(error: AppErrorInfo): void;
  pushSuccess(message: string): void;
  dismissError(index: number): void;
  exportLog(portId: string): Promise<void>;
  toggleLog(portId: string): void;
  visibleLogs: Record<string, boolean>;
  modsPortId: string | null;
  modsCatalog: Record<string, ModCatalog>;
  modsLoading: Record<string, boolean>;
  modsBusy: Record<string, boolean>;
  openMods(portId: string | null): void;
  setModsPort(portId: string): void;
  refreshMods(portId: string): Promise<void>;
  installMod(portId: string, modId: string): Promise<void>;
  uninstallMod(portId: string, modId: string): Promise<void>;
  openModPage(url: string): Promise<void>;
}

export const useStore = create<AppState>()((set, get) => ({
  view: 'library',
  library: cachedSnapshot.library ?? [],
  installs: {},
  busyInstalls: {},
  updateInfo: cachedSnapshot.updateInfo ?? [],
  selfUpdate: cachedSnapshot.selfUpdate ?? null,
  selfUpdateProgress: null,
  checkingUpdates: false,
  settings: cachedSnapshot.settings ?? null,
  logs: {},
  lastExit: {},
  errors: [],
  romPrompt: null,
  uninstallPrompt: null,
  updateDialogOpen: false,
  settingsDialogOpen: false,
  visibleLogs: {},
  libraryQuery: '',
  libraryFilter: 'all',
  librarySort: 'recent',
  downloadsLog: [],

  modsPortId: null,
  modsCatalog: {},
  modsLoading: {},
  modsBusy: {},

  async init() {
    api.onEvent((event) => {
      if (event.type === 'install-progress') {
        set((state) => {
          const installs = { ...state.installs, [event.progress.portId]: event.progress };
          const busyInstalls = { ...state.busyInstalls };
          let downloadsLog = state.downloadsLog;
          if (event.progress.stage === 'done' || event.progress.stage === 'cancelled') {
            delete busyInstalls[event.progress.portId];
            const entry = get().library.find((l) => l.port.id === event.progress.portId);
            const record: DownloadRecord = {
              id: `${event.progress.portId}-${Date.now()}`,
              portId: event.progress.portId,
              name: entry?.port.displayName ?? event.progress.portId,
              sizeBytes: event.progress.totalBytes,
              finishedAt: Date.now(),
              ok: event.progress.stage === 'done',
            };
            downloadsLog = [record, ...state.downloadsLog.filter((d) => d.portId !== event.progress.portId)].slice(0, 50);
          }
          return { installs, busyInstalls, downloadsLog };
        });
        if (event.progress.stage === 'done' || event.progress.stage === 'cancelled') {
          void get().refresh();
        }
      } else if (event.type === 'self-update-progress') {
        set({ selfUpdateProgress: event.progress });
      } else if (event.type === 'launch-output') {
        set((state) => ({
          logs: {
            ...state.logs,
            [event.portId]: [...(state.logs[event.portId] ?? []), { stream: event.stream, data: event.data }],
          },
        }));
      } else if (event.type === 'launch-exit') {
        set((state) => ({
          lastExit: {
            ...state.lastExit,
            [event.portId]: { code: event.code, signal: event.signal, failed: event.failed },
          },
        }));
        if (event.failed) {
          const entry = get().library.find((l) => l.port.id === event.portId);
          const name = entry?.port.displayName ?? event.portId;
          const how = event.signal
            ? `was killed by ${event.signal}`
            : `exited with code ${event.code ?? 'unknown'}`;
          get().pushError({
            code: 'LAUNCH_FAILED',
            message: entry?.port.noOutput
              ? `${name} ${how}.`
              : `${name} ${how}. Open "Output" on the card for details.`,
          });
        }
        void get().refresh();
      } else if (event.type === 'launch-restarted') {
        set((state) => ({
          logs: {
            ...state.logs,
            [event.portId]: [...(state.logs[event.portId] ?? []), { stream: 'stdout', data: 'Restarting without FUSE…\n' }],
          },
        }));
      }
    });

    // Library and settings are what the UI renders, so don't hold them behind
    // the update sweep: a cold cache means 28 network checks (the old code made
    // the first launch show "no ports" until that finished).
    const [library, settings] = await Promise.all([api.getLibrary(), api.getSettings()]);
    if (library.ok) set({ library: library.data });
    if (settings.ok) set({ settings: settings.data });
    if (library.ok || settings.ok) {
      writeSnapshot(get());
    }
    for (const result of [library, settings]) {
      if (!result.ok) get().pushError(result.error);
    }

    const updates = await api.checkForUpdates(false);
    if (updates.ok) {
      set({ updateInfo: updates.data.ports, selfUpdate: updates.data.self });
      writeSnapshot(get());
      const hasUpdate =
        updates.data.ports.some((u) => u.hasUpdate && !u.error) || updates.data.self.hasUpdate;
      if (hasUpdate) {
        set({ updateDialogOpen: true });
      }
    } else {
      get().pushError(updates.error);
    }

    setInterval(() => {
      const anyRunning = get().library.some((l) => l.running);
      if (anyRunning) {
        void get().refresh();
      }
    }, 8000);
  },

  async refresh() {
    const result = await api.getLibrary();
    if (result.ok) {
      set({ library: result.data });
      writeSnapshot(get());
    } else {
      get().pushError(result.error);
    }
  },

  setView(view) {
    set({ view });
  },

  setLibraryQuery(query) {
    set({ libraryQuery: query });
  },

  setLibraryFilter(filter) {
    set({ libraryFilter: filter });
  },

  setLibrarySort(sort) {
    set({ librarySort: sort });
  },

  clearDownloadsLog() {
    set({ downloadsLog: [] });
  },

  async checkUpdates(force) {
    set({ checkingUpdates: true });
    const result = await api.checkForUpdates(force);
    set({ checkingUpdates: false });
    if (result.ok) {
      set({ updateInfo: result.data.ports, selfUpdate: result.data.self });
      writeSnapshot(get());
      const hasUpdate =
        result.data.ports.some((u) => u.hasUpdate && !u.error) || result.data.self.hasUpdate;
      if (hasUpdate && force) {
        set({ updateDialogOpen: true });
      }
    } else {
      get().pushError(result.error);
    }
  },

  async installUpdate() {
    set({ selfUpdateProgress: null });
    const result = await api.installUpdate();
    if (!result.ok) {
      get().pushError(result.error);
      return;
    }
    // Windows and the AppImage path exit the app here, so the badge no longer
    // matters. The Linux package path only opens the .deb and returns, so keep
    // the badge: nothing has been installed until the user runs the package
    // and relaunches (the update check clears it then).
  },

  async install(portId) {
    set((state) => ({ busyInstalls: { ...state.busyInstalls, [portId]: true } }));
    const result = await api.startInstall(portId);
    if (!result.ok) {
      set((state) => {
        const busyInstalls = { ...state.busyInstalls };
        delete busyInstalls[portId];
        return { busyInstalls };
      });
      get().pushError(result.error);
      return;
    }
    // A finished install satisfies that port's pending update. The Rust side
    // already records this (so the next library refresh shows Play), but the
    // header badge and the update dialog are driven by `updateInfo`, so mirror
    // it here instead of waiting for the next update check.
    set((state) => ({
      updateInfo: state.updateInfo.map((info) =>
        info.portId === portId
          ? { ...info, installedVersion: info.latestVersion, hasUpdate: false, error: null }
          : info,
      ),
    }));
    writeSnapshot(get());
  },

  async cancelInstall(portId) {
    await api.cancelInstall(portId);
  },

  async attachRom(portId, filePath) {
    const result = filePath ? await api.importRom(portId, filePath) : await api.pickRom(portId);
    if (result.ok) {
      set({ romPrompt: null });
      await get().refresh();
      return true;
    }
    if (result.error.code !== 'CANCELLED') {
      get().pushError(result.error);
    }
    return false;
  },

  async launch(portId) {
    const result = await api.launch(portId);
    if (result.ok) {
      set((state) => ({
        logs: { ...state.logs, [portId]: [] },
        lastExit: {
          ...state.lastExit,
          [portId]: { code: null, signal: null, failed: false },
        },
      }));
      await get().refresh();
      return;
    }
    if (result.error.code === 'ROM_NOT_ATTACHED') {
      set({ romPrompt: { portId, autoLaunch: true } });
      return;
    }
    get().pushError(result.error);
  },

  async stopLaunch(portId) {
    await api.stopLaunch(portId);
  },

  openRomPrompt(portId, autoLaunch) {
    set({ romPrompt: { portId, autoLaunch } });
  },

  closeRomPrompt() {
    set({ romPrompt: null });
  },

  openUninstallPrompt(portId) {
    set({ uninstallPrompt: portId });
  },

  closeUninstallPrompt() {
    set({ uninstallPrompt: null });
  },

  async uninstall(portId, keepSettings) {
    const result = await api.uninstall(portId, keepSettings);
    if (result.ok) {
      set({ uninstallPrompt: null });
      await get().refresh();
    } else {
      get().pushError(result.error);
    }
  },

  async showFolder(portId) {
    const result = await api.showFolder(portId);
    if (!result.ok) {
      get().pushError(result.error);
    }
  },

  async openRepo(portId) {
    const result = await api.openRepo(portId);
    if (!result.ok) {
      get().pushError(result.error);
    }
  },

  async addToSteam(portId) {
    const entry = get().library.find((l) => l.port.id === portId);
    if (!entry) {
      return;
    }
    if (entry.inSteam) {
      await get().removeFromSteam(portId);
      return;
    }
    let iconData: ArrayBuffer | null = null;
    if (entry.port.icon) {
      const url = iconUrl(entry.port.icon);
      if (url) {
        try {
          iconData = await (await fetch(url)).arrayBuffer();
        } catch {
          // icon is nice-to-have; proceed without it
        }
      }
    }
    const result = await api.addSteamShortcut(portId, iconData);
    if (result.ok) {
      const name = entry.port.displayName;
      get().pushSuccess(`${name} added to Steam. Restart Steam to see it.`);
      await get().refresh();
    } else {
      get().pushError(result.error);
    }
  },

  async removeFromSteam(portId) {
    const result = await api.removeSteamShortcut(portId);
    if (result.ok) {
      const name = get().library.find((l) => l.port.id === portId)?.port.displayName ?? portId;
      get().pushSuccess(`${name} removed from Steam. Restart Steam to see the change.`);
      await get().refresh();
    } else {
      get().pushError(result.error);
    }
  },

  setUpdateDialogOpen(open) {
    set({ updateDialogOpen: open });
  },

  setSettingsDialogOpen(open) {
    set({ settingsDialogOpen: open });
  },

  async saveSettings(patch) {
    const result = await api.setSettings(patch);
    if (result.ok) {
      set({ settings: result.data });
      writeSnapshot(get());
    } else {
      get().pushError(result.error);
    }
  },

  async setPortDirOverride(portId, dir) {
    const result = await api.setPortDirOverride(portId, dir);
    if (result.ok) {
      set({ settings: result.data });
      writeSnapshot(get());
    } else {
      get().pushError(result.error);
    }
  },

  async pickDirectory() {
    const result = await api.pickDirectory();
    if (result.ok) {
      return result.data;
    }
    get().pushError(result.error);
    return null;
  },

  pushError(error) {
    const id = `${Date.now()}-${Math.random()}`;
    set((state) => ({
      errors: [
        ...state.errors,
        { message: error.message, detail: error.detail, code: error.code, id, kind: 'error' as const },
      ],
    }));
    setTimeout(() => {
      set((state) => ({ errors: state.errors.filter((e) => e.id !== id) }));
    }, 9000);
  },

  pushSuccess(message) {
    const id = `${Date.now()}-${Math.random()}`;
    set((state) => ({
      errors: [...state.errors, { message, id, kind: 'success' as const }],
    }));
    setTimeout(() => {
      set((state) => ({ errors: state.errors.filter((e) => e.id !== id) }));
    }, 6000);
  },

  async exportLog(portId) {
    const lines = get().logs[portId] ?? [];
    const exit = get().lastExit[portId];
    let content = lines.map((l) => l.data).join('');
    if (!content.endsWith('\n')) {
      content += '\n';
    }
    if (exit) {
      const how = exit.signal
        ? `killed by ${exit.signal}`
        : `exited with code ${exit.code ?? 'unknown'}`;
      content += `\n[process ${how}]\n`;
    }
    const result = await api.exportLog(portId, content);
    if (result.ok) {
      if (result.data) {
        get().pushSuccess(`Log saved to ${result.data}`);
      }
    } else {
      get().pushError(result.error);
    }
  },

  dismissError(index) {
    set((state) => ({ errors: state.errors.filter((_, i) => i !== index) }));
  },

  toggleLog(portId) {
    set((state) => ({
      visibleLogs: { ...state.visibleLogs, [portId]: !(state.visibleLogs[portId] ?? false) },
    }));
  },

  openMods(portId) {
    const ports = get().library.filter((e) => e.installed && e.port.mods);
    const selected = portId ?? get().modsPortId ?? ports[0]?.port.id ?? null;
    const valid = ports.some((e) => e.port.id === selected);
    const target = valid ? selected : (ports[0]?.port.id ?? null);
    set({ view: 'mods', modsPortId: target });
    if (target) {
      void get().refreshMods(target);
    }
  },

  setModsPort(portId) {
    set({ modsPortId: portId });
    void get().refreshMods(portId);
  },

  async refreshMods(portId) {
    set((state) => ({ modsLoading: { ...state.modsLoading, [portId]: true } }));
    const result = await api.getMods(portId);
    set((state) => ({ modsLoading: { ...state.modsLoading, [portId]: false } }));
    if (result.ok) {
      set((state) => ({ modsCatalog: { ...state.modsCatalog, [portId]: result.data } }));
    } else {
      get().pushError(result.error);
    }
  },

  async installMod(portId, modId) {
    set((state) => ({ modsBusy: { ...state.modsBusy, [portId]: true } }));
    const result = await api.installMod(portId, modId);
    set((state) => ({ modsBusy: { ...state.modsBusy, [portId]: false } }));
    if (result.ok) {
      set((state) => ({ modsCatalog: { ...state.modsCatalog, [portId]: result.data } }));
      const mod = result.data.mods.find((m) => m.id === modId);
      get().pushSuccess(`${mod?.title ?? modId} installed`);
    } else {
      get().pushError(result.error);
    }
  },

  async uninstallMod(portId, modId) {
    set((state) => ({ modsBusy: { ...state.modsBusy, [portId]: true } }));
    const result = await api.uninstallMod(portId, modId);
    set((state) => ({ modsBusy: { ...state.modsBusy, [portId]: false } }));
    if (result.ok) {
      set((state) => ({ modsCatalog: { ...state.modsCatalog, [portId]: result.data } }));
      const mod = result.data.mods.find((m) => m.id === modId);
      get().pushSuccess(`${mod?.title ?? modId} removed`);
    } else {
      get().pushError(result.error);
    }
  },

  async openModPage(url) {
    const result = await api.openExternal(url);
    if (!result.ok) {
      get().pushError(result.error);
    }
  },
}));
