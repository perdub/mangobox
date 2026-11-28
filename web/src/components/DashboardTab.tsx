import {
  Activity,
  Bot,
  Cpu,
  ExternalLink,
  HardDrive,
  KeyRound,
  RefreshCw,
  Server,
  ShieldAlert,
  Zap,
} from 'lucide-react';
import type { AdminStatusDto } from '../types';
import { formatBytes, formatTimestamp, formatUptime, resolveGatewayBaseUrl } from '../utils/format';
import { Badge, Button, Card, CopyButton } from './ui';

export const TELEGRAM_DOC_LINKS = [
  {
    title: 'Telegram Apps & API ID',
    desc: 'Register an application to obtain api_id and api_hash for local Bot API server.',
    url: 'https://my.telegram.org/apps',
  },
  {
    title: 'Obtaining api_id Guide',
    desc: 'Official step-by-step guide for generating Telegram MTProto credentials.',
    url: 'https://core.telegram.org/api/obtaining_api_id',
  },
  {
    title: 'Telegram Bot API Reference',
    desc: 'Complete specification of Bot API methods, updates, webhooks, and types.',
    url: 'https://core.telegram.org/bots/api',
  },
  {
    title: 'Using a Local Bot API Server',
    desc: 'Details on 2 GB file uploads/downloads, logOut from cloud, and local webhooks.',
    url: 'https://core.telegram.org/bots/api#using-a-local-bot-api-server',
  },
];

export function DashboardTab({
  status,
  loading,
  onRefresh,
}: {
  status: AdminStatusDto | null;
  loading: boolean;
  onRefresh: () => void;
}) {
  const baseUrl = resolveGatewayBaseUrl(status?.public_base_url);
  const sup = status?.supervisor;

  const totalReq = status?.requests_total ?? 0;
  const allowedPct = totalReq > 0 ? ((status?.requests_allowed ?? 0) / totalReq) * 100 : 0;
  const deniedPct = totalReq > 0 ? ((status?.requests_denied ?? 0) / totalReq) * 100 : 0;
  const limitedPct = totalReq > 0 ? ((status?.requests_rate_limited ?? 0) / totalReq) * 100 : 0;

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-white">Gateway Overview</h2>
          <p className="text-xs text-slate-400">
            Real-time process health, API traffic counters, and upstream cache usage
          </p>
        </div>
        <Button onClick={onRefresh} disabled={loading} size="sm">
          <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
          Refresh
        </Button>
      </div>

      {/* Top KPI Grid */}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <Card className="p-4">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-slate-400">Gateway Uptime</span>
            <Activity className="h-4 w-4 text-[#34D399]" />
          </div>
          <div className="mt-2 font-mono text-2xl font-semibold text-white tabular-nums">
            {status ? formatUptime(status.uptime_secs) : '—'}
          </div>
          <div className="mt-2 flex items-center gap-2 text-xs text-slate-400">
            <span className="inline-flex items-center gap-1">
              <Bot className="h-3.5 w-3.5 text-[#38BDF8]" />
              <strong className="text-slate-200 tabular-nums">{status?.bots_count ?? 0}</strong> bots
            </span>
            <span className="text-slate-600">•</span>
            <span className="inline-flex items-center gap-1">
              <KeyRound className="h-3.5 w-3.5 text-[#F472B6]" />
              <strong className="text-slate-200 tabular-nums">{status?.tokens_count ?? 0}</strong> tokens
            </span>
          </div>
        </Card>

        <Card className="p-4">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-slate-400">API Requests</span>
            <Zap className="h-4 w-4 text-[#F59E0B]" />
          </div>
          <div className="mt-2 font-mono text-2xl font-semibold text-white tabular-nums">
            {(status?.requests_total ?? 0).toLocaleString()}
          </div>
          <div className="mt-2 flex flex-wrap items-center gap-2 text-[11px] tabular-nums">
            <span className="text-[#34D399]">{(status?.requests_allowed ?? 0).toLocaleString()} ok</span>
            <span className="text-[#FB7185]">{(status?.requests_denied ?? 0).toLocaleString()} denied</span>
            <span className="text-[#F59E0B]">
              {(status?.requests_rate_limited ?? 0).toLocaleString()} limited
            </span>
          </div>
          <div className="mt-2.5 flex h-1.5 w-full overflow-hidden rounded-full bg-[#0B0D14]">
            <div className="bg-[#34D399]" style={{ width: `${allowedPct}%` }} />
            <div className="bg-[#FB7185]" style={{ width: `${deniedPct}%` }} />
            <div className="bg-[#F59E0B]" style={{ width: `${limitedPct}%` }} />
          </div>
        </Card>

        <Card className="p-4">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-slate-400">Updates Pipeline</span>
            <Server className="h-4 w-4 text-[#38BDF8]" />
          </div>
          <div className="mt-2 font-mono text-2xl font-semibold text-white tabular-nums">
            {(status?.updates_received ?? 0).toLocaleString()}
          </div>
          <div className="mt-2 flex items-center justify-between text-xs text-slate-400 tabular-nums">
            <span>Dispatched to tokens</span>
            <span className="font-mono font-medium text-[#38BDF8]">
              {(status?.updates_dispatched ?? 0).toLocaleString()}
            </span>
          </div>
        </Card>

        <Card className="p-4">
          <div className="flex items-center justify-between">
            <span className="text-xs font-medium text-slate-400">tg-api Disk Cache</span>
            <HardDrive className="h-4 w-4 text-[#F472B6]" />
          </div>
          <div className="mt-2 font-mono text-2xl font-semibold text-white tabular-nums">
            {status ? formatBytes(status.tg_cache_bytes) : '—'}
          </div>
          <div className="mt-2 text-[11px] text-slate-400">
            Managed by Janitor cleanup policy
          </div>
        </Card>
      </div>

      {/* Supervisor Health + Endpoint Info */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <Card className="p-5">
          <div className="flex items-center justify-between border-b border-[#22283A] pb-3">
            <div className="flex items-center gap-2">
              <Cpu className="h-4 w-4 text-[#38BDF8]" />
              <h3 className="text-sm font-semibold text-white">
                Local Bot API Supervisor
              </h3>
            </div>
            {sup ? (
              !sup.enabled ? (
                <Badge tone="neutral">Disabled (External / Cloud)</Badge>
              ) : sup.running ? (
                <Badge tone="success">Running</Badge>
              ) : (
                <Badge tone="danger">Stopped</Badge>
              )
            ) : (
              <Badge tone="neutral">Loading</Badge>
            )}
          </div>

          <div className="mt-4 grid grid-cols-2 gap-3 text-xs sm:grid-cols-3">
            <div className="rounded-lg border border-[#22283A] bg-[#0B0D14] p-3">
              <div className="text-slate-500">PID</div>
              <div className="mt-1 font-mono text-sm font-semibold text-slate-100 tabular-nums">
                {sup?.pid ?? '—'}
              </div>
            </div>
            <div className="rounded-lg border border-[#22283A] bg-[#0B0D14] p-3">
              <div className="text-slate-500">Restarts</div>
              <div className="mt-1 font-mono text-sm font-semibold text-slate-100 tabular-nums">
                {sup?.restarts ?? 0}
              </div>
            </div>
            <div className="col-span-2 rounded-lg border border-[#22283A] bg-[#0B0D14] p-3 sm:col-span-1">
              <div className="text-slate-500">Started At</div>
              <div className="mt-1 font-mono text-xs text-slate-200">
                {formatTimestamp(sup?.started_at)}
              </div>
            </div>
          </div>

          {sup?.last_error && (
            <div className="mt-3 flex items-start gap-2 rounded-lg border border-[#FB7185]/35 bg-[#FB7185]/10 px-3 py-2 text-xs text-[#FB7185]">
              <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0" />
              <div className="break-all font-mono">{sup.last_error}</div>
            </div>
          )}
        </Card>

        <Card className="p-5">
          <div className="flex items-center justify-between border-b border-[#22283A] pb-3">
            <h3 className="text-sm font-semibold text-white">Gateway Base Endpoint</h3>
            <Badge tone="sky">Bot API Compatible</Badge>
          </div>
          <p className="mt-3 text-xs text-slate-400">
            Point any Telegram Bot SDK (<span className="text-slate-200">aiogram</span>,{' '}
            <span className="text-slate-200">python-telegram-bot</span>,{' '}
            <span className="text-slate-200">grammY</span>) to this base URL using a Virtual Token:
          </p>
          <div className="mt-3 flex items-center justify-between gap-2 rounded-lg border border-[#22283A] bg-[#0B0D14] px-3 py-2">
            <code className="truncate font-mono text-xs text-[#38BDF8]">{baseUrl}</code>
            <CopyButton value={baseUrl} />
          </div>
          <div className="mt-3 grid grid-cols-2 gap-2 text-[11px] text-slate-400">
            <div className="rounded-lg border border-[#22283A] bg-[#0B0D14]/60 px-2.5 py-2">
              <div className="text-slate-500">Bot API Path</div>
              <code className="font-mono text-slate-200">/bot&lt;VIRTUAL_TOKEN&gt;/&lt;method&gt;</code>
            </div>
            <div className="rounded-lg border border-[#22283A] bg-[#0B0D14]/60 px-2.5 py-2">
              <div className="text-slate-500">File Download Path</div>
              <code className="font-mono text-slate-200">/file/bot&lt;VIRTUAL_TOKEN&gt;/...</code>
            </div>
          </div>
        </Card>
      </div>

      {/* Official Telegram Docs Quick Links */}
      <Card className="p-5">
        <div className="mb-3 flex items-center justify-between">
          <h3 className="text-sm font-semibold text-white">Official Telegram Documentation</h3>
          <span className="text-[11px] text-slate-500">External references</span>
        </div>
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          {TELEGRAM_DOC_LINKS.map((link) => (
            <a
              key={link.url}
              href={link.url}
              target="_blank"
              rel="noreferrer"
              className="group flex items-start justify-between gap-3 rounded-lg border border-[#22283A] bg-[#0B0D14] p-3.5 transition-colors hover:border-[#38BDF8]/50 hover:bg-[#181D2B]"
            >
              <div>
                <div className="text-xs font-semibold text-slate-200 group-hover:text-[#38BDF8]">
                  {link.title}
                </div>
                <div className="mt-1 text-[11px] text-slate-400">{link.desc}</div>
                <div className="mt-1.5 font-mono text-[10px] text-slate-500 truncate max-w-xs sm:max-w-sm">
                  {link.url}
                </div>
              </div>
              <ExternalLink className="h-4 w-4 shrink-0 text-slate-500 group-hover:text-[#38BDF8]" />
            </a>
          ))}
        </div>
      </Card>
    </div>
  );
}
