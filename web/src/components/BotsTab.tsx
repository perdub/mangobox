import React, { useState } from 'react';
import {
  Bot,
  CloudOff,
  Edit3,
  Plus,
  RefreshCw,
  Trash2,
  Webhook,
} from 'lucide-react';
import { api, ApiError } from '../api';
import type { BotPublicDto, IngressMode } from '../types';
import { formatTimestamp } from '../utils/format';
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
} from './ui';

const INGRESS_LABELS: Record<IngressMode, { label: string; tone: 'sky' | 'pink' | 'mango' }> = {
  managed_polling: { label: 'Managed Polling', tone: 'sky' },
  managed_webhook: { label: 'Managed Webhook', tone: 'pink' },
  passthrough: { label: 'Passthrough', tone: 'mango' },
};

export function BotsTab({
  bots,
  onReload,
  onNotify,
}: {
  bots: BotPublicDto[];
  onReload: () => Promise<void>;
  onNotify: (msg: string, tone?: 'success' | 'danger') => void;
}) {
  const [addOpen, setAddOpen] = useState(false);
  const [editBot, setEditBot] = useState<BotPublicDto | null>(null);
  const [deleteBot, setDeleteBot] = useState<BotPublicDto | null>(null);
  const [busyId, setBusyId] = useState<number | null>(null);

  // Add Bot form
  const [realToken, setRealToken] = useState('');
  const [botName, setBotName] = useState('');
  const [logoutCloud, setLogoutCloud] = useState(false);
  const [ingressMode, setIngressMode] = useState<IngressMode>('managed_polling');
  const [submitting, setSubmitting] = useState(false);

  // Edit Bot form
  const [editName, setEditName] = useState('');
  const [editToken, setEditToken] = useState('');
  const [editIngress, setEditIngress] = useState<IngressMode>('managed_polling');

  async function handleAddSubmit(e: React.FormEvent) {
    e.preventDefault();
    setSubmitting(true);
    try {
      await api.createBot({
        real_token: realToken.trim(),
        name: botName.trim() || undefined,
        logout_cloud: logoutCloud,
        ingress_mode: ingressMode,
      });
      setAddOpen(false);
      setRealToken('');
      setBotName('');
      setLogoutCloud(false);
      setIngressMode('managed_polling');
      onNotify('Bot added successfully.');
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Failed to create bot.', 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  function openEdit(bot: BotPublicDto) {
    setEditBot(bot);
    setEditName(bot.name);
    setEditToken('');
    setEditIngress(bot.ingress_mode);
  }

  async function handleEditSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!editBot) return;
    setSubmitting(true);
    try {
      await api.updateBot(editBot.id, {
        name: editName.trim() || undefined,
        real_token: editToken.trim() || undefined,
        ingress_mode: editIngress,
      });
      setEditBot(null);
      onNotify('Bot updated.');
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Failed to update bot.', 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  async function handleToggleEnabled(bot: BotPublicDto) {
    setBusyId(bot.id);
    try {
      await api.updateBot(bot.id, { enabled: !bot.enabled });
      onNotify(`${bot.name} ${bot.enabled ? 'disabled' : 'enabled'}.`);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Toggle failed.', 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleChangeIngress(bot: BotPublicDto, mode: IngressMode) {
    setBusyId(bot.id);
    try {
      await api.updateBot(bot.id, { ingress_mode: mode });
      onNotify(`Ingress mode updated to ${mode}.`);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Ingress update failed.', 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleSyncWebhook(bot: BotPublicDto) {
    setBusyId(bot.id);
    try {
      await api.syncWebhook(bot.id);
      onNotify(`Synced webhook / ingress for @${bot.username || bot.name}.`);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Sync webhook failed.', 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleLogoutCloud(bot: BotPublicDto) {
    setBusyId(bot.id);
    try {
      await api.logoutCloud(bot.id);
      onNotify(`Logged out @${bot.username || bot.name} from cloud Bot API.`);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Cloud logOut failed.', 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleConfirmDelete() {
    if (!deleteBot) return;
    setSubmitting(true);
    try {
      await api.deleteBot(deleteBot.id);
      setDeleteBot(null);
      onNotify('Bot deleted.');
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : 'Delete failed.', 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-white">Telegram Bots</h2>
          <p className="text-xs text-slate-400">
            Manage upstream real bot tokens, ingress mode (polling vs webhook), and cloud migration
          </p>
        </div>
        <Button variant="primary" size="sm" onClick={() => setAddOpen(true)}>
          <Plus className="h-4 w-4" />
          Add Bot
        </Button>
      </div>

      {bots.length === 0 ? (
        <EmptyState
          icon={<Bot className="h-6 w-6 text-[#38BDF8]" />}
          title="No bots configured"
          description="Register your first Telegram bot token from @BotFather to start issuing Virtual Tokens."
          action={
            <Button variant="primary" size="sm" onClick={() => setAddOpen(true)}>
              <Plus className="h-4 w-4" />
              Add Bot
            </Button>
          }
        />
      ) : (
        <div className="grid grid-cols-1 gap-4">
          {bots.map((bot) => {
            const ingressMeta = INGRESS_LABELS[bot.ingress_mode];
            const isBusy = busyId === bot.id;
            return (
              <Card key={bot.id} className="p-4">
                <div className="flex flex-col gap-4 lg:flex-row lg:items-center lg:justify-between">
                  <div className="space-y-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono text-xs text-slate-500">#{bot.id}</span>
                      <h3 className="text-sm font-semibold text-white">{bot.name}</h3>
                      {bot.username && (
                        <span className="font-mono text-xs text-[#38BDF8]">@{bot.username}</span>
                      )}
                      <Badge tone={bot.enabled ? 'success' : 'danger'}>
                        {bot.enabled ? 'Enabled' : 'Disabled'}
                      </Badge>
                      <Badge tone={ingressMeta.tone}>{ingressMeta.label}</Badge>
                    </div>

                    <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 text-xs text-slate-400">
                      <span>
                        TG ID:{' '}
                        <code className="font-mono text-slate-200">{bot.tg_bot_id}</code>
                      </span>
                      <span>
                        Token:{' '}
                        <code className="font-mono text-slate-200">{bot.real_token_masked}</code>
                      </span>
                      <span>
                        Offset:{' '}
                        <code className="font-mono text-slate-200 tabular-nums">
                          {bot.last_update_offset}
                        </code>
                      </span>
                      <span>Updated: {formatTimestamp(bot.updated_at)}</span>
                    </div>

                    <div className="flex flex-wrap items-center gap-2 text-xs">
                      <span className="text-slate-500">Webhook Ingress URL:</span>
                      <code className="rounded border border-[#22283A] bg-[#0B0D14] px-2 py-0.5 font-mono text-[11px] text-slate-300">
                        {bot.webhook_url}
                      </code>
                      <CopyButton value={bot.webhook_url} label="Copy" />
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    <div className="w-44">
                      <Select
                        aria-label={`Ingress mode for ${bot.name}`}
                        value={bot.ingress_mode}
                        disabled={isBusy}
                        onChange={(e) =>
                          handleChangeIngress(bot, e.target.value as IngressMode)
                        }
                        className="py-1.5 text-xs"
                      >
                        <option value="managed_polling">managed_polling</option>
                        <option value="managed_webhook">managed_webhook</option>
                        <option value="passthrough">passthrough</option>
                      </Select>
                    </div>

                    <Button
                      size="sm"
                      disabled={isBusy}
                      onClick={() => handleToggleEnabled(bot)}
                    >
                      {bot.enabled ? 'Disable' : 'Enable'}
                    </Button>

                    <Button
                      size="sm"
                      disabled={isBusy}
                      onClick={() => handleSyncWebhook(bot)}
                      title="Sync Telegram upstream webhook / ingress"
                    >
                      <Webhook className="h-3.5 w-3.5 text-[#F472B6]" />
                      Sync Webhook
                    </Button>

                    <Button
                      size="sm"
                      disabled={isBusy}
                      onClick={() => handleLogoutCloud(bot)}
                      title="Call logOut on api.telegram.org when switching to Local Bot API"
                    >
                      <CloudOff className="h-3.5 w-3.5 text-[#F59E0B]" />
                      Logout Cloud
                    </Button>

                    <Button size="sm" disabled={isBusy} onClick={() => openEdit(bot)}>
                      <Edit3 className="h-3.5 w-3.5" />
                      Edit
                    </Button>

                    <Button
                      size="sm"
                      variant="danger"
                      disabled={isBusy}
                      onClick={() => setDeleteBot(bot)}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                </div>
              </Card>
            );
          })}
        </div>
      )}

      {/* Add Bot Modal */}
      <Modal
        open={addOpen}
        onClose={() => setAddOpen(false)}
        title="Add Telegram Bot"
        subtitle="MangoBox validates the real token via getMe and stores it securely."
      >
        <form onSubmit={handleAddSubmit} className="space-y-4">
          <Field
            label="Real Bot Token"
            hint="Format: 123456789:ABCdefGHI... from @BotFather"
          >
            <Input
              type="password"
              value={realToken}
              onChange={(e) => setRealToken(e.target.value)}
              placeholder="123456789:AAH..."
              required
            />
          </Field>

          <Field label="Display Name (optional)" hint="Defaults to the Telegram bot's first_name">
            <Input
              value={botName}
              onChange={(e) => setBotName(e.target.value)}
              placeholder="Production Support Bot"
            />
          </Field>

          <Field label="Ingress Mode">
            <Select
              value={ingressMode}
              onChange={(e) => setIngressMode(e.target.value as IngressMode)}
            >
              <option value="managed_polling">managed_polling (Gateway polls getUpdates)</option>
              <option value="managed_webhook">managed_webhook (Telegram pushes to Gateway)</option>
              <option value="passthrough">passthrough (Direct client getUpdates)</option>
            </Select>
          </Field>

          <label className="flex items-start gap-2.5 rounded-lg border border-[#22283A] bg-[#0B0D14] p-3 text-xs text-slate-300 cursor-pointer">
            <input
              type="checkbox"
              checked={logoutCloud}
              onChange={(e) => setLogoutCloud(e.target.checked)}
              className="mt-0.5 rounded border-[#22283A] bg-[#131722] accent-[#F59E0B]"
            />
            <span>
              <strong className="text-white">Logout from Cloud Bot API</strong>
              <span className="block text-[11px] text-slate-400">
                Required once when migrating an existing bot from api.telegram.org to a local telegram-bot-api server.
              </span>
            </span>
          </label>

          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" onClick={() => setAddOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? (
                <>
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                  Adding…
                </>
              ) : (
                'Add Bot'
              )}
            </Button>
          </div>
        </form>
      </Modal>

      {/* Edit Bot Modal */}
      <Modal
        open={Boolean(editBot)}
        onClose={() => setEditBot(null)}
        title={`Edit Bot${editBot ? `: ${editBot.name}` : ''}`}
      >
        <form onSubmit={handleEditSubmit} className="space-y-4">
          <Field label="Display Name">
            <Input
              value={editName}
              onChange={(e) => setEditName(e.target.value)}
              required
            />
          </Field>
          <Field
            label="Replace Real Token (optional)"
            hint="Leave blank to keep existing token"
          >
            <Input
              type="password"
              value={editToken}
              onChange={(e) => setEditToken(e.target.value)}
              placeholder="Leave blank to keep current token"
            />
          </Field>
          <Field label="Ingress Mode">
            <Select
              value={editIngress}
              onChange={(e) => setEditIngress(e.target.value as IngressMode)}
            >
              <option value="managed_polling">managed_polling</option>
              <option value="managed_webhook">managed_webhook</option>
              <option value="passthrough">passthrough</option>
            </Select>
          </Field>
          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" onClick={() => setEditBot(null)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? 'Saving…' : 'Save Changes'}
            </Button>
          </div>
        </form>
      </Modal>

      {/* Delete Confirm Modal */}
      <Modal
        open={Boolean(deleteBot)}
        onClose={() => setDeleteBot(null)}
        title="Delete Bot"
        subtitle="This removes the bot and invalidates its virtual tokens."
      >
        <div className="space-y-4">
          <p className="text-sm text-slate-300">
            Are you sure you want to delete{' '}
            <strong className="text-white">{deleteBot?.name}</strong> (
            <code className="font-mono text-xs text-[#38BDF8]">
              @{deleteBot?.username || deleteBot?.tg_bot_id}
            </code>
            )?
          </p>
          <div className="flex justify-end gap-2">
            <Button type="button" onClick={() => setDeleteBot(null)}>
              Cancel
            </Button>
            <Button
              type="button"
              variant="danger"
              disabled={submitting}
              onClick={handleConfirmDelete}
            >
              {submitting ? 'Deleting…' : 'Delete Bot'}
            </Button>
          </div>
        </div>
      </Modal>
    </div>
  );
}
