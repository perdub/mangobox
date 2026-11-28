import { useEffect, useState } from 'react';
import {
  ChevronDown,
  ChevronRight,
  Inbox,
  Play,
  RefreshCw,
} from 'lucide-react';
import { api, ApiError } from '../api';
import { useI18n } from '../i18n';
import type { BotPublicDto, RecentUpdateEntry, TokenPublicDto } from '../types';
import { formatTimestamp } from '../utils/format';
import {
  Badge,
  Button,
  Card,
  EmptyState,
  Field,
  Modal,
  Select,
} from './ui';

export function UpdatesTab({
  bots,
  tokens,
  onNotify,
}: {
  bots: BotPublicDto[];
  tokens: TokenPublicDto[];
  onNotify: (msg: string, tone?: 'success' | 'danger') => void;
}) {
  const { lang, t } = useI18n();
  const [selectedBotId, setSelectedBotId] = useState<number | ''>(bots[0]?.id ?? '');
  const [updates, setUpdates] = useState<RecentUpdateEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [autoRefresh, setAutoRefresh] = useState(false);
  const [expandedIds, setExpandedIds] = useState<Record<number, boolean>>({});
  const [replayTarget, setReplayTarget] = useState<RecentUpdateEntry | null>(null);
  const [replayTokenId, setReplayTokenId] = useState<number | ''>('');
  const [replaying, setReplaying] = useState(false);

  useEffect(() => {
    if (selectedBotId === '' && bots.length > 0) {
      setSelectedBotId(bots[0].id);
    }
  }, [bots, selectedBotId]);

  const botTokens = tokens.filter((tk) => tk.bot_id === selectedBotId);
  const tokenNameById = new Map(tokens.map((tk) => [tk.id, tk.name]));

  async function fetchUpdates(silent = false) {
    if (selectedBotId === '') {
      setUpdates([]);
      return;
    }
    if (!silent) setLoading(true);
    try {
      const list = await api.getUpdates(Number(selectedBotId));
      setUpdates(list);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.updates.toasts.loadFailed, 'danger');
    } finally {
      if (!silent) setLoading(false);
    }
  }

  useEffect(() => {
    void fetchUpdates();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedBotId]);

  useEffect(() => {
    if (!autoRefresh || selectedBotId === '') return;
    const timer = window.setInterval(() => {
      void fetchUpdates(true);
    }, 3000);
    return () => window.clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoRefresh, selectedBotId]);

  function toggleExpand(updateId: number) {
    setExpandedIds((prev) => ({ ...prev, [updateId]: !prev[updateId] }));
  }

  function openReplay(entry: RecentUpdateEntry) {
    setReplayTarget(entry);
    const firstToken = botTokens[0]?.id ?? '';
    setReplayTokenId(firstToken);
  }

  async function handleReplay() {
    if (!replayTarget || selectedBotId === '' || replayTokenId === '') return;
    setReplaying(true);
    try {
      await api.replayUpdate(
        Number(selectedBotId),
        replayTarget.update_id,
        Number(replayTokenId),
      );
      const targetName =
        tokenNameById.get(Number(replayTokenId)) ?? `#${replayTokenId}`;
      onNotify(t.updates.toasts.replayed(replayTarget.update_id, targetName));
      setReplayTarget(null);
      await fetchUpdates(true);
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.updates.toasts.replayFailed, 'danger');
    } finally {
      setReplaying(false);
    }
  }

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-on-surface">{t.updates.title}</h2>
          <p className="text-xs text-on-surface-variant">{t.updates.subtitle}</p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="w-52">
            <Select
              aria-label={t.updates.selectBotAria}
              value={selectedBotId}
              onChange={(e) =>
                setSelectedBotId(e.target.value ? Number(e.target.value) : '')
              }
              className="py-1.5 text-xs"
            >
              {bots.length === 0 && <option value="">{t.updates.noBots}</option>}
              {bots.map((b) => (
                <option key={b.id} value={b.id}>
                  #{b.id} {b.name} {b.username ? `(@${b.username})` : ''}
                </option>
              ))}
            </Select>
          </div>

          <Button
            size="sm"
            variant={autoRefresh ? 'primary' : 'secondary'}
            onClick={() => setAutoRefresh((v) => !v)}
            disabled={selectedBotId === ''}
          >
            <RefreshCw className={`h-3.5 w-3.5 ${autoRefresh ? 'animate-spin' : ''}`} />
            {autoRefresh ? t.updates.autoOn : t.updates.autoOff}
          </Button>

          <Button
            size="sm"
            onClick={() => fetchUpdates()}
            disabled={loading || selectedBotId === ''}
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
            {t.common.refresh}
          </Button>
        </div>
      </div>

      {selectedBotId === '' ? (
        <EmptyState
          icon={<Inbox className="h-6 w-6 text-primary" />}
          title={t.updates.noBotTitle}
          description={t.updates.noBotDesc}
        />
      ) : updates.length === 0 ? (
        <EmptyState
          icon={<Inbox className="h-6 w-6 text-primary" />}
          title={t.updates.emptyTitle}
          description={t.updates.emptyDesc}
        />
      ) : (
        <div className="space-y-2.5">
          {updates.map((u) => {
            const expanded = Boolean(expandedIds[u.update_id]);
            return (
              <Card key={u.update_id} className="overflow-hidden">
                <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      onClick={() => toggleExpand(u.update_id)}
                      className="rounded-none p-1 text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
                      aria-label={t.updates.toggleJsonAria}
                    >
                      {expanded ? (
                        <ChevronDown className="h-4 w-4" />
                      ) : (
                        <ChevronRight className="h-4 w-4" />
                      )}
                    </button>

                    <span className="font-mono text-xs font-semibold text-on-surface tabular-nums">
                      #{u.update_id}
                    </span>

                    <Badge tone="primary">{u.update_type || t.updates.unknownType}</Badge>

                    {u.chat_id !== null && (
                      <Badge tone="neutral">{t.updates.chatTag(u.chat_id)}</Badge>
                    )}
                    {u.user_id !== null && (
                      <Badge tone="neutral">{t.updates.userTag(u.user_id)}</Badge>
                    )}
                    {u.command && <Badge tone="warning">{t.updates.cmdTag(u.command)}</Badge>}
                    {u.callback_data && (
                      <Badge tone="primary">{t.updates.cbTag(u.callback_data)}</Badge>
                    )}
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    <div className="flex flex-wrap items-center gap-1">
                      <span className="text-[11px] text-on-surface-variant">{t.updates.delivered}</span>
                      {u.delivered_to_token_ids.length === 0 ? (
                        <Badge tone="neutral">{t.common.none}</Badge>
                      ) : (
                        u.delivered_to_token_ids.map((tid) => (
                          <Badge key={tid} tone="success">
                            {tokenNameById.get(tid) ?? `#${tid}`}
                          </Badge>
                        ))
                      )}
                    </div>

                    <span className="font-mono text-[11px] text-on-surface-variant">
                      {formatTimestamp(u.received_at, lang)}
                    </span>

                    <Button
                      size="sm"
                      onClick={() => openReplay(u)}
                      disabled={botTokens.length === 0}
                    >
                      <Play className="h-3 w-3 text-on-warning-container" />
                      {t.updates.replay}
                    </Button>
                  </div>
                </div>

                {expanded && (
                  <div className="border-t border-outline-variant/70 bg-surface-container px-4 py-3">
                    <pre className="max-h-72 overflow-auto font-mono text-xs leading-relaxed text-on-surface">
                      {JSON.stringify(u.raw_update, null, 2)}
                    </pre>
                  </div>
                )}
              </Card>
            );
          })}
        </div>
      )}

      <Modal
        open={Boolean(replayTarget)}
        onClose={() => setReplayTarget(null)}
        title={t.updates.replayModalTitle(replayTarget?.update_id)}
        subtitle={t.updates.replayModalSubtitle}
      >
        <div className="space-y-4">
          <Field label={t.updates.targetTokenLabel}>
            <Select
              value={replayTokenId}
              onChange={(e) =>
                setReplayTokenId(e.target.value ? Number(e.target.value) : '')
              }
            >
              {botTokens.map((tk) => (
                <option key={tk.id} value={tk.id}>
                  #{tk.id} {tk.name} ({tk.update_mode})
                </option>
              ))}
            </Select>
          </Field>

          <div className="flex justify-end gap-2">
            <Button type="button" onClick={() => setReplayTarget(null)}>
              {t.common.cancel}
            </Button>
            <Button
              type="button"
              variant="primary"
              disabled={replaying || replayTokenId === ''}
              onClick={handleReplay}
            >
              <Play className="h-3.5 w-3.5" />
              {replaying ? t.updates.replaying : t.updates.replaySubmit}
            </Button>
          </div>
        </div>
      </Modal>
    </div>
  );
}
