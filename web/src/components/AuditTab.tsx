import { useEffect, useState } from 'react';
import { FileText, RefreshCw } from 'lucide-react';
import { api, ApiError } from '../api';
import { useI18n } from '../i18n';
import type { AuditLogRow, BotPublicDto, TokenPublicDto } from '../types';
import { formatTimestamp } from '../utils/format';
import { Badge, Button, Card, EmptyState, Input, Select, type BadgeTone } from './ui';

function decisionTone(decision: string): BadgeTone {
  const d = decision.toLowerCase();
  if (d === 'allow' || d === 'allowed' || d === 'ok') return 'success';
  if (d === 'rate_limited' || d === 'limited') return 'warning';
  if (d.includes('deny') || d.includes('denied') || d.includes('error') || d.includes('fail')) {
    return 'danger';
  }
  return 'neutral';
}

export function AuditTab({
  bots,
  tokens,
  onNotify,
}: {
  bots: BotPublicDto[];
  tokens: TokenPublicDto[];
  onNotify: (msg: string, tone?: 'success' | 'danger') => void;
}) {
  const { lang, t } = useI18n();
  const [botFilter, setBotFilter] = useState<string>('');
  const [tokenFilter, setTokenFilter] = useState<string>('');
  const [decisionFilter, setDecisionFilter] = useState<string>('');
  const [clientIpFilter, setClientIpFilter] = useState<string>('');
  const [limit, setLimit] = useState<number>(100);
  const [rows, setRows] = useState<AuditLogRow[]>([]);
  const [loading, setLoading] = useState(false);

  const botMap = new Map(bots.map((b) => [b.id, b]));
  const tokenMap = new Map(tokens.map((tk) => [tk.id, tk]));

  function formatDecision(decision: string): string {
    const d = decision.toLowerCase();
    if (d === 'allowed' || d === 'allow') return t.audit.decisions.allowed;
    if (d === 'denied' || d === 'deny') return t.audit.decisions.denied;
    if (d === 'rate_limited') return t.audit.decisions.rate_limited;
    if (d === 'upstream_error') return t.audit.decisions.upstream_error;
    return decision;
  }

  async function loadAudit() {
    setLoading(true);
    try {
      const data = await api.getAudit({
        bot_id: botFilter ? Number(botFilter) : undefined,
        virtual_token_id: tokenFilter ? Number(tokenFilter) : undefined,
        decision: decisionFilter || undefined,
        client_ip: clientIpFilter.trim() || undefined,
        limit,
      });
      setRows(data);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.audit.loadFailed, 'danger');
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void loadAudit();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [botFilter, tokenFilter, decisionFilter, clientIpFilter, limit]);

  const filteredTokens = botFilter
    ? tokens.filter((tk) => tk.bot_id === Number(botFilter))
    : tokens;

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-on-surface">
            {t.audit.title}
          </h1>
          <p className="mt-1 text-sm text-on-surface-variant">{t.audit.subtitle}</p>
        </div>
        <Button size="sm" variant="secondary" onClick={loadAudit} disabled={loading}>
          <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
          <span>{t.common.refresh}</span>
        </Button>
      </div>

      <Card className="p-4">
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-5">
          <Select
            aria-label={t.audit.filterBotAria}
            value={botFilter}
            onChange={(e) => {
              setBotFilter(e.target.value);
              setTokenFilter('');
            }}
          >
            <option value="">{t.audit.allBots}</option>
            {bots.map((b) => (
              <option key={b.id} value={b.id}>
                #{b.id} {b.name}
              </option>
            ))}
          </Select>

          <Select
            aria-label={t.audit.filterTokenAria}
            value={tokenFilter}
            onChange={(e) => setTokenFilter(e.target.value)}
          >
            <option value="">{t.audit.allTokens}</option>
            {filteredTokens.map((tk) => (
              <option key={tk.id} value={tk.id}>
                #{tk.id} {tk.name}
              </option>
            ))}
          </Select>

          <Select
            aria-label={t.audit.filterDecisionAria}
            value={decisionFilter}
            onChange={(e) => setDecisionFilter(e.target.value)}
          >
            <option value="">{t.audit.allDecisions}</option>
            <option value="allowed">{t.audit.decisions.allowed}</option>
            <option value="denied">{t.audit.decisions.denied}</option>
            <option value="rate_limited">{t.audit.decisions.rate_limited}</option>
            <option value="upstream_error">{t.audit.decisions.upstream_error}</option>
          </Select>

          <Input
            aria-label={t.audit.headers.client}
            placeholder="IP (e.g. 203.0.113.5)"
            value={clientIpFilter}
            onChange={(e) => setClientIpFilter(e.target.value)}
            className="font-mono text-xs"
          />

          <Select
            aria-label={t.audit.limitAria}
            value={limit}
            onChange={(e) => setLimit(Number(e.target.value))}
          >
            <option value={50}>{t.audit.lastRows(50)}</option>
            <option value={100}>{t.audit.lastRows(100)}</option>
            <option value={250}>{t.audit.lastRows(250)}</option>
            <option value={500}>{t.audit.lastRows(500)}</option>
          </Select>
        </div>
      </Card>

      {rows.length === 0 ? (
        <EmptyState
          icon={<FileText className="h-6 w-6" />}
          title={t.audit.emptyTitle}
          description={t.audit.emptyDesc}
        />
      ) : (
        <Card className="overflow-hidden">
          <div className="overflow-x-auto">
            <table className="w-full min-w-[820px] border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-outline-variant/70 bg-surface-container text-[11px] font-semibold uppercase tracking-wider text-on-surface-variant">
                  <th className="px-3.5 py-3">{t.audit.headers.timestamp}</th>
                  <th className="px-3.5 py-3">{t.audit.headers.botToken}</th>
                  <th className="px-3.5 py-3">{t.audit.headers.client}</th>
                  <th className="px-3.5 py-3">{t.audit.headers.method}</th>
                  <th className="px-3.5 py-3">{t.audit.headers.status}</th>
                  <th className="px-3.5 py-3">{t.audit.headers.decision}</th>
                  <th className="px-3.5 py-3 text-right">{t.audit.headers.duration}</th>
                  <th className="px-3.5 py-3">{t.audit.headers.detail}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-outline-variant/40">
                {rows.map((r) => {
                  const bot = r.bot_id ? botMap.get(r.bot_id) : undefined;
                  const tok = r.virtual_token_id
                    ? tokenMap.get(r.virtual_token_id)
                    : undefined;
                  return (
                    <tr key={r.id} className="transition-colors hover:bg-surface-container/60">
                      <td className="whitespace-nowrap px-3.5 py-2.5 font-mono text-[11px] text-on-surface-variant">
                        {formatTimestamp(r.timestamp, lang)}
                      </td>
                      <td className="whitespace-nowrap px-3.5 py-2.5 text-on-surface">
                        <span className="text-on-surface-variant">
                          {bot ? bot.name : r.bot_id ? `bot#${r.bot_id}` : '-'}
                        </span>
                        <span className="mx-1 text-outline">/</span>
                        <span className="font-medium text-on-surface">
                          {tok
                            ? tok.name
                            : r.virtual_token_id
                              ? `tok#${r.virtual_token_id}`
                              : '-'}
                        </span>
                      </td>
                      <td className="whitespace-nowrap px-3.5 py-2.5">
                        <div className="font-mono text-[11px] font-medium text-on-surface">
                          {r.client_ip || '-'}
                          {r.client_asn ? ` · AS${r.client_asn}` : ''}
                          {r.client_country ? ` (${r.client_country})` : ''}
                        </div>
                        {(r.client_host || r.direction === 'inbound') && (
                          <div className="text-[10px] text-on-surface-variant truncate max-w-[180px]">
                            {r.direction === 'inbound' ? '[webhook] ' : ''}
                            {r.client_host}
                          </div>
                        )}
                      </td>
                      <td className="whitespace-nowrap px-3.5 py-2.5 font-mono font-medium text-primary">
                        {r.method}
                      </td>
                      <td className="whitespace-nowrap px-3.5 py-2.5 font-mono tabular-nums font-semibold">
                        <span
                          className={
                            r.status_code >= 200 && r.status_code < 300
                              ? 'text-on-success-container'
                              : r.status_code === 429
                                ? 'text-on-warning-container'
                                : 'text-on-error-container'
                          }
                        >
                          {r.status_code}
                        </span>
                      </td>
                      <td className="whitespace-nowrap px-3.5 py-2.5">
                        <Badge tone={decisionTone(r.decision)}>
                          {formatDecision(r.decision)}
                        </Badge>
                      </td>
                      <td className="whitespace-nowrap px-3.5 py-2.5 text-right font-mono text-on-surface-variant tabular-nums">
                        {r.duration_ms} {t.audit.msUnit}
                      </td>
                      <td className="max-w-xs truncate px-3.5 py-2.5 font-mono text-[11px] text-on-surface-variant">
                        {r.detail || '-'}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </div>
  );
}
