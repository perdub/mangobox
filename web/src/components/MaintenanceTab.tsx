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
        <h2 className="text-lg font-semibold text-on-surface">{t.maintenance.title}</h2>
        <p className="text-xs text-on-surface-variant">{t.maintenance.subtitle}</p>
      </div>

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        {/* Janitor Cleanup */}
        <Card className="flex flex-col justify-between p-5">
          <div>
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <HardDrive className="h-4 w-4 text-primary" />
                <h3 className="text-sm font-semibold text-on-surface">
                  {t.maintenance.janitorTitle}
                </h3>
              </div>
              <Badge tone="primary">
                {status ? formatBytes(status.tg_cache_bytes, lang) : '-'}
              </Badge>
            </div>
            <p className="mt-2 text-xs text-on-surface-variant">
              {t.maintenance.janitorDescBefore}{' '}
              <code className="font-mono text-on-surface">tg-api</code>{' '}
              {t.maintenance.janitorDescAfter}
            </p>

            {cleanupResult && (
              <div className="mt-3 rounded-none border border-on-success-container/25 bg-success-container p-3 text-xs space-y-1">
                <div className="font-semibold text-on-success-container">
                  {t.maintenance.cleanupComplete}
                </div>
                <div className="flex justify-between text-on-surface">
                  <span>{t.maintenance.removedFiles}</span>
                  <span className="font-mono tabular-nums">{cleanupResult.removed_files}</span>
                </div>
                <div className="flex justify-between text-on-surface">
                  <span>{t.maintenance.spaceFreed}</span>
                  <span className="font-mono tabular-nums">
                    {formatBytes(cleanupResult.freed_bytes, lang)}
                  </span>
                </div>
                <div className="flex justify-between text-on-surface">
                  <span>{t.maintenance.remainingCache}</span>
                  <span className="font-mono tabular-nums">
                    {formatBytes(cleanupResult.remaining_bytes, lang)}
                  </span>
                </div>
              </div>
            )}
          </div>

          <div className="mt-4 pt-3 border-t border-outline-variant/70">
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
                <Database className="h-4 w-4 text-primary" />
                <h3 className="text-sm font-semibold text-on-surface">
                  {t.maintenance.backupTitle}
                </h3>
              </div>
              <Badge tone="primary">VACUUM INTO</Badge>
            </div>
            <p className="mt-2 text-xs text-on-surface-variant">{t.maintenance.backupDesc}</p>
          </div>

          <div className="mt-4 space-y-2 border-t border-outline-variant/70 pt-3">
            <Button className="w-full" disabled={downloading} onClick={handleBackup}>
              {downloading ? (
                <>
                  <RefreshCw className="h-4 w-4 animate-spin" />
                  {t.maintenance.preparingSnapshot}
                </>
              ) : (
                <>
                  <Download className="h-4 w-4 text-primary" />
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
                <BarChart3 className="h-4 w-4 text-on-success-container" />
                <h3 className="text-sm font-semibold text-on-surface">
                  {t.maintenance.metricsTitle}
                </h3>
              </div>
              <Badge tone="success">/metrics</Badge>
            </div>
            <p className="mt-2 text-xs text-on-surface-variant">{t.maintenance.metricsDesc}</p>
          </div>

          <div className="mt-4 border-t border-outline-variant/70 pt-3">
            <a
              href="/metrics"
              target="_blank"
              rel="noreferrer"
              className="inline-flex w-full items-center justify-center gap-1.5 rounded-none border border-outline-variant/70 bg-surface-container px-3.5 py-2 text-sm text-on-surface transition-colors hover:border-primary hover:bg-[#1E2436]"
            >
              <ExternalLink className="h-4 w-4 text-on-success-container" />
              {t.maintenance.openMetrics}
            </a>
          </div>
        </Card>
      </div>

      {/* Auto-Backup to Telegram */}
      <Card className="p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Send className="h-4 w-4 text-on-warning-container" />
            <h3 className="text-sm font-semibold text-on-surface">{t.maintenance.tgBackup.title}</h3>
          </div>
          <Badge tone={tgEnabled ? 'success' : 'neutral'}>
            {tgEnabled ? t.maintenance.tgBackup.badgeEnabled : t.maintenance.tgBackup.badgeDisabled}
          </Badge>
        </div>
        <p className="mt-1.5 text-xs text-on-surface-variant">{t.maintenance.tgBackup.subtitle}</p>

        <form onSubmit={handleSaveTelegramBackup} className="mt-4 space-y-4">
          <label className="inline-flex items-center gap-2 text-xs font-medium text-on-surface cursor-pointer">
            <input
              type="checkbox"
              checked={tgEnabled}
              onChange={(e) => setTgEnabled(e.target.checked)}
              className="accent-primary"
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

          <div className="rounded-none border border-outline-variant/70 bg-surface-container px-3.5 py-2.5 text-xs text-on-surface-variant">
            {t.maintenance.tgBackup.hint}
          </div>

          {tgConfig && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-none border border-outline-variant/70 bg-surface-container px-3.5 py-2.5 text-xs">
              <div className="flex flex-wrap items-center gap-2 text-on-surface">
                <span className="text-on-surface-variant">{t.maintenance.tgBackup.lastRunLabel}</span>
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
                <div className="w-full font-mono text-[11px] text-on-error-container break-all">
                  {tgConfig.last_error}
                </div>
              )}
            </div>
          )}

          <div className="flex flex-wrap items-center gap-2 border-t border-outline-variant/70 pt-3">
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
                  <Send className="h-4 w-4 text-on-warning-container" />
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
          <BookOpen className="h-4 w-4 text-on-warning-container" />
          <h3 className="text-sm font-semibold text-on-surface">{t.maintenance.docsTitle}</h3>
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {t.dashboard.docLinks.map((doc) => (
            <a
              key={doc.url}
              href={doc.url}
              target="_blank"
              rel="noreferrer"
              className="flex items-center justify-between gap-3 rounded-none border border-outline-variant/70 bg-surface-container px-3.5 py-2.5 text-xs transition-colors hover:border-primary hover:bg-surface-high"
            >
              <div className="min-w-0">
                <div className="font-medium text-on-surface">{doc.title}</div>
                <div className="truncate font-mono text-[11px] text-on-surface-variant">{doc.url}</div>
              </div>
              <ExternalLink className="h-3.5 w-3.5 shrink-0 text-on-surface-variant" />
            </a>
          ))}
        </div>
      </Card>
    </div>
  );
}
