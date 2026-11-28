import { useState } from 'react';
import {
  BarChart3,
  BookOpen,
  Database,
  Download,
  ExternalLink,
  HardDrive,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type { AdminStatusDto, CleanupResultDto } from '../types';
import { formatBytes } from '../utils/format';
import { TELEGRAM_DOC_LINKS } from './DashboardTab';
import { Badge, Button, Card } from './ui';

export function MaintenanceTab({
  status,
  onReloadStatus,
  onNotify,
}: {
  status: AdminStatusDto | null;
  onReloadStatus: () => Promise<void>;
  onNotify: (msg: string, tone?: 'success' | 'danger') => void;
}) {
  const [cleaning, setCleaning] = useState(false);
  const [cleanupResult, setCleanupResult] = useState<CleanupResultDto | null>(null);
  const [downloading, setDownloading] = useState(false);

  async function handleCleanup() {
    setCleaning(true);
    try {
      const res = await api.cleanup();
      setCleanupResult(res);
      onNotify(
        `Janitor removed ${res.removed_files} files (${formatBytes(res.freed_bytes)} freed).`,
      );
      await onReloadStatus();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Cleanup failed.', 'danger');
    } finally {
      setCleaning(false);
    }
  }

  async function handleBackup() {
    setDownloading(true);
    try {
      const filename = await api.downloadBackup();
      onNotify(`Downloaded SQLite backup: ${filename}`);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Backup download failed.', 'danger');
    } finally {
      setDownloading(false);
    }
  }

  return (
    <div className="space-y-5">
      <div>
        <h2 className="text-lg font-semibold text-white">Maintenance &amp; Operations</h2>
        <p className="text-xs text-slate-400">
          Disk cache janitor, consistent SQLite backups, Prometheus metrics, and Telegram references
        </p>
      </div>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        {/* Janitor Cleanup */}
        <Card className="flex flex-col justify-between p-5">
          <div>
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <HardDrive className="h-4 w-4 text-[#F472B6]" />
                <h3 className="text-sm font-semibold text-white">Janitor Cache Cleanup</h3>
              </div>
              <Badge tone="pink">
                {status ? formatBytes(status.tg_cache_bytes) : '—'}
              </Badge>
            </div>
            <p className="mt-2 text-xs text-slate-400">
              Prune stale downloaded files in the local <code className="font-mono text-slate-300">tg-api</code>{' '}
              working directory according to configured retention and disk cap rules.
            </p>

            {cleanupResult && (
              <div className="mt-3 rounded-lg border border-[#34D399]/30 bg-[#34D399]/10 p-3 text-xs space-y-1">
                <div className="font-semibold text-[#34D399]">Cleanup complete</div>
                <div className="flex justify-between text-slate-300">
                  <span>Removed files</span>
                  <span className="font-mono tabular-nums">{cleanupResult.removed_files}</span>
                </div>
                <div className="flex justify-between text-slate-300">
                  <span>Space freed</span>
                  <span className="font-mono tabular-nums">
                    {formatBytes(cleanupResult.freed_bytes)}
                  </span>
                </div>
                <div className="flex justify-between text-slate-300">
                  <span>Remaining cache</span>
                  <span className="font-mono tabular-nums">
                    {formatBytes(cleanupResult.remaining_bytes)}
                  </span>
                </div>
              </div>
            )}
          </div>

          <div className="mt-4 pt-3 border-t border-[#22283A]">
            <Button
              variant="primary"
              className="w-full"
              disabled={cleaning}
              onClick={handleCleanup}
            >
              {cleaning ? (
                <>
                  <RefreshCw className="h-4 w-4 animate-spin" />
                  Running Janitor…
                </>
              ) : (
                <>
                  <Trash2 className="h-4 w-4" />
                  Run Cleanup Now
                </>
              )}
            </Button>
          </div>
        </Card>

        {/* SQLite Backup */}
        <Card className="flex flex-col justify-between p-5">
          <div>
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Database className="h-4 w-4 text-[#38BDF8]" />
                <h3 className="text-sm font-semibold text-white">SQLite Database Backup</h3>
              </div>
              <Badge tone="sky">VACUUM INTO</Badge>
            </div>
            <p className="mt-2 text-xs text-slate-400">
              Download a point-in-time snapshot of MangoBox state including encrypted bot tokens,
              virtual token policies, and audit logs.
            </p>
          </div>

          <div className="mt-4 space-y-2 border-t border-[#22283A] pt-3">
            <Button
              className="w-full"
              disabled={downloading}
              onClick={handleBackup}
            >
              {downloading ? (
                <>
                  <RefreshCw className="h-4 w-4 animate-spin" />
                  Preparing Snapshot…
                </>
              ) : (
                <>
                  <Download className="h-4 w-4 text-[#38BDF8]" />
                  Download SQLite Backup
                </>
              )}
            </Button>
          </div>
        </Card>

        {/* Prometheus Metrics */}
        <Card className="flex flex-col justify-between p-5">
          <div>
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <BarChart3 className="h-4 w-4 text-[#34D399]" />
                <h3 className="text-sm font-semibold text-white">Prometheus Metrics</h3>
              </div>
              <Badge tone="success">/metrics</Badge>
            </div>
            <p className="mt-2 text-xs text-slate-400">
              Scrape endpoint exposing request counters, rate-limit drops, update dispatch counts,
              webhook delivery status, and supervisor restarts.
            </p>
          </div>

          <div className="mt-4 border-t border-[#22283A] pt-3">
            <a
              href="/metrics"
              target="_blank"
              rel="noreferrer"
              className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg border border-[#22283A] bg-[#181D2B] px-3.5 py-2 text-sm text-slate-200 transition-colors hover:border-[#34405E] hover:bg-[#1E2436]"
            >
              <ExternalLink className="h-4 w-4 text-[#34D399]" />
              Open /metrics
            </a>
          </div>
        </Card>
      </div>

      {/* Telegram Docs Reference */}
      <Card className="p-5">
        <div className="mb-3 flex items-center gap-2">
          <BookOpen className="h-4 w-4 text-[#F59E0B]" />
          <h3 className="text-sm font-semibold text-white">Telegram Bot API Reference Links</h3>
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {TELEGRAM_DOC_LINKS.map((doc) => (
            <a
              key={doc.url}
              href={doc.url}
              target="_blank"
              rel="noreferrer"
              className="flex items-center justify-between gap-3 rounded-lg border border-[#22283A] bg-[#0B0D14] px-3.5 py-2.5 text-xs transition-colors hover:border-[#38BDF8]/50"
            >
              <div className="min-w-0">
                <div className="font-medium text-slate-200">{doc.title}</div>
                <div className="truncate font-mono text-[11px] text-slate-500">{doc.url}</div>
              </div>
              <ExternalLink className="h-3.5 w-3.5 shrink-0 text-slate-400" />
            </a>
          ))}
        </div>
      </Card>
    </div>
  );
}
