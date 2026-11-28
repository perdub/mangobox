import { useEffect, useState } from 'react';
import {
  Activity,
  CheckCircle2,
  Cpu,
  ExternalLink,
  HardDrive,
  Radio,
  Server,
  XCircle,
} from 'lucide-react';
import type { StreamMode } from '../App';
import { useI18n } from '../i18n';
import type { AdminStatusDto, BotPublicDto, TokenPublicDto } from '../types';
import { formatBytes, formatTimestamp, formatUptime, resolveGatewayBaseUrl } from '../utils/format';
import { Badge, Card, CopyButton } from './ui';

export function DashboardTab({
  status,
  streamMode,
  reqPerSec,
  bots,
  tokens,
}: {
  status: AdminStatusDto | null;
  streamMode: StreamMode;
  reqPerSec: number;
  bots: BotPublicDto[];
  tokens: TokenPublicDto[];
}) {
  const { lang, t } = useI18n();
  const baseUrl = resolveGatewayBaseUrl(status?.public_base_url);
  const sup = status?.supervisor;

  // Smooth local second counter aligned to latest status payload so uptime ticks steadily
  const [liveUptime, setLiveUptime] = useState<number>(status?.uptime_secs ?? 0);
  useEffect(() => {
    if (status) {
      setLiveUptime(status.uptime_secs);
    }
  }, [status?.uptime_secs]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      setLiveUptime((prev) => (status ? prev + 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [Boolean(status)]);

  const totalReqs = status?.requests_total ?? 0;
  const allowedReqs = status?.requests_allowed ?? 0;
  const deniedReqs = status?.requests_denied ?? 0;
  const limitedReqs = status?.requests_rate_limited ?? 0;

  const allowedPct = totalReqs > 0 ? (allowedReqs / totalReqs) * 100 : 100;
  const deniedPct = totalReqs > 0 ? (deniedReqs / totalReqs) * 100 : 0;
  const limitedPct = totalReqs > 0 ? (limitedReqs / totalReqs) * 100 : 0;

  const streamLabel =
    streamMode === 'sse'
      ? t.dashboard.liveSse
      : streamMode === 'polling'
        ? t.dashboard.livePolling
        : t.dashboard.liveReconnecting;

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-on-surface">
            {t.dashboard.title}
          </h1>
          <p className="mt-1 text-sm text-on-surface-variant">{t.dashboard.subtitle}</p>
        </div>
        <Badge tone={streamMode === 'sse' ? 'success' : streamMode === 'polling' ? 'primary' : 'warning'}>
          <Radio className="h-3.5 w-3.5" />
          <span>{streamLabel}</span>
        </Badge>
      </div>

      {/* Primary Focal Panel: Live Telemetry & Throughput */}
      <Card className="p-6">
        <div className="flex flex-wrap items-center justify-between gap-2 pb-5 border-b border-outline-variant/60">
          <div className="flex items-center gap-2 text-sm font-semibold text-on-surface">
            <Activity className="h-4 w-4 text-primary" />
            <span>{t.dashboard.liveTelemetry}</span>
          </div>
          <span className="font-mono text-xs font-medium text-primary tabular-nums">
            {t.dashboard.reqPerSec(reqPerSec.toFixed(1))}
          </span>
        </div>

        <div className="grid gap-6 pt-5 sm:grid-cols-2 lg:grid-cols-4">
          <div className="space-y-1">
            <div className="text-xs font-medium text-on-surface-variant">{t.dashboard.uptime}</div>
            <div className="text-3xl font-semibold tracking-tight text-on-surface tabular-nums">
              {status ? formatUptime(liveUptime, lang) : '-'}
            </div>
            <div className="text-xs text-on-surface-variant">
              {bots.length} {t.dashboard.botsCount(bots.length)} / {tokens.length}{' '}
              {t.dashboard.tokensCount(tokens.length)}
            </div>
          </div>

          <div className="space-y-1">
            <div className="text-xs font-medium text-on-surface-variant">
              {t.dashboard.apiRequests}
            </div>
            <div className="text-3xl font-semibold tracking-tight text-on-surface tabular-nums">
              {totalReqs.toLocaleString()}
            </div>
            <div className="flex flex-wrap gap-2 text-xs text-on-surface-variant">
              <span className="text-on-success-container font-medium">
                {t.dashboard.reqOk(allowedReqs.toLocaleString())}
              </span>
              <span>/</span>
              <span className={deniedReqs > 0 ? 'text-on-error-container font-medium' : ''}>
                {t.dashboard.reqDenied(deniedReqs.toLocaleString())}
              </span>
              <span>/</span>
              <span>{t.dashboard.reqLimited(limitedReqs.toLocaleString())}</span>
            </div>
          </div>

          <div className="space-y-1">
            <div className="text-xs font-medium text-on-surface-variant">
              {t.dashboard.updatesPipeline}
            </div>
            <div className="text-3xl font-semibold tracking-tight text-on-surface tabular-nums">
              {(status?.updates_received ?? 0).toLocaleString()}
            </div>
            <div className="text-xs text-on-surface-variant">
              {t.dashboard.dispatchedToTokens}:{' '}
              <span className="font-medium text-on-surface tabular-nums">
                {(status?.updates_dispatched ?? 0).toLocaleString()}
              </span>
            </div>
          </div>

          <div className="space-y-1">
            <div className="flex items-center gap-1.5 text-xs font-medium text-on-surface-variant">
              <HardDrive className="h-3.5 w-3.5" />
              <span>{t.dashboard.diskCache}</span>
            </div>
            <div className="text-3xl font-semibold tracking-tight text-on-surface tabular-nums">
              {status ? formatBytes(status.tg_cache_bytes, lang) : '-'}
            </div>
            <div className="text-xs text-on-surface-variant">{t.dashboard.janitorManaged}</div>
          </div>
        </div>

        {/* Traffic Proportion Bar */}
        <div className="mt-6 space-y-1.5">
          <div className="flex items-center justify-between text-[11px] font-medium text-on-surface-variant">
            <span>{t.dashboard.totalTraffic}</span>
            <span className="tabular-nums">
              {totalReqs > 0 ? `${allowedPct.toFixed(1)}% OK` : '0 req'}
            </span>
          </div>
          <div className="flex h-2 w-full overflow-hidden rounded-none bg-surface-container">
            <div
              className="bg-primary transition-all duration-300"
              style={{ width: `${Math.max(0, Math.min(100, allowedPct))}%` }}
            />
            <div
              className="bg-error transition-all duration-300"
              style={{ width: `${Math.max(0, Math.min(100, deniedPct))}%` }}
            />
            <div
              className="bg-on-warning-container transition-all duration-300"
              style={{ width: `${Math.max(0, Math.min(100, limitedPct))}%` }}
            />
          </div>
        </div>
      </Card>

      {/* Secondary Asymmetric Section: Endpoint + Supervisor */}
      <div className="grid gap-5 lg:grid-cols-12">
        <Card className="p-5 lg:col-span-7">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-sm font-semibold text-on-surface">
              <Server className="h-4 w-4 text-primary" />
              <span>{t.dashboard.endpointTitle}</span>
            </div>
            <Badge tone="primary">{t.dashboard.botApiCompatible}</Badge>
          </div>
          <p className="mt-2 text-xs text-on-surface-variant">
            {t.dashboard.endpointDescBefore}
            <span className="font-mono text-on-surface">aiogram, python-telegram-bot, grammY, Telegraf</span>
            {t.dashboard.endpointDescAfter}
          </p>

          <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-none border border-outline-variant bg-surface-container px-3.5 py-2.5">
            <code className="text-xs font-mono text-on-surface break-all">{baseUrl}</code>
            <CopyButton value={baseUrl} />
          </div>

          <div className="mt-4 grid gap-3 sm:grid-cols-2 text-xs">
            <div className="rounded-none border border-outline-variant/60 bg-surface-container/60 p-3">
              <div className="text-on-surface-variant font-medium">{t.dashboard.botApiPath}</div>
              <code className="mt-1 block font-mono text-on-surface break-all">
                {baseUrl}/bot{'<VTOKEN>'}/getMe
              </code>
            </div>
            <div className="rounded-none border border-outline-variant/60 bg-surface-container/60 p-3">
              <div className="text-on-surface-variant font-medium">
                {t.dashboard.fileDownloadPath}
              </div>
              <code className="mt-1 block font-mono text-on-surface break-all">
                {baseUrl}/file/bot{'<VTOKEN>'}/{'<file_path>'}
              </code>
            </div>
          </div>
        </Card>

        <Card className="p-5 lg:col-span-5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-sm font-semibold text-on-surface">
              <Cpu className="h-4 w-4 text-primary" />
              <span>{t.dashboard.supervisorTitle}</span>
            </div>
            {!sup?.enabled ? (
              <Badge tone="neutral">{t.dashboard.supervisorDisabled}</Badge>
            ) : sup.running ? (
              <Badge tone="success">
                <CheckCircle2 className="h-3.5 w-3.5" />
                <span>{t.dashboard.supervisorRunning}</span>
              </Badge>
            ) : (
              <Badge tone="danger">
                <XCircle className="h-3.5 w-3.5" />
                <span>{t.dashboard.supervisorStopped}</span>
              </Badge>
            )}
          </div>

          <div className="mt-4 grid grid-cols-3 gap-2.5 text-xs">
            <div className="rounded-none border border-outline-variant/60 bg-surface-container p-3">
              <div className="text-on-surface-variant">{t.dashboard.pid}</div>
              <div className="mt-1 font-mono text-sm font-semibold text-on-surface">
                {sup?.pid ?? '-'}
              </div>
            </div>
            <div className="rounded-none border border-outline-variant/60 bg-surface-container p-3">
              <div className="text-on-surface-variant">{t.dashboard.restarts}</div>
              <div className="mt-1 font-mono text-sm font-semibold text-on-surface">
                {sup?.restarts ?? 0}
              </div>
            </div>
            <div className="rounded-none border border-outline-variant/60 bg-surface-container p-3">
              <div className="text-on-surface-variant">{t.dashboard.startedAt}</div>
              <div className="mt-1 font-mono text-xs font-medium text-on-surface truncate">
                {formatTimestamp(sup?.started_at, lang)}
              </div>
            </div>
          </div>

          {sup?.last_error && (
            <div className="mt-3 rounded-none border border-on-error-container/25 bg-error-container px-3 py-2 text-xs text-on-error-container">
              {sup.last_error}
            </div>
          )}
        </Card>
      </div>

      {/* Reference Documentation Links */}
      <Card className="p-5">
        <div className="flex flex-wrap items-center justify-between gap-2 mb-3">
          <h2 className="text-sm font-semibold text-on-surface">{t.dashboard.docsTitle}</h2>
          <span className="text-xs text-on-surface-variant">{t.dashboard.externalReferences}</span>
        </div>
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          {t.dashboard.docLinks.map((item) => (
            <a
              key={item.url}
              href={item.url}
              target="_blank"
              rel="noreferrer"
              className="group rounded-none border border-outline-variant/70 bg-surface-container/60 p-3.5 transition duration-150 hover:border-primary hover:bg-surface-high"
            >
              <div className="flex items-center justify-between gap-2 text-xs font-semibold text-on-surface group-hover:text-primary">
                <span>{item.title}</span>
                <ExternalLink className="h-3.5 w-3.5 shrink-0 text-on-surface-variant group-hover:text-primary" />
              </div>
              <p className="mt-1.5 text-[11px] leading-relaxed text-on-surface-variant">
                {item.desc}
              </p>
            </a>
          ))}
        </div>
      </Card>
    </div>
  );
}
