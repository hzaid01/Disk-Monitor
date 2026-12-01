// shortcut: mock data for Timeline and Big files, replace with DB reads when the collector writes them (PLAN Phases 2, 5, 6).

export const DO_CACHE_BYTES = 6_100_000_000;

// 7 days, one point every 6 h; free space in bytes.
const GB = 1_000_000_000;
const FREE_GB = [58.2, 58.1, 57.9, 57.9, 57.6, 57.4, 53.1, 52.9, 52.8, 52.6, 52.5, 52.4, 52.4, 52.2, 47.6, 47.5, 47.2, 47.1, 47.0, 46.8, 46.7, 46.5, 42.3, 41.9, 41.6, 41.5, 41.4, 41.3];
const START = Date.parse('2026-11-23T00:00:00');
export const FREE_SPACE = FREE_GB.map((gb, i) => ({t: START + i * 6 * 3600_000, free: gb * GB}));

export type Cause = {path: string; bytes: number; linkedTo: string | null};
export type Drop = {id: string; from: number; to: number; bytes: number; causes: Cause[]};

export const DROPS: Drop[] = [
  {
    id: 'd3',
    from: START + 21 * 6 * 3600_000,
    to: START + 22 * 6 * 3600_000,
    bytes: 4.4 * GB,
    causes: [
      {path: 'C:\\Windows\\SoftwareDistribution\\Download', bytes: 2.9 * GB, linkedTo: 'Windows Update'},
      {path: 'C:\\Windows\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache', bytes: 1.3 * GB, linkedTo: 'Windows Update'},
      {path: 'C:\\Users\\me\\Downloads\\ubuntu-24.04.iso', bytes: 0.2 * GB, linkedTo: null},
    ],
  },
  {
    id: 'd2',
    from: START + 13 * 6 * 3600_000,
    to: START + 14 * 6 * 3600_000,
    bytes: 4.6 * GB,
    causes: [
      {path: 'C:\\Users\\me\\AppData\\Local\\Google\\Chrome\\User Data\\OptGuideOnDeviceModel', bytes: 4.0 * GB, linkedTo: 'Chrome on-device AI model'},
      {path: 'C:\\Users\\me\\AppData\\Local\\Temp', bytes: 0.6 * GB, linkedTo: null},
    ],
  },
  {
    id: 'd1',
    from: START + 5 * 6 * 3600_000,
    to: START + 6 * 6 * 3600_000,
    bytes: 4.3 * GB,
    causes: [
      {path: 'C:\\Program Files\\Microsoft Office\\root', bytes: 2.8 * GB, linkedTo: 'Microsoft Office update'},
      {path: 'C:\\Users\\me\\AppData\\Local\\Packages\\CanonicalGroupLimited.Ubuntu_79rhkp1fndgsc\\LocalState\\ext4.vhdx', bytes: 1.5 * GB, linkedTo: null},
    ],
  },
];

export type BigFile = {path: string; bytes: number; history: number[]; note?: string};

export const BIG_FILES: BigFile[] = [
  {
    path: 'C:\\Users\\me\\AppData\\Local\\Packages\\CanonicalGroupLimited.Ubuntu_79rhkp1fndgsc\\LocalState\\ext4.vhdx',
    bytes: 19.5 * GB,
    history: [17.2, 17.4, 17.9, 18.0, 18.6, 19.1, 19.5].map(g => g * GB),
    note: 'WSL disk. Deleting it deletes your Linux install; shrink it with WSL tools instead.',
  },
  {
    path: 'C:\\Users\\me\\AppData\\Local\\Google\\Chrome\\User Data',
    bytes: 7.7 * GB,
    history: [3.5, 3.6, 3.6, 7.6, 7.6, 7.7, 7.7].map(g => g * GB),
  },
  {path: 'C:\\hiberfil.sys', bytes: 6.3 * GB, history: Array(7).fill(6.3 * GB)},
  {
    path: 'C:\\Windows\\SoftwareDistribution\\Download',
    bytes: 3.4 * GB,
    history: [0.4, 0.4, 0.5, 0.5, 0.5, 3.3, 3.4].map(g => g * GB),
  },
  {path: 'C:\\Users\\me\\Downloads\\ubuntu-24.04.iso', bytes: 5.9 * GB, history: [0, 0, 0, 0, 0, 5.9, 5.9].map(g => g * GB)},
];
