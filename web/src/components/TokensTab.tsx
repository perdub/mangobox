import React, { useState } from 'react';
import {
  AlertCircle,
  Edit3,
  Filter,
  KeyRound,
  Plus,
  RefreshCw,
  RotateCw,
  Shield,
  Trash2,
  Webhook,
} from 'lucide-react';
import { api, ApiError } from '../api';
import { useI18n } from '../i18n';
import { getTokenPresets, type PresetKey, type TokenPresetConfig } from '../presets';
import type {
  BotPublicDto,
  CreatedTokenDto,
  TokenPublicDto,
  UpdateMode,
  UpdateTokenPatch,
} from '../types';
import { formatTimestamp, parseCsvInts, parseCsvStrings } from '../utils/format';
import { TokenRevealModal } from './TokenRevealModal';
import {
  Badge,
  Button,
  Card,
  EmptyState,
  Field,
  Input,
  Modal,
  Select,
  type BadgeTone,
} from './ui';

function parseNonNegativeInt(val: number | string, fallback: number): number {
  const n = Number(val);
  return Number.isFinite(n) && n >= 0 ? Math.floor(n) : fallback;
}

function parseCsvAsns(input: string): number[] {
  return parseCsvStrings(input)
    .map((s) => Number(s.replace(/^AS/i, '').trim()))
    .filter((n) => Number.isInteger(n) && n > 0);
}

function updateModeTone(mode: UpdateMode): BadgeTone {
  switch (mode) {
    case 'fanout':
      return 'primary';
    case 'sticky_chat':
      return 'primary';
    case 'round_robin':
      return 'warning';
    case 'none':
      return 'neutral';
  }
}

interface TokenFormState {
  bot_id: number | '';
  name: string;
  allow_methods: string;
  deny_methods: string;
  allowed_chat_ids: string;
  allowed_ips: string;
  allowed_asns: string;
  auto_block_on_blacklist: boolean;
  allow_file_download: boolean;
  rate_limit_rps: number;
  rate_limit_burst: number;
  allow_updates: boolean;
  update_mode: UpdateMode;
  routing_group: string;
  filter_update_types: string;
  filter_chat_ids: string;
  filter_user_ids: string;
  filter_command_prefixes: string;
  filter_callback_prefixes: string;
  virtual_webhook_url: string;
  virtual_webhook_secret: string;
  virtual_webhook_allowed_updates: string;
  enabled: boolean;
}

function fromPreset(preset: TokenPresetConfig, botId: number | ''): TokenFormState {
  return {
    bot_id: botId,
    name: preset.suggestedName,
    allow_methods: preset.allow_methods.join(', '),
    deny_methods: preset.deny_methods.join(', '),
    allowed_chat_ids: preset.allowed_chat_ids.join(', '),
    allowed_ips: '',
    allowed_asns: '',
    auto_block_on_blacklist: true,
    allow_file_download: preset.allow_file_download,
    rate_limit_rps: preset.rate_limit_rps,
    rate_limit_burst: preset.rate_limit_burst,
    allow_updates: preset.allow_updates,
    update_mode: preset.update_mode,
    routing_group: preset.routing_group,
    filter_update_types: preset.filter_update_types.join(', '),
    filter_chat_ids: preset.filter_chat_ids.join(', '),
    filter_user_ids: preset.filter_user_ids.join(', '),
    filter_command_prefixes: preset.filter_command_prefixes.join(', '),
    filter_callback_prefixes: preset.filter_callback_prefixes.join(', '),
    virtual_webhook_url: '',
    virtual_webhook_secret: '',
    virtual_webhook_allowed_updates: '',
    enabled: true,
  };
}

function fromToken(tk: TokenPublicDto): TokenFormState {
  return {
    bot_id: tk.bot_id,
    name: tk.name,
    allow_methods: tk.allow_methods.join(', '),
    deny_methods: tk.deny_methods.join(', '),
    allowed_chat_ids: tk.allowed_chat_ids.join(', '),
    allowed_ips: (tk.allowed_ips ?? []).join(', '),
    allowed_asns: (tk.allowed_asns ?? []).map((a) => `AS${a}`).join(', '),
    auto_block_on_blacklist: Boolean(tk.auto_block_on_blacklist),
    allow_file_download: tk.allow_file_download,
    rate_limit_rps: tk.rate_limit_rps,
    rate_limit_burst: tk.rate_limit_burst,
    allow_updates: tk.allow_updates,
    update_mode: tk.update_mode,
    routing_group: tk.routing_group,
    filter_update_types: tk.filter_update_types.join(', '),
    filter_chat_ids: tk.filter_chat_ids.join(', '),
    filter_user_ids: tk.filter_user_ids.join(', '),
    filter_command_prefixes: tk.filter_command_prefixes.join(', '),
    filter_callback_prefixes: tk.filter_callback_prefixes.join(', '),
    virtual_webhook_url: tk.virtual_webhook_url,
    virtual_webhook_secret: '',
    virtual_webhook_allowed_updates: tk.virtual_webhook_allowed_updates.join(', '),
    enabled: tk.enabled,
  };
}

export function TokensTab({
  bots,
  tokens,
  publicBaseUrl,
  onReload,
  onNotify,
}: {
  bots: BotPublicDto[];
  tokens: TokenPublicDto[];
  publicBaseUrl?: string;
  onReload: () => Promise<void>;
  onNotify: (msg: string, tone?: 'success' | 'danger') => void;
}) {
  const { lang, t } = useI18n();
  const presets = getTokenPresets(lang);

  const [botFilter, setBotFilter] = useState<string>('');
  const [createOpen, setCreateOpen] = useState(false);
  const [presetKey, setPresetKey] = useState<PresetKey>('main_full');
  const [form, setForm] = useState<TokenFormState>(() =>
    fromPreset(presets[0], bots[0]?.id ?? ''),
  );
  const [editingToken, setEditingToken] = useState<TokenPublicDto | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<TokenPublicDto | null>(null);
  const [revealState, setRevealState] = useState<{
    dto: CreatedTokenDto;
    mode: 'create' | 'rotate';
  } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [busyId, setBusyId] = useState<number | null>(null);

  const botMap = new Map(bots.map((b) => [b.id, b]));
  const visibleTokens = botFilter
    ? tokens.filter((tk) => tk.bot_id === Number(botFilter))
    : tokens;

  function openCreate() {
    const defaultBotId = botFilter ? Number(botFilter) : (bots[0]?.id ?? '');
    const initialPreset = presets[0];
    setPresetKey(initialPreset.key);
    setForm(fromPreset(initialPreset, defaultBotId));
    setCreateOpen(true);
  }

  function applyPreset(key: PresetKey) {
    setPresetKey(key);
    const preset = presets.find((p) => p.key === key) ?? presets[0];
    setForm((prev) => fromPreset(preset, prev.bot_id || (bots[0]?.id ?? '')));
  }

  function openEdit(tk: TokenPublicDto) {
    setEditingToken(tk);
    setForm(fromToken(tk));
  }

  async function handleCreateSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (form.bot_id === '') {
      onNotify(t.tokens.toasts.selectBotFirst, 'danger');
      return;
    }
    setSubmitting(true);
    try {
      const dto = await api.createToken({
        bot_id: Number(form.bot_id),
        name: form.name.trim(),
        allow_methods: parseCsvStrings(form.allow_methods),
        deny_methods: parseCsvStrings(form.deny_methods),
        allowed_chat_ids: parseCsvInts(form.allowed_chat_ids),
        allowed_ips: parseCsvStrings(form.allowed_ips),
        allowed_asns: parseCsvAsns(form.allowed_asns),
        auto_block_on_blacklist: form.auto_block_on_blacklist,
        allow_file_download: form.allow_file_download,
        rate_limit_rps: parseNonNegativeInt(form.rate_limit_rps, 0),
        rate_limit_burst: Math.max(1, parseNonNegativeInt(form.rate_limit_burst, 5)),
        allow_updates: form.allow_updates,
        update_mode: form.update_mode,
        routing_group: form.routing_group.trim(),
        filter_update_types: parseCsvStrings(form.filter_update_types),
        filter_chat_ids: parseCsvInts(form.filter_chat_ids),
        filter_user_ids: parseCsvInts(form.filter_user_ids),
        filter_command_prefixes: parseCsvStrings(form.filter_command_prefixes),
        filter_callback_prefixes: parseCsvStrings(form.filter_callback_prefixes),
        enabled: form.enabled,
      });
      setCreateOpen(false);
      setRevealState({ dto, mode: 'create' });
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.tokens.toasts.createFailed, 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  async function handleEditSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!editingToken) return;
    setSubmitting(true);
    try {
      const patch: UpdateTokenPatch = {
        name: form.name.trim(),
        allow_methods: parseCsvStrings(form.allow_methods),
        deny_methods: parseCsvStrings(form.deny_methods),
        allowed_chat_ids: parseCsvInts(form.allowed_chat_ids),
        allowed_ips: parseCsvStrings(form.allowed_ips),
        allowed_asns: parseCsvAsns(form.allowed_asns),
        auto_block_on_blacklist: form.auto_block_on_blacklist,
        allow_file_download: form.allow_file_download,
        rate_limit_rps: parseNonNegativeInt(form.rate_limit_rps, 0),
        rate_limit_burst: Math.max(1, parseNonNegativeInt(form.rate_limit_burst, 5)),
        allow_updates: form.allow_updates,
        update_mode: form.update_mode,
        routing_group: form.routing_group.trim(),
        filter_update_types: parseCsvStrings(form.filter_update_types),
        filter_chat_ids: parseCsvInts(form.filter_chat_ids),
        filter_user_ids: parseCsvInts(form.filter_user_ids),
        filter_command_prefixes: parseCsvStrings(form.filter_command_prefixes),
        filter_callback_prefixes: parseCsvStrings(form.filter_callback_prefixes),
        virtual_webhook_url: form.virtual_webhook_url.trim(),
        virtual_webhook_allowed_updates: parseCsvStrings(
          form.virtual_webhook_allowed_updates,
        ),
        enabled: form.enabled,
      };
      if (form.virtual_webhook_secret.trim()) {
        patch.virtual_webhook_secret = form.virtual_webhook_secret.trim();
      }
      await api.updateToken(editingToken.id, patch);
      setEditingToken(null);
      onNotify(t.tokens.toasts.updated);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.tokens.toasts.updateFailed, 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  async function handleToggle(tk: TokenPublicDto) {
    setBusyId(tk.id);
    try {
      await api.updateToken(tk.id, { enabled: !tk.enabled });
      onNotify(t.tokens.toasts.toggled(tk.name, tk.enabled));
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.tokens.toasts.toggleFailed, 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleRotate(tk: TokenPublicDto) {
    setBusyId(tk.id);
    try {
      const dto = await api.rotateToken(tk.id);
      setRevealState({ dto, mode: 'rotate' });
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.tokens.toasts.rotateFailed, 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleDelete() {
    if (!deleteTarget) return;
    setSubmitting(true);
    try {
      await api.deleteToken(deleteTarget.id);
      setDeleteTarget(null);
      onNotify(t.tokens.toasts.deleted);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.tokens.toasts.deleteFailed, 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  const activePreset = presets.find((p) => p.key === presetKey);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-on-surface">{t.tokens.title}</h2>
          <p className="text-xs text-on-surface-variant">{t.tokens.subtitle}</p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="w-52">
            <Select
              aria-label={t.tokens.filterByBotAria}
              value={botFilter}
              onChange={(e) => setBotFilter(e.target.value)}
              className="py-1.5 text-xs"
            >
              <option value="">{t.tokens.allBots(tokens.length)}</option>
              {bots.map((b) => (
                <option key={b.id} value={b.id}>
                  #{b.id} {b.name}
                </option>
              ))}
            </Select>
          </div>

          <Button
            variant="primary"
            size="sm"
            disabled={bots.length === 0}
            onClick={openCreate}
          >
            <Plus className="h-4 w-4" />
            {t.tokens.createButton}
          </Button>
        </div>
      </div>

      {bots.length === 0 ? (
        <EmptyState
          icon={<KeyRound className="h-6 w-6 text-primary" />}
          title={t.tokens.noBotsTitle}
          description={t.tokens.noBotsDesc}
        />
      ) : visibleTokens.length === 0 ? (
        <EmptyState
          icon={<KeyRound className="h-6 w-6 text-primary" />}
          title={t.tokens.emptyTitle}
          description={t.tokens.emptyDesc}
          action={
            <Button variant="primary" size="sm" onClick={openCreate}>
              <Plus className="h-4 w-4" />
              {t.tokens.createButton}
            </Button>
          }
        />
      ) : (
        <div className="grid grid-cols-1 gap-4">
          {visibleTokens.map((tk) => {
            const bot = botMap.get(tk.bot_id);
            const busy = busyId === tk.id;
            const hasFilters =
              tk.filter_update_types.length > 0 ||
              tk.filter_chat_ids.length > 0 ||
              tk.filter_user_ids.length > 0 ||
              tk.filter_command_prefixes.length > 0 ||
              tk.filter_callback_prefixes.length > 0;

            return (
              <Card key={tk.id} className="p-4">
                <div className="flex flex-col gap-4 lg:flex-row lg:items-start lg:justify-between">
                  <div className="space-y-3 min-w-0 flex-1">
                    {/* Header Row */}
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono text-xs text-on-surface-variant">#{tk.id}</span>
                      <h3 className="text-sm font-semibold text-on-surface">{tk.name}</h3>
                      <code className="rounded border border-outline-variant/70 bg-surface-container px-1.5 py-0.5 font-mono text-[11px] text-on-surface">
                        {tk.token_prefix}…
                      </code>
                      <Badge tone={tk.enabled ? 'success' : 'danger'}>
                        {tk.enabled ? t.common.enabled : t.common.disabled}
                      </Badge>
                      <Badge tone={updateModeTone(tk.update_mode)}>{tk.update_mode}</Badge>
                      {tk.auto_block_on_blacklist && (
                        <Badge tone="primary">Auto-Lock</Badge>
                      )}
                      {(tk.allowed_ips?.length > 0 || tk.allowed_asns?.length > 0) && (
                        <Badge tone="warning">
                          {tk.allowed_ips?.length > 0 ? `${tk.allowed_ips.length} IP` : ''}
                          {tk.allowed_ips?.length > 0 && tk.allowed_asns?.length > 0 ? ' / ' : ''}
                          {tk.allowed_asns?.length > 0 ? `${tk.allowed_asns.length} ASN` : ''}
                        </Badge>
                      )}
                      {tk.routing_group && (
                        <Badge tone="neutral">
                          {t.tokens.groupPrefix} {tk.routing_group}
                        </Badge>
                      )}
                      {bot && (
                        <span className="text-xs text-on-surface-variant">
                          {t.tokens.botPrefix}{' '}
                          <span className="font-medium text-primary">{bot.name}</span>
                        </span>
                      )}
                    </div>

                    {/* Policy & Routing Grid */}
                    <div className="grid grid-cols-1 gap-2.5 md:grid-cols-3 text-xs">
                      {/* RBAC */}
                      <div className="rounded-lg border border-outline-variant/70 bg-surface-container p-2.5 space-y-1">
                        <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-on-surface-variant">
                          <Shield className="h-3 w-3 text-on-success-container" />
                          {t.tokens.rbacTitle}
                        </div>
                        <div className="text-on-surface">
                          {t.tokens.allowLabel}{' '}
                          <code className="font-mono text-[11px] text-on-success-container">
                            {tk.allow_methods.length ? tk.allow_methods.join(', ') : t.common.none}
                          </code>
                        </div>
                        {tk.deny_methods.length > 0 && (
                          <div className="text-on-surface">
                            {t.tokens.denyLabel}{' '}
                            <code className="font-mono text-[11px] text-on-error-container">
                              {tk.deny_methods.join(', ')}
                            </code>
                          </div>
                        )}
                        {tk.allowed_chat_ids.length > 0 && (
                          <div className="text-on-surface">
                            {t.tokens.chatsLabel}{' '}
                            <code className="font-mono text-[11px] text-on-surface">
                              {tk.allowed_chat_ids.join(', ')}
                            </code>
                          </div>
                        )}
                        <div className="flex flex-wrap items-center gap-2 pt-0.5 text-[11px] text-on-surface-variant tabular-nums">
                          <span>{t.tokens.rateStats(tk.rate_limit_rps, tk.rate_limit_burst)}</span>
                          <span>•</span>
                          <span>
                            {t.tokens.filesLabel}{' '}
                            <strong
                              className={
                                tk.allow_file_download ? 'text-on-success-container' : 'text-on-surface-variant'
                              }
                            >
                              {tk.allow_file_download ? t.common.yes : t.common.no}
                            </strong>
                          </span>
                        </div>
                      </div>

                      {/* Update Filters */}
                      <div className="rounded-lg border border-outline-variant/70 bg-surface-container p-2.5 space-y-1">
                        <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-on-surface-variant">
                          <Filter className="h-3 w-3 text-on-warning-container" />
                          {t.tokens.filtersTitle}
                        </div>
                        {!tk.allow_updates ? (
                          <div className="text-on-surface-variant">{t.tokens.updatesDisabled}</div>
                        ) : !hasFilters ? (
                          <div className="text-on-surface-variant">{t.tokens.allUpdatesAndChats}</div>
                        ) : (
                          <div className="space-y-0.5 text-[11px] text-on-surface font-mono">
                            {tk.filter_update_types.length > 0 && (
                              <div>
                                {t.tokens.filterTypesPrefix} {tk.filter_update_types.join(', ')}
                              </div>
                            )}
                            {tk.filter_chat_ids.length > 0 && (
                              <div>
                                {t.tokens.filterChatsPrefix} {tk.filter_chat_ids.join(', ')}
                              </div>
                            )}
                            {tk.filter_user_ids.length > 0 && (
                              <div>
                                {t.tokens.filterUsersPrefix} {tk.filter_user_ids.join(', ')}
                              </div>
                            )}
                            {tk.filter_command_prefixes.length > 0 && (
                              <div>
                                {t.tokens.filterCmdsPrefix}{' '}
                                {tk.filter_command_prefixes.join(', ')}
                              </div>
                            )}
                            {tk.filter_callback_prefixes.length > 0 && (
                              <div>
                                {t.tokens.filterCbPrefix}{' '}
                                {tk.filter_callback_prefixes.join(', ')}
                              </div>
                            )}
                          </div>
                        )}
                      </div>

                      {/* Virtual Webhook / Queue */}
                      <div className="rounded-lg border border-outline-variant/70 bg-surface-container p-2.5 space-y-1">
                        <div className="flex items-center justify-between gap-2">
                          <span className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-on-surface-variant">
                            <Webhook className="h-3 w-3 text-primary" />
                            {t.tokens.deliveryTitle}
                          </span>
                          <Badge tone={tk.pending_update_count > 0 ? 'warning' : 'neutral'}>
                            {t.tokens.queuePrefix} {tk.pending_update_count}
                          </Badge>
                        </div>
                        {tk.virtual_webhook_url ? (
                          <div className="space-y-0.5">
                            <div className="truncate font-mono text-[11px] text-primary">
                              {tk.virtual_webhook_url}
                            </div>
                            <div className="text-[11px] text-on-surface-variant">
                              {t.tokens.secretLabel}{' '}
                              {tk.virtual_webhook_has_secret
                                ? t.tokens.secretConfigured
                                : t.common.none}
                            </div>
                          </div>
                        ) : (
                          <div className="text-[11px] text-on-surface-variant">
                            {t.tokens.pollingModeBefore}{' '}
                            <code className="font-mono">getUpdates</code>{' '}
                            {t.tokens.pollingModeAfter}
                          </div>
                        )}
                        <div className="text-[11px] text-on-surface-variant">
                          {t.tokens.lastUsed} {formatTimestamp(tk.last_used_at, lang)}
                        </div>
                      </div>
                    </div>

                    {tk.last_webhook_error && (
                      <div className="flex items-start gap-2 rounded-lg border border-on-error-container/25 bg-error-container px-3 py-2 text-xs text-on-error-container">
                        <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                        <div className="min-w-0">
                          <span className="font-semibold">{t.tokens.webhookError}</span>{' '}
                          {tk.last_webhook_error_at && (
                            <span className="text-[11px] opacity-80">
                              ({formatTimestamp(tk.last_webhook_error_at, lang)})
                            </span>
                          )}
                          : <span className="font-mono break-all">{tk.last_webhook_error}</span>
                        </div>
                      </div>
                    )}
                  </div>

                  {/* Actions */}
                  <div className="flex flex-wrap items-center gap-2 lg:flex-col lg:items-end">
                    <div className="flex flex-wrap gap-2">
                      <Button size="sm" disabled={busy} onClick={() => handleToggle(tk)}>
                        {tk.enabled ? t.common.disable : t.common.enable}
                      </Button>
                      <Button size="sm" disabled={busy} onClick={() => openEdit(tk)}>
                        <Edit3 className="h-3.5 w-3.5" />
                        {t.common.edit}
                      </Button>
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={() => handleRotate(tk)}
                        title={t.tokens.rotateTitle}
                      >
                        <RotateCw className="h-3.5 w-3.5 text-on-warning-container" />
                        {t.tokens.rotate}
                      </Button>
                      <Button
                        size="sm"
                        variant="danger"
                        disabled={busy}
                        onClick={() => setDeleteTarget(tk)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </div>
                </div>
              </Card>
            );
          })}
        </div>
      )}

      {/* Create Token Modal with Presets */}
      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        maxWidth="max-w-3xl"
        title={t.tokens.createModalTitle}
        subtitle={t.tokens.createModalSubtitle}
      >
        <form onSubmit={handleCreateSubmit} className="space-y-5">
          {/* Preset Picker */}
          <div className="space-y-2">
            <span className="block text-xs font-medium text-on-surface">
              {t.tokens.presetLabel}
            </span>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
              {presets.map((p) => {
                const selected = presetKey === p.key;
                return (
                  <button
                    key={p.key}
                    type="button"
                    onClick={() => applyPreset(p.key)}
                    className={`rounded-xl border p-2.5 text-left transition-colors ${
                      selected
                        ? 'border-primary bg-primary-container text-on-primary-container'
                        : 'border-outline-variant/70 bg-surface-container hover:border-primary'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1">
                      <span className="text-xs font-semibold text-on-surface">{p.label}</span>
                    </div>
                    <p className="mt-1 text-[11px] text-on-surface-variant leading-snug">
                      {p.tagline}
                    </p>
                  </button>
                );
              })}
            </div>
            {activePreset?.hint && (
              <div className="rounded-xl border border-primary/25 bg-primary-container px-3 py-2 text-xs text-on-primary-container">
                {activePreset.hint}
              </div>
            )}
          </div>

          <TokenFormFields
            form={form}
            setForm={setForm}
            bots={bots}
            isEdit={false}
          />

          <div className="flex justify-end gap-2 border-t border-outline-variant/70 pt-4">
            <Button type="button" onClick={() => setCreateOpen(false)}>
              {t.common.cancel}
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? (
                <>
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                  {t.tokens.creating}
                </>
              ) : (
                t.tokens.createSubmit
              )}
            </Button>
          </div>
        </form>
      </Modal>

      {/* Edit Token Modal */}
      <Modal
        open={Boolean(editingToken)}
        onClose={() => setEditingToken(null)}
        maxWidth="max-w-3xl"
        title={t.tokens.editModalTitle(editingToken?.name ?? '')}
      >
        <form onSubmit={handleEditSubmit} className="space-y-5">
          <TokenFormFields
            form={form}
            setForm={setForm}
            bots={bots}
            isEdit
          />

          <div className="flex justify-end gap-2 border-t border-outline-variant/70 pt-4">
            <Button type="button" onClick={() => setEditingToken(null)}>
              {t.common.cancel}
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? t.common.saving : t.common.saveChanges}
            </Button>
          </div>
        </form>
      </Modal>

      {/* Delete Confirm */}
      <Modal
        open={Boolean(deleteTarget)}
        onClose={() => setDeleteTarget(null)}
        title={t.tokens.deleteModalTitle}
      >
        <div className="space-y-4">
          <p className="text-sm text-on-surface">
            {t.tokens.deleteConfirmBefore}{' '}
            <strong className="text-on-surface">{deleteTarget?.name}</strong>{' '}
            {t.tokens.deleteConfirmMid}
            <code className="font-mono text-xs">{deleteTarget?.token_prefix}…</code>
            {t.tokens.deleteConfirmAfter}
          </p>
          <div className="flex justify-end gap-2">
            <Button type="button" onClick={() => setDeleteTarget(null)}>
              {t.common.cancel}
            </Button>
            <Button
              type="button"
              variant="danger"
              disabled={submitting}
              onClick={handleDelete}
            >
              {submitting ? t.tokens.deleting : t.tokens.deleteSubmit}
            </Button>
          </div>
        </div>
      </Modal>

      {/* One-Time Reveal Modal */}
      <TokenRevealModal
        created={revealState?.dto ?? null}
        mode={revealState?.mode ?? 'create'}
        publicBaseUrl={publicBaseUrl}
        onClose={() => setRevealState(null)}
      />
    </div>
  );
}

function TokenFormFields({
  form,
  setForm,
  bots,
  isEdit,
}: {
  form: TokenFormState;
  setForm: React.Dispatch<React.SetStateAction<TokenFormState>>;
  bots: BotPublicDto[];
  isEdit: boolean;
}) {
  const { t } = useI18n();

  return (
    <div className="space-y-4">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label={t.tokens.form.targetBot}>
          <Select
            value={form.bot_id}
            disabled={isEdit}
            onChange={(e) =>
              setForm((f) => ({
                ...f,
                bot_id: e.target.value ? Number(e.target.value) : '',
              }))
            }
            required
          >
            {bots.map((b) => (
              <option key={b.id} value={b.id}>
                #{b.id} {b.name} {b.username ? `(@${b.username})` : ''}
              </option>
            ))}
          </Select>
        </Field>

        <Field label={t.tokens.form.tokenName}>
          <Input
            value={form.name}
            onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
            placeholder="worker-replica-1"
            required
          />
        </Field>
      </div>

      {/* RBAC & Rate Limit */}
      <div className="rounded-lg border border-outline-variant/70 bg-surface-container/60 p-3.5 space-y-3">
        <div className="text-xs font-semibold uppercase tracking-wider text-on-success-container">
          {t.tokens.form.rbacSection}
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field
            label={t.tokens.form.allowMethods}
            hint={t.tokens.form.allowMethodsHint}
          >
            <Input
              value={form.allow_methods}
              onChange={(e) =>
                setForm((f) => ({ ...f, allow_methods: e.target.value }))
              }
              placeholder={t.tokens.form.allowMethodsPlaceholder}
            />
          </Field>
          <Field label={t.tokens.form.denyMethods}>
            <Input
              value={form.deny_methods}
              onChange={(e) =>
                setForm((f) => ({ ...f, deny_methods: e.target.value }))
              }
              placeholder="logOut, close, setWebhook"
            />
          </Field>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <Field
            label={t.tokens.form.allowedChatIds}
            hint={t.tokens.form.allowedChatIdsHint}
          >
            <Input
              value={form.allowed_chat_ids}
              onChange={(e) =>
                setForm((f) => ({ ...f, allowed_chat_ids: e.target.value }))
              }
              placeholder="-100123456, 987654"
            />
          </Field>
          <Field label={t.tokens.form.rateLimitRps}>
            <Input
              type="number"
              min={0}
              value={form.rate_limit_rps}
              onChange={(e) =>
                setForm((f) => ({
                  ...f,
                  rate_limit_rps: parseNonNegativeInt(e.target.value, 0),
                }))
              }
            />
          </Field>
          <Field label={t.tokens.form.rateLimitBurst}>
            <Input
              type="number"
              min={1}
              value={form.rate_limit_burst}
              onChange={(e) =>
                setForm((f) => ({ ...f, rate_limit_burst: Number(e.target.value) }))
              }
            />
          </Field>
        </div>

        <div className="flex flex-wrap gap-5 pt-1">
          <label className="flex items-center gap-2 text-xs text-on-surface cursor-pointer">
            <input
              type="checkbox"
              checked={form.allow_file_download}
              onChange={(e) =>
                setForm((f) => ({ ...f, allow_file_download: e.target.checked }))
              }
              className="accent-primary"
            />
            {t.tokens.form.allowFileDownload}
          </label>
          <label className="flex items-center gap-2 text-xs text-on-surface cursor-pointer">
            <input
              type="checkbox"
              checked={form.enabled}
              onChange={(e) =>
                setForm((f) => ({ ...f, enabled: e.target.checked }))
              }
              className="accent-primary"
            />
            {t.tokens.form.tokenEnabled}
          </label>
        </div>

        <div className="border-t border-outline-variant/60 pt-3 space-y-3">
          <div className="text-xs font-semibold uppercase tracking-wider text-primary">
            {t.tokens.form.securitySection}
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Field label={t.tokens.form.allowedIps} hint={t.tokens.form.allowedIpsHint}>
              <Input
                value={form.allowed_ips}
                onChange={(e) => setForm((f) => ({ ...f, allowed_ips: e.target.value }))}
                placeholder="203.0.113.0/24, 10.0.0.5"
                className="font-mono text-xs"
              />
            </Field>
            <Field label={t.tokens.form.allowedAsns} hint={t.tokens.form.allowedAsnsHint}>
              <Input
                value={form.allowed_asns}
                onChange={(e) => setForm((f) => ({ ...f, allowed_asns: e.target.value }))}
                placeholder="AS13335, 24940"
                className="font-mono text-xs"
              />
            </Field>
          </div>
          <label className="flex items-start gap-2.5 rounded-xl border border-outline-variant/70 bg-surface-container/60 p-3 text-xs text-on-surface cursor-pointer">
            <input
              type="checkbox"
              checked={form.auto_block_on_blacklist}
              onChange={(e) =>
                setForm((f) => ({ ...f, auto_block_on_blacklist: e.target.checked }))
              }
              className="mt-0.5 accent-primary"
            />
            <span>
              <span className="font-medium block">{t.tokens.form.autoBlockBlacklist}</span>
              <span className="block text-[11px] text-on-surface-variant">
                {t.tokens.form.autoBlockBlacklistHint}
              </span>
            </span>
          </label>
        </div>
      </div>

      {/* Routing & Filters */}
      <div className="rounded-lg border border-outline-variant/70 bg-surface-container/60 p-3.5 space-y-3">
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold uppercase tracking-wider text-primary">
            {t.tokens.form.routingSection}
          </span>
          <label className="flex items-center gap-2 text-xs text-on-surface cursor-pointer">
            <input
              type="checkbox"
              checked={form.allow_updates}
              onChange={(e) =>
                setForm((f) => ({
                  ...f,
                  allow_updates: e.target.checked,
                  update_mode: e.target.checked
                    ? f.update_mode === 'none'
                      ? 'fanout'
                      : f.update_mode
                    : 'none',
                }))
              }
              className="accent-primary"
            />
            {t.tokens.form.receiveUpdates}
          </label>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t.tokens.form.updateMode}>
            <Select
              value={form.update_mode}
              onChange={(e) =>
                setForm((f) => ({ ...f, update_mode: e.target.value as UpdateMode }))
              }
            >
              <option value="fanout">{t.tokens.form.updateModes.fanout}</option>
              <option value="sticky_chat">{t.tokens.form.updateModes.sticky_chat}</option>
              <option value="round_robin">{t.tokens.form.updateModes.round_robin}</option>
              <option value="none">{t.tokens.form.updateModes.none}</option>
            </Select>
          </Field>
          <Field
            label={t.tokens.form.routingGroup}
            hint={t.tokens.form.routingGroupHint}
          >
            <Input
              value={form.routing_group}
              onChange={(e) =>
                setForm((f) => ({ ...f, routing_group: e.target.value }))
              }
              placeholder="workers"
            />
          </Field>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field
            label={t.tokens.form.filterUpdateTypes}
            hint={t.tokens.form.filterUpdateTypesHint}
          >
            <Input
              value={form.filter_update_types}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_update_types: e.target.value }))
              }
              placeholder="message, callback_query"
            />
          </Field>
          <Field
            label={t.tokens.form.filterChatIds}
            hint={t.tokens.form.filterChatIdsHint}
          >
            <Input
              value={form.filter_chat_ids}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_chat_ids: e.target.value }))
              }
              placeholder="-100123456"
            />
          </Field>
          <Field
            label={t.tokens.form.filterUserIds}
            hint={t.tokens.form.filterUserIdsHint}
          >
            <Input
              value={form.filter_user_ids}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_user_ids: e.target.value }))
              }
              placeholder="123456789"
            />
          </Field>
          <Field
            label={t.tokens.form.filterCommandPrefixes}
            hint={t.tokens.form.filterCommandPrefixesHint}
          >
            <Input
              value={form.filter_command_prefixes}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_command_prefixes: e.target.value }))
              }
              placeholder="/start, /help"
            />
          </Field>
          <Field
            label={t.tokens.form.filterCallbackPrefixes}
            hint={t.tokens.form.filterCallbackPrefixesHint}
          >
            <Input
              value={form.filter_callback_prefixes}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_callback_prefixes: e.target.value }))
              }
              placeholder="pay:, checkout:"
            />
          </Field>
        </div>
      </div>

      {/* Virtual Webhook (Edit only) */}
      {isEdit && (
        <div className="rounded-lg border border-outline-variant/70 bg-surface-container/60 p-3.5 space-y-3">
          <div className="text-xs font-semibold uppercase tracking-wider text-primary">
            {t.tokens.form.webhookSection}
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Field
              label={t.tokens.form.webhookUrl}
              hint={t.tokens.form.webhookUrlHint}
            >
              <Input
                value={form.virtual_webhook_url}
                onChange={(e) =>
                  setForm((f) => ({ ...f, virtual_webhook_url: e.target.value }))
                }
                placeholder="https://service.internal/tg/webhook"
              />
            </Field>
            <Field
              label={t.tokens.form.webhookSecret}
              hint={t.tokens.form.webhookSecretHint}
            >
              <Input
                type="password"
                value={form.virtual_webhook_secret}
                onChange={(e) =>
                  setForm((f) => ({ ...f, virtual_webhook_secret: e.target.value }))
                }
                placeholder={t.tokens.form.webhookSecretPlaceholder}
              />
            </Field>
          </div>
          <Field label={t.tokens.form.webhookAllowedUpdates}>
            <Input
              value={form.virtual_webhook_allowed_updates}
              onChange={(e) =>
                setForm((f) => ({
                  ...f,
                  virtual_webhook_allowed_updates: e.target.value,
                }))
              }
              placeholder="message, callback_query"
            />
          </Field>
        </div>
      )}
    </div>
  );
}
