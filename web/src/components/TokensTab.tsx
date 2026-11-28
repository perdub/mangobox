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
import { TOKEN_PRESETS, type PresetKey, type TokenPresetConfig } from '../presets';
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

function updateModeTone(mode: UpdateMode): BadgeTone {
  switch (mode) {
    case 'fanout':
      return 'sky';
    case 'sticky_chat':
      return 'pink';
    case 'round_robin':
      return 'mango';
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

function fromToken(t: TokenPublicDto): TokenFormState {
  return {
    bot_id: t.bot_id,
    name: t.name,
    allow_methods: t.allow_methods.join(', '),
    deny_methods: t.deny_methods.join(', '),
    allowed_chat_ids: t.allowed_chat_ids.join(', '),
    allow_file_download: t.allow_file_download,
    rate_limit_rps: t.rate_limit_rps,
    rate_limit_burst: t.rate_limit_burst,
    allow_updates: t.allow_updates,
    update_mode: t.update_mode,
    routing_group: t.routing_group,
    filter_update_types: t.filter_update_types.join(', '),
    filter_chat_ids: t.filter_chat_ids.join(', '),
    filter_user_ids: t.filter_user_ids.join(', '),
    filter_command_prefixes: t.filter_command_prefixes.join(', '),
    filter_callback_prefixes: t.filter_callback_prefixes.join(', '),
    virtual_webhook_url: t.virtual_webhook_url,
    virtual_webhook_secret: '',
    virtual_webhook_allowed_updates: t.virtual_webhook_allowed_updates.join(', '),
    enabled: t.enabled,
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
  const [botFilter, setBotFilter] = useState<string>('');
  const [createOpen, setCreateOpen] = useState(false);
  const [presetKey, setPresetKey] = useState<PresetKey>('main_full');
  const [form, setForm] = useState<TokenFormState>(() =>
    fromPreset(TOKEN_PRESETS[0], bots[0]?.id ?? ''),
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
    ? tokens.filter((t) => t.bot_id === Number(botFilter))
    : tokens;

  function openCreate() {
    const defaultBotId = botFilter ? Number(botFilter) : (bots[0]?.id ?? '');
    const initialPreset = TOKEN_PRESETS[0];
    setPresetKey(initialPreset.key);
    setForm(fromPreset(initialPreset, defaultBotId));
    setCreateOpen(true);
  }

  function applyPreset(key: PresetKey) {
    setPresetKey(key);
    const preset = TOKEN_PRESETS.find((p) => p.key === key) ?? TOKEN_PRESETS[0];
    setForm((prev) => fromPreset(preset, prev.bot_id || (bots[0]?.id ?? '')));
  }

  function openEdit(t: TokenPublicDto) {
    setEditingToken(t);
    setForm(fromToken(t));
  }

  async function handleCreateSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (form.bot_id === '') {
      onNotify('Select a bot first.', 'danger');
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
        allow_file_download: form.allow_file_download,
        rate_limit_rps: Number(form.rate_limit_rps) || 20,
        rate_limit_burst: Number(form.rate_limit_burst) || 40,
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
      onNotify(err instanceof ApiError ? err.message : 'Failed to create token.', 'danger');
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
        allow_file_download: form.allow_file_download,
        rate_limit_rps: Number(form.rate_limit_rps) || 20,
        rate_limit_burst: Number(form.rate_limit_burst) || 40,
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
      onNotify('Virtual token updated.');
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Update failed.', 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  async function handleToggle(t: TokenPublicDto) {
    setBusyId(t.id);
    try {
      await api.updateToken(t.id, { enabled: !t.enabled });
      onNotify(`${t.name} ${t.enabled ? 'disabled' : 'enabled'}.`);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Toggle failed.', 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleRotate(t: TokenPublicDto) {
    setBusyId(t.id);
    try {
      const dto = await api.rotateToken(t.id);
      setRevealState({ dto, mode: 'rotate' });
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Rotate failed.', 'danger');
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
      onNotify('Virtual token deleted.');
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Delete failed.', 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  const activePreset = TOKEN_PRESETS.find((p) => p.key === presetKey);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-white">Virtual Tokens &amp; Routing</h2>
          <p className="text-xs text-slate-400">
            Per-service RBAC, rate limits, update routing modes, and virtual webhook status
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="w-52">
            <Select
              aria-label="Filter tokens by bot"
              value={botFilter}
              onChange={(e) => setBotFilter(e.target.value)}
              className="py-1.5 text-xs"
            >
              <option value="">All Bots ({tokens.length})</option>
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
            Create Virtual Token
          </Button>
        </div>
      </div>

      {bots.length === 0 ? (
        <EmptyState
          icon={<KeyRound className="h-6 w-6 text-[#F472B6]" />}
          title="Add a Bot first"
          description="Virtual Tokens belong to a Telegram Bot. Add a bot in the Bots tab before creating tokens."
        />
      ) : visibleTokens.length === 0 ? (
        <EmptyState
          icon={<KeyRound className="h-6 w-6 text-[#F472B6]" />}
          title="No virtual tokens yet"
          description="Create scoped Virtual Tokens using presets for main bots, sticky_chat workers, dev laptops, or alerts."
          action={
            <Button variant="primary" size="sm" onClick={openCreate}>
              <Plus className="h-4 w-4" />
              Create Virtual Token
            </Button>
          }
        />
      ) : (
        <div className="grid grid-cols-1 gap-4">
          {visibleTokens.map((t) => {
            const bot = botMap.get(t.bot_id);
            const busy = busyId === t.id;
            const hasFilters =
              t.filter_update_types.length > 0 ||
              t.filter_chat_ids.length > 0 ||
              t.filter_user_ids.length > 0 ||
              t.filter_command_prefixes.length > 0 ||
              t.filter_callback_prefixes.length > 0;

            return (
              <Card key={t.id} className="p-4">
                <div className="flex flex-col gap-4 lg:flex-row lg:items-start lg:justify-between">
                  <div className="space-y-3 min-w-0 flex-1">
                    {/* Header Row */}
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono text-xs text-slate-500">#{t.id}</span>
                      <h3 className="text-sm font-semibold text-white">{t.name}</h3>
                      <code className="rounded border border-[#22283A] bg-[#0B0D14] px-1.5 py-0.5 font-mono text-[11px] text-slate-300">
                        {t.token_prefix}…
                      </code>
                      <Badge tone={t.enabled ? 'success' : 'danger'}>
                        {t.enabled ? 'Enabled' : 'Disabled'}
                      </Badge>
                      <Badge tone={updateModeTone(t.update_mode)}>
                        {t.update_mode}
                      </Badge>
                      {t.routing_group && (
                        <Badge tone="neutral">group: {t.routing_group}</Badge>
                      )}
                      {bot && (
                        <span className="text-xs text-slate-400">
                          Bot:{' '}
                          <span className="font-medium text-[#38BDF8]">
                            {bot.name}
                          </span>
                        </span>
                      )}
                    </div>

                    {/* Policy & Routing Grid */}
                    <div className="grid grid-cols-1 gap-2.5 md:grid-cols-3 text-xs">
                      {/* RBAC */}
                      <div className="rounded-lg border border-[#22283A] bg-[#0B0D14] p-2.5 space-y-1">
                        <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                          <Shield className="h-3 w-3 text-[#34D399]" />
                          RBAC &amp; Rate Limit
                        </div>
                        <div className="text-slate-300">
                          Allow:{' '}
                          <code className="font-mono text-[11px] text-[#34D399]">
                            {t.allow_methods.length ? t.allow_methods.join(', ') : 'none'}
                          </code>
                        </div>
                        {t.deny_methods.length > 0 && (
                          <div className="text-slate-300">
                            Deny:{' '}
                            <code className="font-mono text-[11px] text-[#FB7185]">
                              {t.deny_methods.join(', ')}
                            </code>
                          </div>
                        )}
                        {t.allowed_chat_ids.length > 0 && (
                          <div className="text-slate-300">
                            Chats:{' '}
                            <code className="font-mono text-[11px] text-slate-200">
                              {t.allowed_chat_ids.join(', ')}
                            </code>
                          </div>
                        )}
                        <div className="flex flex-wrap items-center gap-2 pt-0.5 text-[11px] text-slate-400 tabular-nums">
                          <span>
                            {t.rate_limit_rps} rps / {t.rate_limit_burst} burst
                          </span>
                          <span>•</span>
                          <span>
                            files:{' '}
                            <strong
                              className={
                                t.allow_file_download ? 'text-[#34D399]' : 'text-slate-500'
                              }
                            >
                              {t.allow_file_download ? 'yes' : 'no'}
                            </strong>
                          </span>
                        </div>
                      </div>

                      {/* Update Filters */}
                      <div className="rounded-lg border border-[#22283A] bg-[#0B0D14] p-2.5 space-y-1">
                        <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                          <Filter className="h-3 w-3 text-[#F59E0B]" />
                          Update Filters
                        </div>
                        {!t.allow_updates ? (
                          <div className="text-slate-500">Updates disabled (send-only)</div>
                        ) : !hasFilters ? (
                          <div className="text-slate-400">All update types &amp; chats</div>
                        ) : (
                          <div className="space-y-0.5 text-[11px] text-slate-300 font-mono">
                            {t.filter_update_types.length > 0 && (
                              <div>types: {t.filter_update_types.join(', ')}</div>
                            )}
                            {t.filter_chat_ids.length > 0 && (
                              <div>chats: {t.filter_chat_ids.join(', ')}</div>
                            )}
                            {t.filter_user_ids.length > 0 && (
                              <div>users: {t.filter_user_ids.join(', ')}</div>
                            )}
                            {t.filter_command_prefixes.length > 0 && (
                              <div>cmds: {t.filter_command_prefixes.join(', ')}</div>
                            )}
                            {t.filter_callback_prefixes.length > 0 && (
                              <div>cb: {t.filter_callback_prefixes.join(', ')}</div>
                            )}
                          </div>
                        )}
                      </div>

                      {/* Virtual Webhook / Queue */}
                      <div className="rounded-lg border border-[#22283A] bg-[#0B0D14] p-2.5 space-y-1">
                        <div className="flex items-center justify-between gap-2">
                          <span className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                            <Webhook className="h-3 w-3 text-[#F472B6]" />
                            Delivery &amp; Queue
                          </span>
                          <Badge tone={t.pending_update_count > 0 ? 'mango' : 'neutral'}>
                            queue: {t.pending_update_count}
                          </Badge>
                        </div>
                        {t.virtual_webhook_url ? (
                          <div className="space-y-0.5">
                            <div className="truncate font-mono text-[11px] text-[#38BDF8]">
                              {t.virtual_webhook_url}
                            </div>
                            <div className="text-[11px] text-slate-400">
                              secret: {t.virtual_webhook_has_secret ? 'configured' : 'none'}
                            </div>
                          </div>
                        ) : (
                          <div className="text-[11px] text-slate-400">
                            Mode: Virtual <code className="font-mono">getUpdates</code> polling
                          </div>
                        )}
                        <div className="text-[11px] text-slate-500">
                          Last used: {formatTimestamp(t.last_used_at)}
                        </div>
                      </div>
                    </div>

                    {t.last_webhook_error && (
                      <div className="flex items-start gap-2 rounded-lg border border-[#FB7185]/35 bg-[#FB7185]/10 px-3 py-2 text-xs text-[#FB7185]">
                        <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                        <div className="min-w-0">
                          <span className="font-semibold">Webhook error</span>{' '}
                          {t.last_webhook_error_at && (
                            <span className="text-[11px] opacity-80">
                              ({formatTimestamp(t.last_webhook_error_at)})
                            </span>
                          )}
                          : <span className="font-mono break-all">{t.last_webhook_error}</span>
                        </div>
                      </div>
                    )}
                  </div>

                  {/* Actions */}
                  <div className="flex flex-wrap items-center gap-2 lg:flex-col lg:items-end">
                    <div className="flex flex-wrap gap-2">
                      <Button size="sm" disabled={busy} onClick={() => handleToggle(t)}>
                        {t.enabled ? 'Disable' : 'Enable'}
                      </Button>
                      <Button size="sm" disabled={busy} onClick={() => openEdit(t)}>
                        <Edit3 className="h-3.5 w-3.5" />
                        Edit
                      </Button>
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={() => handleRotate(t)}
                        title="Generate a new plain_token and invalidate the old one"
                      >
                        <RotateCw className="h-3.5 w-3.5 text-[#F59E0B]" />
                        Rotate
                      </Button>
                      <Button
                        size="sm"
                        variant="danger"
                        disabled={busy}
                        onClick={() => setDeleteTarget(t)}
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
        title="Create Virtual Token"
        subtitle="Start from a curated preset or customize RBAC, rate limits, and update routing."
      >
        <form onSubmit={handleCreateSubmit} className="space-y-5">
          {/* Preset Picker */}
          <div className="space-y-2">
            <span className="block text-xs font-medium text-slate-300">Preset</span>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
              {TOKEN_PRESETS.map((p) => {
                const selected = presetKey === p.key;
                return (
                  <button
                    key={p.key}
                    type="button"
                    onClick={() => applyPreset(p.key)}
                    className={`rounded-lg border p-2.5 text-left transition-colors ${
                      selected
                        ? 'border-[#38BDF8] bg-[#38BDF8]/10'
                        : 'border-[#22283A] bg-[#0B0D14] hover:border-[#34405E]'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1">
                      <span className="text-xs font-semibold text-white">{p.label}</span>
                    </div>
                    <p className="mt-1 text-[11px] text-slate-400 leading-snug">
                      {p.tagline}
                    </p>
                  </button>
                );
              })}
            </div>
            {activePreset?.hint && (
              <div className="rounded-lg border border-[#38BDF8]/30 bg-[#38BDF8]/10 px-3 py-2 text-xs text-[#38BDF8]">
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

          <div className="flex justify-end gap-2 border-t border-[#22283A] pt-4">
            <Button type="button" onClick={() => setCreateOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? (
                <>
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                  Creating…
                </>
              ) : (
                'Create Token'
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
        title={`Edit Virtual Token: ${editingToken?.name ?? ''}`}
      >
        <form onSubmit={handleEditSubmit} className="space-y-5">
          <TokenFormFields
            form={form}
            setForm={setForm}
            bots={bots}
            isEdit
          />

          <div className="flex justify-end gap-2 border-t border-[#22283A] pt-4">
            <Button type="button" onClick={() => setEditingToken(null)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? 'Saving…' : 'Save Changes'}
            </Button>
          </div>
        </form>
      </Modal>

      {/* Delete Confirm */}
      <Modal
        open={Boolean(deleteTarget)}
        onClose={() => setDeleteTarget(null)}
        title="Delete Virtual Token"
      >
        <div className="space-y-4">
          <p className="text-sm text-slate-300">
            Delete virtual token <strong className="text-white">{deleteTarget?.name}</strong> (
            <code className="font-mono text-xs">{deleteTarget?.token_prefix}…</code>)? Any
            client using this token will immediately receive 401 errors.
          </p>
          <div className="flex justify-end gap-2">
            <Button type="button" onClick={() => setDeleteTarget(null)}>
              Cancel
            </Button>
            <Button
              type="button"
              variant="danger"
              disabled={submitting}
              onClick={handleDelete}
            >
              {submitting ? 'Deleting…' : 'Delete Token'}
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
  return (
    <div className="space-y-4">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label="Target Bot">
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

        <Field label="Token Name">
          <Input
            value={form.name}
            onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
            placeholder="worker-replica-1"
            required
          />
        </Field>
      </div>

      {/* RBAC & Rate Limit */}
      <div className="rounded-lg border border-[#22283A] bg-[#0B0D14]/60 p-3.5 space-y-3">
        <div className="text-xs font-semibold uppercase tracking-wider text-[#34D399]">
          Method RBAC &amp; Rate Limits
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label="Allow Methods (comma-separated)" hint="Use * for all methods">
            <Input
              value={form.allow_methods}
              onChange={(e) =>
                setForm((f) => ({ ...f, allow_methods: e.target.value }))
              }
              placeholder="*, or sendMessage, editMessageText"
            />
          </Field>
          <Field label="Deny Methods (comma-separated)">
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
          <Field label="Allowed Chat IDs (outbound)" hint="Empty = any chat">
            <Input
              value={form.allowed_chat_ids}
              onChange={(e) =>
                setForm((f) => ({ ...f, allowed_chat_ids: e.target.value }))
              }
              placeholder="-100123456, 987654"
            />
          </Field>
          <Field label="Rate Limit (RPS)">
            <Input
              type="number"
              min={1}
              value={form.rate_limit_rps}
              onChange={(e) =>
                setForm((f) => ({ ...f, rate_limit_rps: Number(e.target.value) }))
              }
            />
          </Field>
          <Field label="Rate Limit Burst">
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
          <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
            <input
              type="checkbox"
              checked={form.allow_file_download}
              onChange={(e) =>
                setForm((f) => ({ ...f, allow_file_download: e.target.checked }))
              }
              className="accent-[#34D399]"
            />
            Allow file downloads (/file/bot...)
          </label>
          <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
            <input
              type="checkbox"
              checked={form.enabled}
              onChange={(e) =>
                setForm((f) => ({ ...f, enabled: e.target.checked }))
              }
              className="accent-[#34D399]"
            />
            Token Enabled
          </label>
        </div>
      </div>

      {/* Routing & Filters */}
      <div className="rounded-lg border border-[#22283A] bg-[#0B0D14]/60 p-3.5 space-y-3">
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold uppercase tracking-wider text-[#38BDF8]">
            Update Routing &amp; Filters
          </span>
          <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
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
              className="accent-[#38BDF8]"
            />
            Receive Updates
          </label>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label="Update Mode">
            <Select
              value={form.update_mode}
              onChange={(e) =>
                setForm((f) => ({ ...f, update_mode: e.target.value as UpdateMode }))
              }
            >
              <option value="fanout">fanout (every matching token gets a copy)</option>
              <option value="sticky_chat">sticky_chat (consistent hash by chat_id)</option>
              <option value="round_robin">round_robin (balance across group)</option>
              <option value="none">none (send-only)</option>
            </Select>
          </Field>
          <Field
            label="Routing Group"
            hint="Tokens sharing a routing_group share round_robin / sticky_chat distribution"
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
          <Field label="Filter Update Types" hint="e.g. message, callback_query">
            <Input
              value={form.filter_update_types}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_update_types: e.target.value }))
              }
              placeholder="message, callback_query"
            />
          </Field>
          <Field label="Filter Chat IDs" hint="Comma-separated integers">
            <Input
              value={form.filter_chat_ids}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_chat_ids: e.target.value }))
              }
              placeholder="-100123456"
            />
          </Field>
          <Field label="Filter User IDs" hint="Comma-separated Telegram user IDs">
            <Input
              value={form.filter_user_ids}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_user_ids: e.target.value }))
              }
              placeholder="123456789"
            />
          </Field>
          <Field label="Filter Command Prefixes" hint="e.g. /pay, /dev">
            <Input
              value={form.filter_command_prefixes}
              onChange={(e) =>
                setForm((f) => ({ ...f, filter_command_prefixes: e.target.value }))
              }
              placeholder="/start, /help"
            />
          </Field>
          <Field label="Filter Callback Prefixes" hint="e.g. pay:, order:">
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
        <div className="rounded-lg border border-[#22283A] bg-[#0B0D14]/60 p-3.5 space-y-3">
          <div className="text-xs font-semibold uppercase tracking-wider text-[#F472B6]">
            Virtual Webhook Override
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Field label="Virtual Webhook URL" hint="Clear to switch back to getUpdates polling">
              <Input
                value={form.virtual_webhook_url}
                onChange={(e) =>
                  setForm((f) => ({ ...f, virtual_webhook_url: e.target.value }))
                }
                placeholder="https://service.internal/tg/webhook"
              />
            </Field>
            <Field label="Webhook Secret Token (optional)" hint="Leave blank to keep existing">
              <Input
                type="password"
                value={form.virtual_webhook_secret}
                onChange={(e) =>
                  setForm((f) => ({ ...f, virtual_webhook_secret: e.target.value }))
                }
                placeholder="Leave blank to keep unchanged"
              />
            </Field>
          </div>
          <Field label="Allowed Updates (comma-separated)">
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
