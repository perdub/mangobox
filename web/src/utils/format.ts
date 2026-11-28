import type { Lang } from '../i18n';

export function formatBytes(bytes: number, lang: Lang = 'en'): string {
  const units = lang === 'ru' ? ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'] : ['B', 'KB', 'MB', 'GB', 'TB'];
  if (!Number.isFinite(bytes) || bytes <= 0) return `0 ${units[0]}`;
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / 1024 ** idx;
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export function formatUptime(secs: number, lang: Lang = 'en'): string {
  const [du, hu, mu, su] = lang === 'ru' ? ['д', 'ч', 'м', 'с'] : ['d', 'h', 'm', 's'];
  if (!Number.isFinite(secs) || secs < 0) return `0${su}`;
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  if (d > 0) return `${d}${du} ${h}${hu} ${m}${mu}`;
  if (h > 0) return `${h}${hu} ${m}${mu} ${s}${su}`;
  if (m > 0) return `${m}${mu} ${s}${su}`;
  return `${s}${su}`;
}

export function formatTimestamp(iso: string | null | undefined, lang: Lang = 'en'): string {
  if (!iso) return '-';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(lang === 'ru' ? 'ru-RU' : 'en-US', {
    month: 'short',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
  });
}

export function parseCsvStrings(input: string): string[] {
  return input
    .split(',')
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

export function parseCsvInts(input: string): number[] {
  return input
    .split(',')
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
    .map((s) => Number(s))
    .filter((n) => Number.isInteger(n));
}

export function resolveGatewayBaseUrl(publicBaseUrl?: string): string {
  const trimmed = publicBaseUrl?.trim().replace(/\/+$/, '');
  if (trimmed) return trimmed;
  if (typeof window !== 'undefined' && window.location?.origin) {
    return window.location.origin;
  }
  return 'http://127.0.0.1:8080';
}
