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
import { useI18n } from '../i18n';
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
  type BadgeTone,
} from './ui';

const INGRESS_TONES: Record<IngressMode, BadgeTone> = {
  managed_polling: 'primary',
  managed_webhook: 'primary',
  passthrough: 'warning',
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
  const { lang, t } = useI18n();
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
      onNotify(t.bots.toasts.added);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.bots.toasts.addFailed, 'danger');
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
      onNotify(t.bots.toasts.updated);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.bots.toasts.updateFailed, 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  async function handleToggleEnabled(bot: BotPublicDto) {
    setBusyId(bot.id);
    try {
      await api.updateBot(bot.id, { enabled: !bot.enabled });
      onNotify(t.bots.toasts.toggled(bot.name, bot.enabled));
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.bots.toasts.toggleFailed, 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleChangeIngress(bot: BotPublicDto, mode: IngressMode) {
    setBusyId(bot.id);
    try {
      await api.updateBot(bot.id, { ingress_mode: mode });
      onNotify(t.bots.toasts.ingressUpdated(mode));
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.bots.toasts.ingressFailed, 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleSyncWebhook(bot: BotPublicDto) {
    setBusyId(bot.id);
    try {
      await api.syncWebhook(bot.id);
      onNotify(t.bots.toasts.synced(bot.username || bot.name));
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.bots.toasts.syncFailed, 'danger');
    } finally {
      setBusyId(null);
    }
  }

  async function handleLogoutCloud(bot: BotPublicDto) {
    setBusyId(bot.id);
    try {
      await api.logoutCloud(bot.id);
      onNotify(t.bots.toasts.loggedOut(bot.username || bot.name));
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.bots.toasts.logoutFailed, 'danger');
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
      onNotify(t.bots.toasts.deleted);
      await onReload();
    } catch (err) {
      onNotify(err instanceof ApiError ? err.message : t.bots.toasts.deleteFailed, 'danger');
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold text-on-surface">{t.bots.title}</h2>
          <p className="text-xs text-on-surface-variant">{t.bots.subtitle}</p>
        </div>
        <Button variant="primary" size="sm" onClick={() => setAddOpen(true)}>
          <Plus className="h-4 w-4" />
          {t.bots.addBot}
        </Button>
      </div>

      {bots.length === 0 ? (
        <EmptyState
          icon={<Bot className="h-6 w-6 text-primary" />}
          title={t.bots.emptyTitle}
          description={t.bots.emptyDesc}
          action={
            <Button variant="primary" size="sm" onClick={() => setAddOpen(true)}>
              <Plus className="h-4 w-4" />
              {t.bots.addBot}
            </Button>
          }
        />
      ) : (
        <div className="grid grid-cols-1 gap-4">
          {bots.map((bot) => {
            const ingressTone = INGRESS_TONES[bot.ingress_mode];
            const ingressLabel = t.bots.ingressLabels[bot.ingress_mode];
            const isBusy = busyId === bot.id;
            return (
              <Card key={bot.id} className="p-4">
                <div className="flex flex-col gap-4 lg:flex-row lg:items-center lg:justify-between">
                  <div className="space-y-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono text-xs text-on-surface-variant">#{bot.id}</span>
                      <h3 className="text-sm font-semibold text-on-surface">{bot.name}</h3>
                      {bot.username && (
                        <span className="font-mono text-xs text-primary">@{bot.username}</span>
                      )}
                      <Badge tone={bot.enabled ? 'success' : 'danger'}>
                        {bot.enabled ? t.common.enabled : t.common.disabled}
                      </Badge>
                      <Badge tone={ingressTone}>{ingressLabel}</Badge>
                    </div>

                    <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 text-xs text-on-surface-variant">
                      <span>
                        {t.bots.tgId}{' '}
                        <code className="font-mono text-on-surface">{bot.tg_bot_id}</code>
                      </span>
                      <span>
                        {t.bots.token}{' '}
                        <code className="font-mono text-on-surface">{bot.real_token_masked}</code>
                      </span>
                      <span>
                        {t.bots.offset}{' '}
                        <code className="font-mono text-on-surface tabular-nums">
                          {bot.last_update_offset}
                        </code>
                      </span>
                      <span>
                        {t.bots.updated} {formatTimestamp(bot.updated_at, lang)}
                      </span>
                    </div>

                    <div className="flex flex-wrap items-center gap-2 text-xs">
                      <span className="text-on-surface-variant">{t.bots.webhookIngressUrl}</span>
                      <code className="rounded-none border border-outline-variant/70 bg-surface-container px-2 py-0.5 font-mono text-[11px] text-on-surface">
                        {bot.webhook_url}
                      </code>
                      <CopyButton value={bot.webhook_url} label={t.common.copy} />
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    <div className="w-44">
                      <Select
                        aria-label={t.bots.ingressAria(bot.name)}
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
                      {bot.enabled ? t.common.disable : t.common.enable}
                    </Button>

                    <Button
                      size="sm"
                      disabled={isBusy}
                      onClick={() => handleSyncWebhook(bot)}
                      title={t.bots.syncWebhookTitle}
                    >
                      <Webhook className="h-3.5 w-3.5 text-primary" />
                      {t.bots.syncWebhook}
                    </Button>

                    <Button
                      size="sm"
                      disabled={isBusy}
                      onClick={() => handleLogoutCloud(bot)}
                      title={t.bots.logoutCloudTitle}
                    >
                      <CloudOff className="h-3.5 w-3.5 text-on-warning-container" />
                      {t.bots.logoutCloud}
                    </Button>

                    <Button size="sm" disabled={isBusy} onClick={() => openEdit(bot)}>
                      <Edit3 className="h-3.5 w-3.5" />
                      {t.common.edit}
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
        title={t.bots.addModalTitle}
        subtitle={t.bots.addModalSubtitle}
      >
        <form onSubmit={handleAddSubmit} className="space-y-4">
          <Field label={t.bots.realTokenLabel} hint={t.bots.realTokenHint}>
            <Input
              type="password"
              value={realToken}
              onChange={(e) => setRealToken(e.target.value)}
              placeholder="123456789:AAH..."
              required
            />
          </Field>

          <Field label={t.bots.displayNameOptional} hint={t.bots.displayNameHint}>
            <Input
              value={botName}
              onChange={(e) => setBotName(e.target.value)}
              placeholder={t.bots.displayNamePlaceholder}
            />
          </Field>

          <Field label={t.bots.ingressModeLabel}>
            <Select
              value={ingressMode}
              onChange={(e) => setIngressMode(e.target.value as IngressMode)}
            >
              <option value="managed_polling">{t.bots.ingressDescriptions.managed_polling}</option>
              <option value="managed_webhook">{t.bots.ingressDescriptions.managed_webhook}</option>
              <option value="passthrough">{t.bots.ingressDescriptions.passthrough}</option>
            </Select>
          </Field>

          <label className="flex items-start gap-2.5 rounded-none border border-outline-variant/70 bg-surface-container p-3 text-xs text-on-surface cursor-pointer">
            <input
              type="checkbox"
              checked={logoutCloud}
              onChange={(e) => setLogoutCloud(e.target.checked)}
              className="mt-0.5 rounded-none border-outline-variant/70 bg-surface-low accent-[#F59E0B]"
            />
            <span>
              <strong className="text-on-surface">{t.bots.logoutCloudTitleCheck}</strong>
              <span className="block text-[11px] text-on-surface-variant">{t.bots.logoutCloudDesc}</span>
            </span>
          </label>

          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" onClick={() => setAddOpen(false)}>
              {t.common.cancel}
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? (
                <>
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                  {t.bots.adding}
                </>
              ) : (
                t.bots.addBot
              )}
            </Button>
          </div>
        </form>
      </Modal>

      {/* Edit Bot Modal */}
      <Modal
        open={Boolean(editBot)}
        onClose={() => setEditBot(null)}
        title={t.bots.editModalTitle(editBot?.name)}
      >
        <form onSubmit={handleEditSubmit} className="space-y-4">
          <Field label={t.bots.displayName}>
            <Input
              value={editName}
              onChange={(e) => setEditName(e.target.value)}
              required
            />
          </Field>
          <Field label={t.bots.replaceTokenLabel} hint={t.bots.replaceTokenHint}>
            <Input
              type="password"
              value={editToken}
              onChange={(e) => setEditToken(e.target.value)}
              placeholder={t.bots.replaceTokenPlaceholder}
            />
          </Field>
          <Field label={t.bots.ingressModeLabel}>
            <Select
              value={editIngress}
              onChange={(e) => setEditIngress(e.target.value as IngressMode)}
            >
              <option value="managed_polling">{t.bots.ingressDescriptions.managed_polling}</option>
              <option value="managed_webhook">{t.bots.ingressDescriptions.managed_webhook}</option>
              <option value="passthrough">{t.bots.ingressDescriptions.passthrough}</option>
            </Select>
          </Field>
          <div className="flex justify-end gap-2 pt-2">
            <Button type="button" onClick={() => setEditBot(null)}>
              {t.common.cancel}
            </Button>
            <Button type="submit" variant="primary" disabled={submitting}>
              {submitting ? t.common.saving : t.common.saveChanges}
            </Button>
          </div>
        </form>
      </Modal>

      {/* Delete Confirm Modal */}
      <Modal
        open={Boolean(deleteBot)}
        onClose={() => setDeleteBot(null)}
        title={t.bots.deleteModalTitle}
        subtitle={t.bots.deleteModalSubtitle}
      >
        <div className="space-y-4">
          <p className="text-sm text-on-surface">
            {t.bots.deleteConfirmBefore}{' '}
            <strong className="text-on-surface">{deleteBot?.name}</strong> (
            <code className="font-mono text-xs text-primary">
              @{deleteBot?.username || deleteBot?.tg_bot_id}
            </code>
            ){t.bots.deleteConfirmAfter}
          </p>
          <div className="flex justify-end gap-2">
            <Button type="button" onClick={() => setDeleteBot(null)}>
              {t.common.cancel}
            </Button>
            <Button
              type="button"
              variant="danger"
              disabled={submitting}
              onClick={handleConfirmDelete}
            >
              {submitting ? t.bots.deleting : t.bots.deleteBot}
            </Button>
          </div>
        </div>
      </Modal>
    </div>
  );
}
