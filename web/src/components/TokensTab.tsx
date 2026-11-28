import React, { useMemo, useState } from 'react';
import {
  AlertCircle,
  Dices,
  Edit3,
  Filter,
  KeyRound,
  LayoutGrid,
  List,
  Plus,
  RefreshCw,
  RotateCw,
  Search,
  Shield,
  ShieldCheck,
  Trash2,
  Webhook,
  X,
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
import { generateBocchiTokenName } from '../utils/bocchiNames';
import { formatTimestamp, parseCsvInts, parseCsvStrings } from '../utils/format';
import { TokenRevealModal } from './TokenRevealModal';
import {
  Badge,
  Button,
  Card,
  CopyButton,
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
  comment: string;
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
    name: generateBocchiTokenName(),
    comment: '',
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
    comment: tk.comment ?? '',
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
  const [searchQuery, setSearchQuery] = useState<string>('');
  const [statusFilter, setStatusFilter] = useState<'all' | 'enabled' | 'disabled' | 'errors'>('all');
  const [modeFilter, setModeFilter] = useState<string>('');
  const [securityFilter, setSecurityFilter] = useState<string>('');
  const [sortBy, setSortBy] = useState<'newest' | 'name' | 'last_used' | 'queue'>('newest');
  const [viewMode, setViewMode] = useState<'cards' | 'table'>('cards');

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

  const botMap = useMemo(() => new Map(bots.map((b) => [b.id, b])), [bots]);

  const counts = useMemo(() => {
    let enabled = 0;
    let disabled = 0;
    let errors = 0;
    for (const tk of tokens) {
      if (tk.enabled) enabled += 1;
      else disabled += 1;
      if (tk.last_webhook_error) errors += 1;
    }
    return { all: tokens.length, enabled, disabled, errors };
  }, [tokens]);

  const hasActiveFilters =
    Boolean(botFilter) ||
    Boolean(searchQuery.trim()) ||
    statusFilter !== 'all' ||
    Boolean(modeFilter) ||
    Boolean(securityFilter);

  const resetAllFilters = () => {
    setBotFilter('');
    setSearchQuery('');
    setStatusFilter('all');
    setModeFilter('');
    setSecurityFilter('');
  };

  const visibleTokens = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const list = tokens.filter((tk) => {
      if (botFilter && tk.bot_id !== Number(botFilter)) return false;
      if (statusFilter === 'enabled' && !tk.enabled) return false;
      if (statusFilter === 'disabled' && tk.enabled) return false;
      if (statusFilter === 'errors' && !tk.last_webhook_error) return false;
      if (modeFilter && tk.update_mode !== modeFilter) return false;
      if (securityFilter === 'auto_lock' && !tk.auto_block_on_blacklist) return false;
      if (
        securityFilter === 'firewall' &&
        !tk.allowed_ips?.length &&
        !tk.allowed_asns?.length
      ) {
        return false;
      }
      if (securityFilter === 'webhook' && !tk.virtual_webhook_url) return false;
      if (securityFilter === 'polling' && Boolean(tk.virtual_webhook_url)) return false;

      if (q) {
        const bot = botMap.get(tk.bot_id);
        const haystack = [
          `#${tk.id}`,
          String(tk.id),
          tk.name,
          tk.comment ?? '',
          tk.token_prefix,
          tk.routing_group,
          tk.virtual_webhook_url,
          bot?.name ?? '',
          bot?.username ?? '',
          ...tk.allow_methods,
          ...tk.deny_methods,
          ...(tk.allowed_ips ?? []),
          ...(tk.allowed_asns ?? []).map((a) => `AS${a}`),
          ...tk.filter_command_prefixes,
          ...tk.filter_callback_prefixes,
        ]
          .join(' ')
          .toLowerCase();
        if (!haystack.includes(q)) return false;
      }
      return true;
    });

    list.sort((a, b) => {
      if (sortBy === 'name') {
        return a.name.localeCompare(b.name);
      }
      if (sortBy === 'last_used') {
        return (b.last_used_at ?? '').localeCompare(a.last_used_at ?? '');
      }
      if (sortBy === 'queue') {
        return b.pending_update_count - a.pending_update_count || b.id - a.id;
      }
      return b.id - a.id;
    });
    return list;
  }, [tokens, botMap, botFilter, searchQuery, statusFilter, modeFilter, securityFilter, sortBy]);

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
        comment: form.comment.trim(),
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
        comment: form.comment.trim(),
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
      {/* Header Row */}
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-on-surface">
            {t.tokens.title}
          </h1>
          <p className="mt-1 text-sm text-on-surface-variant">{t.tokens.subtitle}</p>
        </div>

        <Button
          variant="primary"
          disabled={bots.length === 0}
          onClick={openCreate}
        >
          <Plus className="h-4 w-4" />
          <span>{t.tokens.createButton}</span>
        </Button>
      </div>

      {/* M3 Search, Faceted Filters, Sort & View Toolbar */}
      <Card className="p-4 space-y-3.5">
        <div className="flex flex-col gap-3 lg:flex-row lg:items-center">
          {/* Search Input */}
          <div className="relative flex-1 min-w-0">
            <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-on-surface-variant" />
            <Input
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder={t.tokens.searchPlaceholder}
              aria-label={t.tokens.searchPlaceholder}
              className="pl-9 pr-9"
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery('')}
                aria-label={t.tokens.clearSearchAria}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded-none p-1 text-on-surface-variant hover:bg-surface-high hover:text-on-surface"
              >
                <X className="h-4 w-4" />
              </button>
            )}
          </div>

          {/* Segmented Status Chips */}
          <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Token status">
            {(
              [
                { id: 'all', label: t.tokens.statusAll, count: counts.all },
                { id: 'enabled', label: t.tokens.statusEnabled, count: counts.enabled },
                { id: 'disabled', label: t.tokens.statusDisabled, count: counts.disabled },
                { id: 'errors', label: t.tokens.statusErrors, count: counts.errors },
              ] as const
            ).map((chip) => {
              const active = statusFilter === chip.id;
              return (
                <button
                  key={chip.id}
                  type="button"
                  onClick={() => setStatusFilter(chip.id)}
                  aria-pressed={active}
                  className={`inline-flex min-h-[36px] items-center gap-1.5 rounded-none border px-3 py-1 text-xs font-medium transition ${
                    active
                      ? 'border-primary bg-primary-container text-on-primary-container font-semibold'
                      : 'border-outline-variant bg-surface-container text-on-surface-variant hover:bg-surface-high hover:text-on-surface'
                  }`}
                >
                  <span>{chip.label}</span>
                  <span
                    className={`rounded-none px-1.5 py-0.2 text-[10px] font-mono tabular-nums ${
                      active ? 'bg-surface-low/80 text-on-primary-container' : 'bg-surface-low text-on-surface-variant'
                    }`}
                  >
                    {chip.count}
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        {/* Facet Dropdowns, Sort, Showing Count & View Toggle */}
        <div className="flex flex-wrap items-center justify-between gap-2.5 border-t border-outline-variant/50 pt-3">
          <div className="grid flex-1 grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-4">
            <Select
              aria-label={t.tokens.filterByBotAria}
              value={botFilter}
              onChange={(e) => setBotFilter(e.target.value)}
            >
              <option value="">{t.tokens.allBots(tokens.length)}</option>
              {bots.map((b) => (
                <option key={b.id} value={b.id}>
                  #{b.id} {b.name}
                </option>
              ))}
            </Select>

            <Select
              aria-label={t.tokens.form.updateMode}
              value={modeFilter}
              onChange={(e) => setModeFilter(e.target.value)}
            >
              <option value="">{t.tokens.allModes}</option>
              <option value="fanout">fanout</option>
              <option value="sticky_chat">sticky_chat</option>
              <option value="round_robin">round_robin</option>
              <option value="none">none</option>
            </Select>

            <Select
              aria-label={t.tokens.allSecurity}
              value={securityFilter}
              onChange={(e) => setSecurityFilter(e.target.value)}
            >
              <option value="">{t.tokens.allSecurity}</option>
              <option value="auto_lock">{t.tokens.secAutoLock}</option>
              <option value="firewall">{t.tokens.secFirewall}</option>
              <option value="webhook">{t.tokens.secWebhook}</option>
              <option value="polling">{t.tokens.secPolling}</option>
            </Select>

            <Select
              aria-label="Sort tokens"
              value={sortBy}
              onChange={(e) => setSortBy(e.target.value as typeof sortBy)}
            >
              <option value="newest">{t.tokens.sortNewest}</option>
              <option value="name">{t.tokens.sortName}</option>
              <option value="last_used">{t.tokens.sortLastUsed}</option>
              <option value="queue">{t.tokens.sortQueue}</option>
            </Select>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <span className="text-xs font-medium text-on-surface-variant tabular-nums">
              {t.tokens.showingCount(visibleTokens.length, tokens.length)}
            </span>
            {hasActiveFilters && (
              <Button size="sm" variant="ghost" onClick={resetAllFilters}>
                {t.tokens.resetFilters}
              </Button>
            )}
            <div
              className="inline-flex rounded-none border border-outline-variant bg-surface-container p-0.5"
              role="group"
              aria-label="View mode"
            >
              <button
                type="button"
                onClick={() => setViewMode('cards')}
                aria-pressed={viewMode === 'cards'}
                title={t.tokens.viewCards}
                className={`inline-flex min-h-[32px] items-center gap-1 rounded-none px-2.5 py-1 text-xs font-medium transition ${
                  viewMode === 'cards'
                    ? 'bg-primary-container text-on-primary-container font-semibold'
                    : 'text-on-surface-variant hover:text-on-surface'
                }`}
              >
                <LayoutGrid className="h-3.5 w-3.5" />
                <span className="hidden sm:inline">{t.tokens.viewCards}</span>
              </button>
              <button
                type="button"
                onClick={() => setViewMode('table')}
                aria-pressed={viewMode === 'table'}
                title={t.tokens.viewTable}
                className={`inline-flex min-h-[32px] items-center gap-1 rounded-none px-2.5 py-1 text-xs font-medium transition ${
                  viewMode === 'table'
                    ? 'bg-primary-container text-on-primary-container font-semibold'
                    : 'text-on-surface-variant hover:text-on-surface'
                }`}
              >
                <List className="h-3.5 w-3.5" />
                <span className="hidden sm:inline">{t.tokens.viewTable}</span>
              </button>
            </div>
          </div>
        </div>
      </Card>

      {bots.length === 0 ? (
        <EmptyState
          icon={<KeyRound className="h-6 w-6 text-primary" />}
          title={t.tokens.noBotsTitle}
          description={t.tokens.noBotsDesc}
        />
      ) : tokens.length === 0 ? (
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
      ) : visibleTokens.length === 0 ? (
        <EmptyState
          icon={<Search className="h-6 w-6 text-primary" />}
          title={t.tokens.noMatchesTitle}
          description={t.tokens.noMatchesDesc}
          action={
            <Button variant="secondary" size="sm" onClick={resetAllFilters}>
              {t.tokens.resetFilters}
            </Button>
          }
        />
      ) : viewMode === 'table' ? (
        <Card className="overflow-hidden">
          <div className="overflow-x-auto">
            <table className="w-full min-w-[880px] border-collapse text-left text-xs">
              <thead>
                <tr className="border-b border-outline-variant/70 bg-surface-container text-[11px] font-semibold uppercase tracking-wider text-on-surface-variant">
                  <th className="px-4 py-3">{t.tokens.colToken}</th>
                  <th className="px-4 py-3">{t.tokens.colPolicy}</th>
                  <th className="px-4 py-3">{t.tokens.colRouting}</th>
                  <th className="px-4 py-3">{t.tokens.colActivity}</th>
                  <th className="px-4 py-3 text-right">{t.tokens.colActions}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-outline-variant/40">
                {visibleTokens.map((tk) => {
                  const bot = botMap.get(tk.bot_id);
                  const busy = busyId === tk.id;
                  return (
                    <tr key={tk.id} className="hover:bg-surface-container/60">
                      <td className="px-4 py-3 align-top">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="font-mono text-[11px] text-on-surface-variant">#{tk.id}</span>
                          <span className="font-semibold text-on-surface">{tk.name}</span>
                          <Badge tone={tk.enabled ? 'success' : 'danger'}>
                            {tk.enabled ? t.common.enabled : t.common.disabled}
                          </Badge>
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px]">
                          <code className="rounded-none bg-surface-container px-1.5 py-0.5 font-mono text-on-surface">
                            {tk.token_prefix}
                          </code>
                          {bot && <span className="text-primary font-medium">{bot.name}</span>}
                        </div>
                        {tk.comment && (
                          <div className="mt-1 max-w-[260px] text-[11px] text-on-surface-variant line-clamp-2">
                            {tk.comment}
                          </div>
                        )}
                      </td>
                      <td className="px-4 py-3 align-top space-y-1">
                        <div className="font-mono text-[11px] text-on-surface">
                          <span className="text-on-success-container">
                            {tk.allow_methods.join(', ') || t.common.none}
                          </span>
                          {tk.deny_methods.length > 0 && (
                            <span className="ml-2 text-on-error-container">
                              -{tk.deny_methods.join(', ')}
                            </span>
                          )}
                        </div>
                        <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-on-surface-variant">
                          <span className="tabular-nums">
                            {t.tokens.rateStats(tk.rate_limit_rps, tk.rate_limit_burst)}
                          </span>
                          {tk.auto_block_on_blacklist && <Badge tone="primary">Auto-Lock</Badge>}
                          {(tk.allowed_ips?.length > 0 || tk.allowed_asns?.length > 0) && (
                            <Badge tone="warning">
                              {tk.allowed_ips?.length ?? 0} IP / {tk.allowed_asns?.length ?? 0} ASN
                            </Badge>
                          )}
                        </div>
                      </td>
                      <td className="px-4 py-3 align-top space-y-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <Badge tone={updateModeTone(tk.update_mode)}>{tk.update_mode}</Badge>
                          {tk.routing_group && <Badge tone="neutral">{tk.routing_group}</Badge>}
                        </div>
                        <div className="max-w-[240px] truncate font-mono text-[11px] text-on-surface-variant">
                          {tk.virtual_webhook_url || (tk.allow_updates ? 'getUpdates polling' : t.tokens.updatesDisabled)}
                        </div>
                        {tk.last_webhook_error && (
                          <div className="max-w-[240px] truncate text-[11px] text-on-error-container">
                            {tk.last_webhook_error}
                          </div>
                        )}
                      </td>
                      <td className="px-4 py-3 align-top font-mono text-[11px] text-on-surface-variant tabular-nums">
                        <div>
                          {t.tokens.queuePrefix}{' '}
                          <strong className="text-on-surface">{tk.pending_update_count}</strong>
                        </div>
                        <div className="mt-1">{formatTimestamp(tk.last_used_at, lang)}</div>
                      </td>
                      <td className="px-4 py-3 align-top text-right">
                        <div className="inline-flex flex-wrap justify-end gap-1.5">
                          <Button size="sm" disabled={busy} onClick={() => handleToggle(tk)}>
                            {tk.enabled ? t.common.disable : t.common.enable}
                          </Button>
                          <Button size="sm" disabled={busy} onClick={() => openEdit(tk)} aria-label={t.common.edit}>
                            <Edit3 className="h-3.5 w-3.5" />
                          </Button>
                          <Button size="sm" disabled={busy} onClick={() => handleRotate(tk)} title={t.tokens.rotateTitle} aria-label={t.tokens.rotate}>
                            <RotateCw className="h-3.5 w-3.5 text-on-warning-container" />
                            <span>{t.tokens.rotate}</span>
                          </Button>
                          <Button size="sm" variant="danger" disabled={busy} onClick={() => setDeleteTarget(tk)} aria-label="Delete">
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Card>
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
            const hasFirewall =
              (tk.allowed_ips?.length ?? 0) > 0 || (tk.allowed_asns?.length ?? 0) > 0;

            return (
              <Card key={tk.id} className="p-5">
                {/* Card Header & Quick Action Bar */}
                <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between border-b border-outline-variant/50 pb-4">
                  <div className="space-y-1.5 min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono text-xs text-on-surface-variant">#{tk.id}</span>
                      <h3 className="text-base font-semibold text-on-surface">{tk.name}</h3>
                      <Badge tone={tk.enabled ? 'success' : 'danger'}>
                        {tk.enabled ? t.common.enabled : t.common.disabled}
                      </Badge>
                      <Badge tone={updateModeTone(tk.update_mode)}>{tk.update_mode}</Badge>
                      {tk.routing_group && (
                        <Badge tone="neutral">
                          {t.tokens.groupPrefix} {tk.routing_group}
                        </Badge>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2 text-xs text-on-surface-variant">
                      <code className="rounded-none border border-outline-variant/70 bg-surface-container px-2 py-0.5 font-mono text-[11px] text-on-surface">
                        {tk.token_prefix}
                      </code>
                      <CopyButton value={tk.token_prefix} size="sm" />
                      {bot && (
                        <span>
                          {t.tokens.botPrefix}{' '}
                          <span className="font-semibold text-primary">{bot.name}</span>
                          {bot.username ? ` (@${bot.username})` : ''}
                        </span>
                      )}
                    </div>
                    {tk.comment && (
                      <p className="text-xs text-on-surface-variant">{tk.comment}</p>
                    )}
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                    <Button size="sm" disabled={busy} onClick={() => handleToggle(tk)}>
                      {tk.enabled ? t.common.disable : t.common.enable}
                    </Button>
                    <Button size="sm" disabled={busy} onClick={() => openEdit(tk)}>
                      <Edit3 className="h-3.5 w-3.5" />
                      <span>{t.common.edit}</span>
                    </Button>
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => handleRotate(tk)}
                      title={t.tokens.rotateTitle}
                    >
                      <RotateCw className="h-3.5 w-3.5 text-on-warning-container" />
                      <span>{t.tokens.rotate}</span>
                    </Button>
                    <Button
                      size="sm"
                      variant="danger"
                      disabled={busy}
                      onClick={() => setDeleteTarget(tk)}
                      aria-label={t.tokens.deleteSubmit}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                </div>

                {/* Metadata Telemetry Strip */}
                <div className="mt-3.5 flex flex-wrap items-center gap-2 text-xs">
                  <span className="rounded-none bg-surface-container px-2.5 py-1 font-mono text-[11px] text-on-surface tabular-nums">
                    {t.tokens.rateStats(tk.rate_limit_rps, tk.rate_limit_burst)}
                  </span>
                  <span className="rounded-none bg-surface-container px-2.5 py-1 text-[11px] text-on-surface-variant">
                    {t.tokens.filesLabel}{' '}
                    <strong className={tk.allow_file_download ? 'text-on-success-container' : 'text-on-surface'}>
                      {tk.allow_file_download ? t.common.yes : t.common.no}
                    </strong>
                  </span>
                  {tk.auto_block_on_blacklist && (
                    <Badge tone="primary">
                      <ShieldCheck className="h-3 w-3" />
                      <span>{t.tokens.secAutoLock}</span>
                    </Badge>
                  )}
                  {hasFirewall && (
                    <Badge tone="warning">
                      {tk.allowed_ips?.length > 0 ? `${tk.allowed_ips.length} IP` : ''}
                      {tk.allowed_ips?.length > 0 && tk.allowed_asns?.length > 0 ? ' / ' : ''}
                      {tk.allowed_asns?.length > 0 ? `${tk.allowed_asns.length} ASN` : ''}
                    </Badge>
                  )}
                  <Badge tone={tk.pending_update_count > 0 ? 'warning' : 'neutral'}>
                    {t.tokens.queuePrefix} {tk.pending_update_count}
                  </Badge>
                  <span className="ml-auto text-[11px] text-on-surface-variant">
                    {t.tokens.lastUsed} {formatTimestamp(tk.last_used_at, lang)}
                  </span>
                </div>

                {/* Two-Column Tonal Rules Details */}
                <div className="mt-3.5 grid grid-cols-1 gap-3 md:grid-cols-2 text-xs">
                  <div className="rounded-none bg-surface-container/70 p-3 space-y-1.5">
                    <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-on-surface-variant">
                      <Shield className="h-3.5 w-3.5 text-on-success-container" />
                      <span>{t.tokens.rbacTitle}</span>
                    </div>
                    <div className="text-on-surface">
                      <span className="text-on-surface-variant">{t.tokens.allowLabel} </span>
                      <code className="font-mono text-[11px] text-on-success-container">
                        {tk.allow_methods.length ? tk.allow_methods.join(', ') : t.common.none}
                      </code>
                    </div>
                    {tk.deny_methods.length > 0 && (
                      <div className="text-on-surface">
                        <span className="text-on-surface-variant">{t.tokens.denyLabel} </span>
                        <code className="font-mono text-[11px] text-on-error-container">
                          {tk.deny_methods.join(', ')}
                        </code>
                      </div>
                    )}
                    {tk.allowed_chat_ids.length > 0 && (
                      <div className="text-on-surface">
                        <span className="text-on-surface-variant">{t.tokens.chatsLabel} </span>
                        <code className="font-mono text-[11px]">
                          {tk.allowed_chat_ids.join(', ')}
                        </code>
                      </div>
                    )}
                    {tk.allowed_ips?.length > 0 && (
                      <div className="text-on-surface">
                        <span className="text-on-surface-variant">IP/CIDR: </span>
                        <code className="font-mono text-[11px]">{tk.allowed_ips.join(', ')}</code>
                      </div>
                    )}
                    {tk.allowed_asns?.length > 0 && (
                      <div className="text-on-surface">
                        <span className="text-on-surface-variant">ASN: </span>
                        <code className="font-mono text-[11px]">
                          {tk.allowed_asns.map((a) => `AS${a}`).join(', ')}
                        </code>
                      </div>
                    )}
                  </div>

                  <div className="rounded-none bg-surface-container/70 p-3 space-y-1.5">
                    <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-on-surface-variant">
                      <Webhook className="h-3.5 w-3.5 text-primary" />
                      <span>{t.tokens.deliveryTitle}</span>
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
                        {tk.allow_updates ? (
                          <>
                            {t.tokens.pollingModeBefore}{' '}
                            <code className="font-mono">getUpdates</code>{' '}
                            {t.tokens.pollingModeAfter}
                          </>
                        ) : (
                          t.tokens.updatesDisabled
                        )}
                      </div>
                    )}

                    {tk.allow_updates && (
                      !hasFilters ? (
                        <div className="text-[11px] text-on-surface-variant">
                          <Filter className="mr-1 inline h-3 w-3" />
                          {t.tokens.allUpdatesAndChats}
                        </div>
                      ) : (
                        <div className="space-y-0.5 font-mono text-[11px] text-on-surface">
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
                              {t.tokens.filterCmdsPrefix} {tk.filter_command_prefixes.join(', ')}
                            </div>
                          )}
                          {tk.filter_callback_prefixes.length > 0 && (
                            <div>
                              {t.tokens.filterCbPrefix} {tk.filter_callback_prefixes.join(', ')}
                            </div>
                          )}
                        </div>
                      )
                    )}
                  </div>
                </div>

                {tk.last_webhook_error && (
                  <div className="mt-3 flex items-start gap-2 rounded-none border border-on-error-container/25 bg-error-container px-3.5 py-2.5 text-xs text-on-error-container">
                    <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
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
                    className={`rounded-none border p-2.5 text-left transition-colors ${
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
              <div className="rounded-none border border-primary/25 bg-primary-container px-3 py-2 text-xs text-on-primary-container">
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

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-outline-variant/70 pt-4">
            <Button
              type="button"
              disabled={submitting || (editingToken ? busyId === editingToken.id : false)}
              onClick={async () => {
                if (!editingToken) return;
                const target = editingToken;
                setEditingToken(null);
                await handleRotate(target);
              }}
              title={t.tokens.rotateTitle}
            >
              <RotateCw className="h-3.5 w-3.5 text-on-warning-container" />
              <span>{t.tokens.rotate}</span>
            </Button>
            <div className="flex justify-end gap-2">
              <Button type="button" onClick={() => setEditingToken(null)}>
                {t.common.cancel}
              </Button>
              <Button type="submit" variant="primary" disabled={submitting}>
                {submitting ? t.common.saving : t.common.saveChanges}
              </Button>
            </div>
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
        regenerating={
          revealState ? busyId === revealState.dto.token.id : false
        }
        onRegenerate={
          revealState
            ? () => {
                void handleRotate(revealState.dto.token);
              }
            : undefined
        }
        onEnable={
          revealState && !revealState.dto.token.enabled
            ? async () => {
                const tok = revealState.dto.token;
                setBusyId(tok.id);
                try {
                  await api.updateToken(tok.id, { enabled: true });
                  setRevealState((prev) =>
                    prev
                      ? {
                          ...prev,
                          dto: {
                            ...prev.dto,
                            token: { ...prev.dto.token, enabled: true },
                          },
                        }
                      : null,
                  );
                  onNotify(t.tokens.toasts.toggled(tok.name, false));
                  await onReload();
                } catch (err) {
                  onNotify(
                    err instanceof ApiError
                      ? err.message
                      : t.tokens.toasts.toggleFailed,
                    'danger',
                  );
                } finally {
                  setBusyId(null);
                }
              }
            : undefined
        }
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
          <div className="flex gap-1.5">
            <Input
              value={form.name}
              onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
              placeholder="glowing-nijika"
              required
            />
            <Button
              type="button"
              variant="secondary"
              onClick={() => setForm((f) => ({ ...f, name: generateBocchiTokenName() }))}
              title={t.tokens.form.randomizeName}
              aria-label={t.tokens.form.randomizeName}
              className="shrink-0 px-3"
            >
              <Dices className="h-4 w-4 text-primary" />
            </Button>
          </div>
        </Field>
      </div>

      <Field label={t.tokens.form.tokenComment}>
        <Input
          value={form.comment}
          onChange={(e) => setForm((f) => ({ ...f, comment: e.target.value }))}
          placeholder={t.tokens.form.tokenCommentPlaceholder}
          maxLength={280}
        />
      </Field>

      {/* RBAC & Rate Limit */}
      <div className="rounded-none border border-outline-variant/70 bg-surface-container/60 p-3.5 space-y-3">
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
              placeholder="logOut, close, setWebhook, getWebhookInfo"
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
          <label className="flex items-start gap-2.5 rounded-none border border-outline-variant/70 bg-surface-container/60 p-3 text-xs text-on-surface cursor-pointer">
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
      <div className="rounded-none border border-outline-variant/70 bg-surface-container/60 p-3.5 space-y-3">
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
        <div className="rounded-none border border-outline-variant/70 bg-surface-container/60 p-3.5 space-y-3">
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
