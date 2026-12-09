const UNITS = ['byte', 'kilobyte', 'megabyte', 'gigabyte', 'terabyte'] as const;

function scale(bytes: number) {
  let i = 0;
  while (bytes >= 1000 && i < UNITS.length - 1) {
    bytes /= 1000;
    i++;
  }
  return {value: bytes, unit: UNITS[i]};
}

export function fmtBytes(bytes: number): string {
  const {value, unit} = scale(bytes);
  return new Intl.NumberFormat(undefined, {style: 'unit', unit, unitDisplay: 'short', maximumFractionDigits: 1}).format(value);
}

export function fmtSpeed(bps: number): string {
  if (bps <= 0) return '—';
  const {value, unit} = scale(bps);
  return new Intl.NumberFormat(undefined, {style: 'unit', unit: `${unit}-per-second`, unitDisplay: 'short', maximumFractionDigits: 1}).format(value);
}

export function fmtTime(ms: number, withDay = true): string {
  return new Intl.DateTimeFormat(undefined, withDay ? {weekday: 'short', hour: 'numeric', minute: '2-digit'} : {hour: 'numeric', minute: '2-digit'}).format(ms);
}

// UI-side mirror of core/src/protect.rs, only to grey out buttons; Rust checks again before any delete.
const PROTECTED = [
  /^[a-z]:\\?$/i,
  /^[a-z]:\\(windows|recovery|boot|system volume information|\$[^\\]*)(\\|$)/i,
  /^[a-z]:\\program files/i,
  /^[a-z]:\\programdata\\microsoft(\\|$)/i,
  /^[a-z]:\\(pagefile\.sys|hiberfil\.sys|swapfile\.sys|bootmgr|programdata|users)\\?$/i,
  /^[a-z]:\\users\\[^\\]+\\?$/i,
];

export function isProtected(path: string): boolean {
  return PROTECTED.some(re => re.test(path));
}
