import { useCallback, useEffect, useState, type FormEvent } from 'react';
import {
  Activity,
  BellRing,
  Bot,
  CheckCircle2,
  Download,
  Globe,
  KeyRound,
  Send,
  ShieldAlert,
  ShieldCheck,
  XCircle,
} from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import type {
  BotPublicDto,
  DailyReportSummaryDto,
  ObservedHostRow,
  TelegramSecurityConfigDto,
} from '../types';
import { formatBytes, formatTimestamp } from '../utils/format';
import { Badge, Button, Card, Field, Input, Select } from './ui';

export function SecurityTab({
  bots,
  onNotify,
}: {
  bots: BotPublicDto[];
  onNotify: (msg: string, tone?: 'success' | 'danger') => void;
}) {
  const { lang, t } = useI18n();
  const [roleFilter, setRoleFilter] = useState<string>('');
  const [botFilter, setBotFilter] = useState<string>('');
  const [hosts, setHosts] = useState<ObservedHostRow[]>([]);
  const [summary, setSummary] = useState<DailyReportSummaryDto | null>(null);
  const [loading, setLoading] = useState(true);

  const [secCfg, setSecCfg] = useState<TelegramSecurityConfigDto | null>(null);
  const [alertsEnabled, setAlertsEnabled] = useState(true);
  const [dailyReportEnabled, setDailyReportEnabled] = useState(false);
  const [cfgBotId, setCfgBotId] = useState('');
  const [cfgChatId, setCfgChatId] = useState('');
  const [cfgThreadId, setCfgThreadId] = useState('');
  const [cfgHourUtc, setCfgHourUtc] = useState('0');
  const [savingCfg, setSavingCfg] = useState(false);
  const [downloadingPdf, setDownloadingPdf] = useState(false);
  const [sendingPdf, setSendingPdf] = useState(false);

  const loadData = useCallback(async () => {
    setLoading(true);
    try {
      const [h, s, c] = await Promise.all([
        api.getObservedHosts({
          role: roleFilter || undefined,
          bot_id: botFilter ? Number(botFilter) : undefined,
          limit: 200,
        }),
        api.getSecuritySummary(24),
        api.getSecurityConfig(),
      ]);
      setHosts(h);
      setSummary(s);
      setSecCfg(c);
      setAlertsEnabled(c.alerts_enabled);
      setDailyReportEnabled(c.daily_report_enabled);
      setCfgBotId(c.bot_id ? String(c.bot_id) : '');
      setCfgChatId(c.chat_id !== null ? String(c.chat_id) : '');
      setCfgThreadId(c.message_thread_id !== null ? String(c.message_thread_id) : '');
      setCfgHourUtc(String(c.report_hour_utc ?? 0));
    } catch (err) {
      onNotify(err instanceof Error ? err.message : t.common.loading, 'danger');
    } finally {
      setLoading(false);
    }
  }, [roleFilter, botFilter, onNotify, t.common.loading]);

  useEffect(() => {
    loadData();
  }, [loadData]);

  const handleSaveConfig = async (e: FormEvent) => {
    e.preventDefault();
    const trimmedChat = cfgChatId.trim();
    const parsedChat = trimmedChat === '' ? null : Number(trimmedChat);
    if (parsedChat !== null && !Number.isInteger(parsedChat)) {
      onNotify(t.maintenance.toasts.tgBackupInvalidChatId, 'danger');
      return;
    }
    const trimmedThread = cfgThreadId.trim();
    const parsedThread = trimmedThread === '' ? null : Number(trimmedThread);
    if (parsedThread !== null && !Number.isInteger(parsedThread)) {
      onNotify(t.maintenance.toasts.tgBackupInvalidThreadId, 'danger');
      return;
    }
    const parsedHour = Math.max(0, Math.min(23, Math.floor(Number(cfgHourUtc) || 0)));

    setSavingCfg(true);
    try {
      const updated = await api.saveSecurityConfig({
        alerts_enabled: alertsEnabled,
        daily_report_enabled: dailyReportEnabled,
        bot_id: cfgBotId ? Number(cfgBotId) : null,
        chat_id: parsedChat,
        message_thread_id: parsedThread,
        report_hour_utc: parsedHour,
      });
      setSecCfg(updated);
      onNotify(t.security.configSaved);
    } catch (err) {
      onNotify(err instanceof Error ? err.message : t.security.configSaveFailed, 'danger');
    } finally {
      setSavingCfg(false);
    }
  };

  const handleDownloadPdf = async () => {
    setDownloadingPdf(true);
    try {
      const name = await api.downloadDailyReportPdf(24);
      onNotify(t.security.pdfDownloaded(name));
    } catch (err) {
      onNotify(err instanceof Error ? err.message : t.security.pdfSendFailed, 'danger');
    } finally {
      setDownloadingPdf(false);
    }
  };

  const handleSendPdf = async () => {
    setSendingPdf(true);
    try {
      const res = await api.sendDailyReport();
      await loadData();
      if (res.ok) {
        onNotify(t.security.pdfSentOk(formatBytes(res.pdf_size_bytes, lang)));
      } else {
        onNotify(res.error || t.security.pdfSendFailed, 'danger');
      }
    } catch (err) {
      onNotify(err instanceof Error ? err.message : t.security.pdfSendFailed, 'danger');
    } finally {
      setSendingPdf(false);
    }
  };

  const botName = (id: number | null) => {
    if (!id) return '-';
    return bots.find((b) => b.id === id)?.name ?? `bot#${id}`;
  };

  const roleLabel = (role: string) => {
    if (role === 'api_client') return t.security.roleApiClient;
    if (role === 'update_sender') return t.security.roleUpdateSender;
    if (role === 'webhook_target') return t.security.roleWebhookTarget;
    return role;
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-on-surface">
            {t.security.title}
          </h1>
          <p className="mt-1 text-sm text-on-surface-variant">{t.security.subtitle}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button variant="secondary" onClick={handleDownloadPdf} disabled={downloadingPdf}>
            <Download className="h-4 w-4" />
            <span>{downloadingPdf ? t.security.downloadingPdf : t.security.downloadPdf}</span>
          </Button>
          <Button variant="primary" onClick={handleSendPdf} disabled={sendingPdf}>
            <Send className="h-4 w-4" />
            <span>{sendingPdf ? t.security.sendingPdf : t.security.sendPdfNow}</span>
          </Button>
        </div>
      </div>

      {/* 24h KPI Strip */}
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <Card className="p-4">
          <div className="text-xs font-medium text-on-surface-variant">{t.security.summaryTotal}</div>
          <div className="mt-1 text-2xl font-semibold tabular-nums text-on-surface">
            {(summary?.total_requests ?? 0).toLocaleString()}
          </div>
        </Card>
        <Card className="p-4">
          <div className="text-xs font-medium text-on-surface-variant">{t.security.summaryBlocked}</div>
          <div className="mt-1 text-2xl font-semibold tabular-nums text-on-error-container">
            {((summary?.denied_requests ?? 0) + (summary?.rate_limited_requests ?? 0)).toLocaleString()}
          </div>
        </Card>
        <Card className="p-4">
          <div className="text-xs font-medium text-on-surface-variant">
            {t.security.summaryAutoDisabled}
          </div>
          <div className="mt-1 text-2xl font-semibold tabular-nums text-on-warning-container">
            {(summary?.auto_disabled_tokens ?? 0).toLocaleString()}
          </div>
        </Card>
        <Card className="p-4">
          <div className="text-xs font-medium text-on-surface-variant">{t.security.summaryHosts}</div>
          <div className="mt-1 text-2xl font-semibold tabular-nums text-primary">
            {(summary?.observed_hosts_total ?? hosts.length).toLocaleString()}
          </div>
        </Card>
      </div>

      {/* Telegram Alerts & Daily PDF Report Configuration */}
      <Card className="p-5">
        <div className="flex flex-wrap items-start justify-between gap-2 pb-4 border-b border-outline-variant/60">
          <div>
            <div className="flex items-center gap-2 text-sm font-semibold text-on-surface">
              <BellRing className="h-4 w-4 text-primary" />
              <span>{t.security.configTitle}</span>
            </div>
            <p className="mt-1 text-xs text-on-surface-variant">{t.security.configSubtitle}</p>
          </div>
          {secCfg?.last_report_status === 'ok' ? (
            <Badge tone="success">
              <CheckCircle2 className="h-3.5 w-3.5" />
              <span>{t.security.statusOk}</span>
            </Badge>
          ) : secCfg?.last_report_status === 'error' ? (
            <Badge tone="danger">
              <XCircle className="h-3.5 w-3.5" />
              <span>{t.security.statusError}</span>
            </Badge>
          ) : null}
        </div>

        <form onSubmit={handleSaveConfig} className="mt-4 space-y-4">
          <div className="grid gap-3 sm:grid-cols-2">
            <label className="flex items-center gap-2.5 rounded-none border border-outline-variant/70 bg-surface-container/60 px-3.5 py-2.5 text-xs font-medium text-on-surface">
              <input
                type="checkbox"
                checked={alertsEnabled}
                onChange={(e) => setAlertsEnabled(e.target.checked)}
                className="h-4 w-4 accent-primary"
              />
              <span>{t.security.alertsEnabled}</span>
            </label>
            <label className="flex items-center gap-2.5 rounded-none border border-outline-variant/70 bg-surface-container/60 px-3.5 py-2.5 text-xs font-medium text-on-surface">
              <input
                type="checkbox"
                checked={dailyReportEnabled}
                onChange={(e) => setDailyReportEnabled(e.target.checked)}
                className="h-4 w-4 accent-primary"
              />
              <span>{t.security.dailyReportEnabled}</span>
            </label>
          </div>

          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Field label={t.security.botLabel} htmlFor="sec-bot">
              <Select
                id="sec-bot"
                value={cfgBotId}
                onChange={(e) => setCfgBotId(e.target.value)}
              >
                <option value="">{t.security.inheritBackup}</option>
                {bots.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.name} {b.username ? `(@${b.username})` : ''}
                  </option>
                ))}
              </Select>
            </Field>
            <Field label={t.security.chatIdLabel} htmlFor="sec-chat">
              <Input
                id="sec-chat"
                value={cfgChatId}
                onChange={(e) => setCfgChatId(e.target.value)}
                placeholder="-1001234567890"
                className="font-mono"
              />
            </Field>
            <Field label={t.security.threadIdLabel} htmlFor="sec-thread">
              <Input
                id="sec-thread"
                value={cfgThreadId}
                onChange={(e) => setCfgThreadId(e.target.value)}
                placeholder="Optional"
                className="font-mono"
              />
            </Field>
            <Field label={t.security.reportHourLabel} htmlFor="sec-hour">
              <Input
                id="sec-hour"
                type="number"
                min={0}
                max={23}
                value={cfgHourUtc}
                onChange={(e) => setCfgHourUtc(e.target.value)}
                className="font-mono"
              />
            </Field>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
            <div className="text-xs text-on-surface-variant">
              {t.security.lastReportLabel}{' '}
              <span className="font-mono text-on-surface">
                {secCfg?.last_report_at
                  ? formatTimestamp(secCfg.last_report_at, lang)
                  : t.security.neverReported}
              </span>
              {secCfg?.last_report_error && (
                <span className="ml-2 text-on-error-container">({secCfg.last_report_error})</span>
              )}
            </div>
            <Button type="submit" variant="tonal" disabled={savingCfg}>
              {savingCfg ? t.security.savingConfig : t.security.saveConfig}
            </Button>
          </div>
        </form>
      </Card>

      {/* Observed Hosts, IPs & ASNs */}
      <Card className="p-5">
        <div className="flex flex-wrap items-start justify-between gap-3 pb-4 border-b border-outline-variant/60">
          <div>
            <div className="flex items-center gap-2 text-sm font-semibold text-on-surface">
              <Globe className="h-4 w-4 text-primary" />
              <span>{t.security.hostsTitle}</span>
            </div>
            <p className="mt-1 text-xs text-on-surface-variant">{t.security.hostsSubtitle}</p>
          </div>
          <div className="flex flex-wrap gap-2">
            <Select
              aria-label={t.security.colRole}
              value={roleFilter}
              onChange={(e) => setRoleFilter(e.target.value)}
              className="w-44"
            >
              <option value="">{t.security.allRoles}</option>
              <option value="api_client">{t.security.roleApiClient}</option>
              <option value="update_sender">{t.security.roleUpdateSender}</option>
              <option value="webhook_target">{t.security.roleWebhookTarget}</option>
            </Select>
            <Select
              aria-label={t.audit.filterBotAria}
              value={botFilter}
              onChange={(e) => setBotFilter(e.target.value)}
              className="w-44"
            >
              <option value="">{t.audit.allBots}</option>
              {bots.map((b) => (
                <option key={b.id} value={b.id}>
                  {b.name}
                </option>
              ))}
            </Select>
          </div>
        </div>

        {loading && hosts.length === 0 ? (
          <div className="py-10 text-center text-sm text-on-surface-variant">
            {t.common.loading}
          </div>
        ) : hosts.length === 0 ? (
          <div className="py-10 text-center text-sm text-on-surface-variant">
            {t.security.hostsEmpty}
          </div>
        ) : (
          <div className="mt-4 overflow-x-auto">
            <table className="w-full min-w-[760px] text-left text-xs">
              <thead>
                <tr className="border-b border-outline-variant/70 text-on-surface-variant">
                  <th className="py-2.5 pr-3 font-medium">{t.security.colIpHost}</th>
                  <th className="py-2.5 pr-3 font-medium">{t.security.colAsnCountry}</th>
                  <th className="py-2.5 pr-3 font-medium">{t.security.colRole}</th>
                  <th className="py-2.5 pr-3 font-medium">{t.security.colLastActivity}</th>
                  <th className="py-2.5 text-right font-medium">{t.security.colCount}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-outline-variant/40">
                {hosts.map((h) => (
                  <tr key={h.id} className="hover:bg-surface-container/60">
                    <td className="py-2.5 pr-3">
                      <div className="font-mono font-semibold text-on-surface">{h.ip}</div>
                      {h.hostname && (
                        <div className="text-[11px] text-on-surface-variant truncate max-w-[240px]">
                          {h.hostname}
                        </div>
                      )}
                    </td>
                    <td className="py-2.5 pr-3">
                      <div className="font-mono text-on-surface">
                        {h.asn ? `AS${h.asn}` : '-'}
                        {h.country ? ` (${h.country})` : ''}
                      </div>
                      {h.as_name && (
                        <div className="text-[11px] text-on-surface-variant truncate max-w-[200px]">
                          {h.as_name}
                        </div>
                      )}
                    </td>
                    <td className="py-2.5 pr-3">
                      <Badge
                        tone={
                          h.role === 'update_sender'
                            ? 'primary'
                            : h.role === 'webhook_target'
                              ? 'success'
                              : 'neutral'
                        }
                      >
                        {roleLabel(h.role)}
                      </Badge>
                    </td>
                    <td className="py-2.5 pr-3">
                      <div className="font-mono text-on-surface">
                        {h.last_method || '-'} {h.bot_id ? `(${botName(h.bot_id)})` : ''}
                      </div>
                      <div className="text-[11px] text-on-surface-variant">
                        {formatTimestamp(h.last_seen_at, lang)}
                        {h.last_target ? ` / ${h.last_target}` : ''}
                      </div>
                    </td>
                    <td className="py-2.5 text-right font-mono tabular-nums">
                      <span className="font-semibold text-on-surface">{h.request_count}</span>
                      {h.blocked_count > 0 && (
                        <span className="ml-2 rounded-none bg-error-container px-2 py-0.5 text-[10px] font-semibold text-on-error-container">
                          {t.security.blockedBadge(h.blocked_count)}
                        </span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      {/* 24h Breakdown: Bots, Keys, Methods */}
      {summary && (
        <div className="grid gap-5 lg:grid-cols-3">
          <Card className="p-5">
            <div className="flex items-center gap-2 text-sm font-semibold text-on-surface mb-3">
              <Bot className="h-4 w-4 text-primary" />
              <span>{t.security.topBotsTitle}</span>
            </div>
            <div className="space-y-2 text-xs">
              {summary.top_bots.length === 0 ? (
                <div className="text-on-surface-variant">{t.common.none}</div>
              ) : (
                summary.top_bots.map((b, idx) => (
                  <div
                    key={`${b.bot_id ?? 'x'}-${idx}`}
                    className="flex items-center justify-between gap-2 rounded-none bg-surface-container/60 px-3 py-2"
                  >
                    <div className="min-w-0">
                      <div className="font-medium text-on-surface truncate">{b.bot_name}</div>
                      {b.username && (
                        <div className="font-mono text-[11px] text-on-surface-variant">
                          @{b.username}
                        </div>
                      )}
                    </div>
                    <div className="text-right font-mono tabular-nums shrink-0">
                      <div className="font-semibold text-on-surface">{b.requests_total}</div>
                      {b.denied_count > 0 && (
                        <div className="text-[10px] text-on-error-container">
                          {b.denied_count} denied
                        </div>
                      )}
                    </div>
                  </div>
                ))
              )}
            </div>
          </Card>

          <Card className="p-5">
            <div className="flex items-center gap-2 text-sm font-semibold text-on-surface mb-3">
              <KeyRound className="h-4 w-4 text-primary" />
              <span>{t.security.topTokensTitle}</span>
            </div>
            <div className="space-y-2 text-xs">
              {summary.top_tokens.length === 0 ? (
                <div className="text-on-surface-variant">{t.common.none}</div>
              ) : (
                summary.top_tokens.map((tk, idx) => (
                  <div
                    key={`${tk.virtual_token_id ?? 'x'}-${idx}`}
                    className="flex items-center justify-between gap-2 rounded-none bg-surface-container/60 px-3 py-2"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="font-medium text-on-surface truncate">{tk.token_name}</span>
                        <Badge tone={tk.enabled ? 'success' : 'danger'}>
                          {tk.enabled ? (
                            <ShieldCheck className="h-3 w-3" />
                          ) : (
                            <ShieldAlert className="h-3 w-3" />
                          )}
                          <span>
                            {tk.enabled
                              ? t.security.tokenStatusActive
                              : t.security.tokenStatusBlocked}
                          </span>
                        </Badge>
                      </div>
                      <div className="font-mono text-[11px] text-on-surface-variant truncate">
                        {tk.token_prefix || '-'} ({tk.bot_name})
                      </div>
                    </div>
                    <div className="text-right font-mono tabular-nums shrink-0">
                      <div className="font-semibold text-on-surface">{tk.requests_total}</div>
                    </div>
                  </div>
                ))
              )}
            </div>
          </Card>

          <Card className="p-5">
            <div className="flex items-center gap-2 text-sm font-semibold text-on-surface mb-3">
              <Activity className="h-4 w-4 text-primary" />
              <span>{t.security.topDestinationsTitle}</span>
            </div>
            <div className="space-y-2 text-xs">
              {summary.top_destinations.length === 0 ? (
                <div className="text-on-surface-variant">{t.common.none}</div>
              ) : (
                summary.top_destinations.map((d, idx) => (
                  <div
                    key={`${d.method}-${d.target}-${idx}`}
                    className="flex items-center justify-between gap-2 rounded-none bg-surface-container/60 px-3 py-2"
                  >
                    <div className="min-w-0">
                      <div className="font-mono font-medium text-on-surface truncate">
                        {d.method}
                      </div>
                      <div className="text-[11px] text-on-surface-variant truncate">{d.target}</div>
                    </div>
                    <div className="text-right font-mono tabular-nums shrink-0">
                      <div className="font-semibold text-on-surface">{d.requests_total}</div>
                      {d.denied_count > 0 && (
                        <div className="text-[10px] text-on-error-container">
                          {d.denied_count} blk
                        </div>
                      )}
                    </div>
                  </div>
                ))
              )}
            </div>
          </Card>
        </div>
      )}
    </div>
  );
}
