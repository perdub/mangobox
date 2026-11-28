import React, { useEffect, useState } from 'react';
import {
  BarChart3,
  BookOpen,
  Database,
  Download,
  ExternalLink,
  HardDrive,
  RefreshCw,
  Send,
  Trash2,
} from 'lucide-react';
import { api, ApiError } from '../api';
import { useI18n } from '../i18n';
import type {
  AdminStatusDto,
  BotPublicDto,
  CleanupResultDto,
  TelegramBackupConfigDto,
} from '../types';
import { formatBytes, formatTimestamp } from '../utils/format';
import { Badge, Button, Card, Field, Input, Select } from './ui';

export function MaintenanceTab({
  bots,
  status,
  onReloadStatus,
  onNotify,
}: {
  bots: BotPublicDto[];
  status: AdminStatusDto | null;
  onReloadStatus: () => Promise<void>;
  onNotify: (msg: string, tone?: 'success' | 'danger') => void;
}) {
  const { lang, t } = useI18n();
  const [cleaning, setCleaning] = useState(false);
  const [cleanupResult, setCleanupResult] = useState<CleanupResultDto | null>(null);
  const [downloading, setDownloading] = useState(false);

  const [tgConfig, setTgConfig] = useState<TelegramBackupConfigDto | null>(null);
  const [tgEnabled, setTgEnabled] = useState(false);
  const [tgBotId, setTgBotId] = useState<string>('');
  const [tgChatId, setTgChatId] = useState<string>('');
  const [tgThreadId, setTgThreadId] = useState<string>('');
  const [tgIntervalHours, setTgIntervalHours] = useState<number>(24);
  const [savingTg, setSavingTg] = useState(false);
  const [runningTg, setRunningTg] = useState(false);

  async function loadTelegramBackup() {
    try {
      const cfg = await api.getTelegramBackup();
      setTgConfig(cfg);
      setTgEnabled(cfg.enabled);
      setTgBotId(cfg.bot_id !== null ? String(cfg.bot_id) : bots[0] ? String(bots[0].id) : '');
      setTgChatId(cfg.chat_id !== null ? String(cfg.chat_id) : '');
      setTgThreadId(cfg.message_thread_id !== null ? String(cfg.message_thread_id) : '');
      setTgIntervalHours(cfg.interval_hours || 24);
    } catch (err) {
      onNotify(
        err instanceof ApiError ? err.message : t.maintenance.toasts.tgBackupLoadFailed,
        'danger',
      );
    }
  }

  useEffect(() => {
    void loadTelegramBackup();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function handleCleanup() {
    setCleaning(true);
    try {
      const res = await api.cleanup();
      setCleanupResult(res);
      onNotify(
        t.maintenance.toasts.cleanupDone(res.removed_files, formatBytes(res.freed_bytes, lang)),
      );
      await onReloadStatus();
    } catch (err) {
      onNotify(
        err instanceof ApiError ? err.message : t.maintenance.toasts.cleanupFailed,
        'danger',
      );
    } finally {
      setCleaning(false);
    }
  }

  async function handleBackup() {
    setDownloading(true);
    try {
      const filename = await api.downloadBackup();
      onNotify(t.maintenance.toasts.backupDownloaded(filename));
    } catch (err) {
      onNotify(
        err instanceof ApiError ? err.message : t.maintenance.toasts.backupFailed,
        'danger',
      );
    } finally {
      setDownloading(false);
    }
  }

  async function handleSaveTelegramBackup(e: React.FormEvent) {
    e.preventDefault();
    const trimmedChat = tgChatId.trim();
    let parsedChatId: number | null = null;
    if (trimmedChat) {
      const n = Number(trimmedChat);
      if (!Number.isInteger(n)) {
        onNotify(t.maintenance.toasts.tgBackupInvalidChatId, 'danger');
        return;
      }
      parsedChatId = n;
    } else if (tgEnabled) {
      onNotify(t.maintenance.toasts.tgBackupInvalidChatId, 'danger');
      return;
    }

    const trimmedThread = tgThreadId.trim();
    let parsedThreadId: number | null = null;
    if (trimmedThread) {
      const n = Number(trimmedThread);
      if (!Number.isInteger(n)) {
        onNotify(t.maintenance.toasts.tgBackupInvalidThreadId, 'danger');
        return;
      }
      parsedThreadId = n;
    }

    const parsedBotId = tgBotId ? Number(tgBotId) : null;
    const safeInterval = Number.isFinite(tgIntervalHours) && tgIntervalHours >= 1
      ? Math.floor(tgIntervalHours)
      : 24;

    setSavingTg(true);
    try {
      const saved = await api.saveTelegramBackup({
        enabled: tgEnabled,
        bot_id: parsedBotId,
        chat_id: parsedChatId,
        message_thread_id: parsedThreadId,
        interval_hours: safeInterval,
      });
      setTgConfig(saved);
      setTgIntervalHours(saved.interval_hours);
      onNotify(t.maintenance.toasts.tgBackupSaved);
    } catch (err) {
      onNotify(
        err instanceof ApiError ? err.message : t.maintenance.toasts.tgBackupSaveFailed,
        'danger',
      );
    } finally {
      setSavingTg(false);
    }
  }

  async function handleRunTelegramBackup() {
    setRunningTg(true);
    try {
      const res = await api.runTelegramBackup();
      await loadTelegramBackup();
      if (res.ok) {
        onNotify(t.maintenance.toasts.tgBackupSent(formatBytes(res.file_size_bytes, lang)));
      } else {
        onNotify(t.maintenance.toasts.tgBackupRunFailed(res.error || res.status), 'danger');
      }
    } catch (err) {
      onNotify(
        err instanceof ApiError
          ? err.message
          : t.maintenance.toasts.tgBackupRunFailed('request error'),
        'danger',
      );
    } finally {
      setRunningTg(false);
    }
  }

  return (
    <div className="space-y-5">
      <div>
        <h2 className="text-lg font-semibold text-white">{t.maintenance.title}</h2>
        <p className="text-xs text-slate-400">{t.maintenance.subtitle}</p>
      </div>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        {/* Janitor Cleanup */}
        <Card className="flex flex-col justify-between p-5">
          <div>
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <HardDrive className="h-4 w-4 text-[#F472B6]" />
                <h3 className="text-sm font-semibold text-white">
                  {t.maintenance.janitorTitle}
                </h3>
              </div>
              <Badge tone="pink">
                {status ? formatBytes(status.tg_cache_bytes, lang) : '—'}
              </Badge>
            </div>
            <p className="mt-2 text-xs text-slate-400">
              {t.maintenance.janitorDescBefore}{' '}
              <code className="font-mono text-slate-300">tg-api</code>{' '}
              {t.maintenance.janitorDescAfter}
            </p>

            {cleanupResult && (
              <div className="mt-3 rounded-lg border border-[#34D399]/30 bg-[#34D399]/10 p-3 text-xs space-y-1">
                <div className="font-semibold text-[#34D399]">
                  {t.maintenance.cleanupComplete}
                </div>
                <div className="flex justify-between text-slate-300">
                  <span>{t.maintenance.removedFiles}</span>
                  <span className="font-mono tabular-nums">{cleanupResult.removed_files}</span>
                </div>
                <div className="flex justify-between text-slate-300">
                  <span>{t.maintenance.spaceFreed}</span>
                  <span className="font-mono tabular-nums">
                    {formatBytes(cleanupResult.freed_bytes, lang)}
                  </span>
                </div>
                <div className="flex justify-between text-slate-300">
                  <span>{t.maintenance.remainingCache}</span>
                  <span className="font-mono tabular-nums">
                    {formatBytes(cleanupResult.remaining_bytes, lang)}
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
                  {t.maintenance.runningJanitor}
                </>
              ) : (
                <>
                  <Trash2 className="h-4 w-4" />
                  {t.maintenance.runCleanup}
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
                <h3 className="text-sm font-semibold text-white">
                  {t.maintenance.backupTitle}
                </h3>
              </div>
              <Badge tone="sky">VACUUM INTO</Badge>
            </div>
            <p className="mt-2 text-xs text-slate-400">{t.maintenance.backupDesc}</p>
          </div>

          <div className="mt-4 space-y-2 border-t border-[#22283A] pt-3">
            <Button className="w-full" disabled={downloading} onClick={handleBackup}>
              {downloading ? (
                <>
                  <RefreshCw className="h-4 w-4 animate-spin" />
                  {t.maintenance.preparingSnapshot}
                </>
              ) : (
                <>
                  <Download className="h-4 w-4 text-[#38BDF8]" />
                  {t.maintenance.downloadBackup}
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
                <h3 className="text-sm font-semibold text-white">
                  {t.maintenance.metricsTitle}
                </h3>
              </div>
              <Badge tone="success">/metrics</Badge>
            </div>
            <p className="mt-2 text-xs text-slate-400">{t.maintenance.metricsDesc}</p>
          </div>

          <div className="mt-4 border-t border-[#22283A] pt-3">
            <a
              href="/metrics"
              target="_blank"
              rel="noreferrer"
              className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg border border-[#22283A] bg-[#181D2B] px-3.5 py-2 text-sm text-slate-200 transition-colors hover:border-[#34405E] hover:bg-[#1E2436]"
            >
              <ExternalLink className="h-4 w-4 text-[#34D399]" />
              {t.maintenance.openMetrics}
            </a>
          </div>
        </Card>
      </div>

      {/* Auto-Backup to Telegram */}
      <Card className="p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Send className="h-4 w-4 text-[#F59E0B]" />
            <h3 className="text-sm font-semibold text-white">{t.maintenance.tgBackup.title}</h3>
          </div>
          <Badge tone={tgEnabled ? 'success' : 'neutral'}>
            {tgEnabled ? t.maintenance.tgBackup.badgeEnabled : t.maintenance.tgBackup.badgeDisabled}
          </Badge>
        </div>
        <p className="mt-1.5 text-xs text-slate-400">{t.maintenance.tgBackup.subtitle}</p>

        <form onSubmit={handleSaveTelegramBackup} className="mt-4 space-y-4">
          <label className="inline-flex items-center gap-2 text-xs font-medium text-slate-200 cursor-pointer">
            <input
              type="checkbox"
              checked={tgEnabled}
              onChange={(e) => setTgEnabled(e.target.checked)}
              className="accent-[#34D399]"
            />
            {t.maintenance.tgBackup.enabledLabel}
          </label>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Field label={t.maintenance.tgBackup.botLabel}>
              <Select
                value={tgBotId}
                onChange={(e) => setTgBotId(e.target.value)}
              >
                <option value="">{t.maintenance.tgBackup.selectBotPlaceholder}</option>
                {bots.map((b) => (
                  <option key={b.id} value={b.id}>
                    #{b.id} {b.name} {b.username ? `(@${b.username})` : ''}
                  </option>
                ))}
              </Select>
            </Field>

            <Field
              label={t.maintenance.tgBackup.chatIdLabel}
              hint={t.maintenance.tgBackup.chatIdHint}
            >
              <Input
                value={tgChatId}
                onChange={(e) => setTgChatId(e.target.value)}
                placeholder="-1001234567890"
              />
            </Field>

            <Field
              label={t.maintenance.tgBackup.threadIdLabel}
              hint={t.maintenance.tgBackup.threadIdHint}
            >
              <Input
                value={tgThreadId}
                onChange={(e) => setTgThreadId(e.target.value)}
                placeholder="42"
              />
            </Field>

            <Field
              label={t.maintenance.tgBackup.intervalLabel}
              hint={t.maintenance.tgBackup.intervalHint}
            >
              <Input
                type="number"
                min={1}
                value={tgIntervalHours}
                onChange={(e) => setTgIntervalHours(Number(e.target.value) || 1)}
              />
            </Field>
          </div>

          <div className="rounded-lg border border-[#22283A] bg-[#0B0D14]/70 px-3.5 py-2.5 text-xs text-slate-400">
            {t.maintenance.tgBackup.hint}
          </div>

          {tgConfig && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[#22283A] bg-[#0B0D14] px-3.5 py-2.5 text-xs">
              <div className="flex flex-wrap items-center gap-2 text-slate-300">
                <span className="text-slate-500">{t.maintenance.tgBackup.lastRunLabel}</span>
                <span className="font-mono">
                  {tgConfig.last_run_at
                    ? formatTimestamp(tgConfig.last_run_at, lang)
                    : t.maintenance.tgBackup.neverRun}
                </span>
                {tgConfig.last_status && (
                  <Badge tone={tgConfig.last_status === 'ok' ? 'success' : 'danger'}>
                    {tgConfig.last_status === 'ok'
                      ? t.maintenance.tgBackup.statusOk
                      : t.maintenance.tgBackup.statusError}
                  </Badge>
                )}
              </div>
              {tgConfig.last_error && (
                <div className="w-full font-mono text-[11px] text-[#FB7185] break-all">
                  {tgConfig.last_error}
                </div>
              )}
            </div>
          )}

          <div className="flex flex-wrap items-center gap-2 border-t border-[#22283A] pt-3">
            <Button type="submit" variant="primary" disabled={savingTg}>
              {savingTg ? (
                <>
                  <RefreshCw className="h-4 w-4 animate-spin" />
                  {t.maintenance.tgBackup.savingButton}
                </>
              ) : (
                t.maintenance.tgBackup.saveButton
              )}
            </Button>

            <Button
              type="button"
              disabled={runningTg || !tgBotId || !tgChatId.trim()}
              onClick={handleRunTelegramBackup}
            >
              {runningTg ? (
                <>
                  <RefreshCw className="h-4 w-4 animate-spin" />
                  {t.maintenance.tgBackup.runningNowButton}
                </>
              ) : (
                <>
                  <Send className="h-4 w-4 text-[#F59E0B]" />
                  {t.maintenance.tgBackup.runNowButton}
                </>
              )}
            </Button>
          </div>
        </form>
      </Card>

      {/* Telegram Docs Reference */}
      <Card className="p-5">
        <div className="mb-3 flex items-center gap-2">
          <BookOpen className="h-4 w-4 text-[#F59E0B]" />
          <h3 className="text-sm font-semibold text-white">{t.maintenance.docsTitle}</h3>
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {t.dashboard.docLinks.map((doc) => (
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
