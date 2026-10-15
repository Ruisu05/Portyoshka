import type { PortConfig } from '../../../shared/types';

export const paperboat: PortConfig = {
  id: 'paperboat',
  displayName: 'PaperBoat',
  repo: 'HarbourMasters/PaperBoat',
  description: 'A PC port of Paper Mario',
  icon: 'assets/icons/paperboat.png',
  assetPattern: {
    windows: '*Win64*.zip',
    linux: '*Linux*.zip',
  },
  executable: {
    windows: 'Paperboat.exe',
    linux: 'Paperboat.AppImage',
  },
  rom: {
    required: true,
    acceptedExtensions: ['.z64'],
    validHashes: {
      sha1: ['3837f44cda784b466c9a2d99df70d77c322b97a0'],
    },
    handling: 'native-wizard',
  },
  preserveOnUpdate: ['paperboat.cfg.json', 'paperboat.cfg.ini', '*.o2r', '*.otr', 'mods/**'],
  notes:
    'Verified against 1.0.1: the Linux zip contains Paperboat.AppImage (capitalised). Supports the US Paper Mario ROM only; the game runs its own asset extraction. No macOS build — the Mac release is a DMG.',
};
