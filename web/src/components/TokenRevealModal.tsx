import { useState } from 'react';
import { AlertTriangle, Code2, KeyRound } from 'lucide-react';
import { useI18n } from '../i18n';
import type { CreatedTokenDto } from '../types';
import { resolveGatewayBaseUrl } from '../utils/format';
import { Badge, Button, CopyButton, Modal } from './ui';

type SdkTab = 'aiogram' | 'ptb' | 'grammy';

export function TokenRevealModal({
  created,
  publicBaseUrl,
  mode,
  onClose,
}: {
  created: CreatedTokenDto | null;
  publicBaseUrl?: string;
  mode: 'create' | 'rotate';
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [sdk, setSdk] = useState<SdkTab>('aiogram');

  if (!created) return null;

  const baseUrl = resolveGatewayBaseUrl(publicBaseUrl);
  const token = created.plain_token;

  const snippets: Record<SdkTab, { label: string; lang: string; code: string }> = {
    aiogram: {
      label: 'aiogram 3',
      lang: 'python',
      code: `from aiogram import Bot, Dispatcher
from aiogram.client.session.aiohttp import AiohttpSession
from aiogram.client.telegram import TelegramAPIServer

session = AiohttpSession(
    api=TelegramAPIServer.from_base("${baseUrl}")
)
bot = Bot(token="${token}", session=session)
dp = Dispatcher()`,
    },
    ptb: {
      label: 'python-telegram-bot',
      lang: 'python',
      code: `from telegram.ext import ApplicationBuilder

app = (
    ApplicationBuilder()
    .token("${token}")
    .base_url("${baseUrl}/bot")
    .base_file_url("${baseUrl}/file/bot")
    .build()
)`,
    },
    grammy: {
      label: 'grammY',
      lang: 'typescript',
      code: `import { Bot } from "grammy";

const bot = new Bot("${token}", {
  client: {
    apiRoot: "${baseUrl}",
  },
});`,
    },
  };

  const activeSnippet = snippets[sdk];

  return (
    <Modal
      open={Boolean(created)}
      onClose={onClose}
      maxWidth="max-w-2xl"
      title={
        mode === 'rotate'
          ? t.tokenReveal.rotatedTitle(created.token.name)
          : t.tokenReveal.createdTitle(created.token.name)
      }
      subtitle={t.tokenReveal.subtitle}
    >
      <div className="space-y-4">
        <div className="flex items-start gap-2.5 rounded-lg border border-[#F59E0B]/40 bg-[#F59E0B]/10 p-3 text-xs text-[#F59E0B]">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <div>
            <strong>{t.tokenReveal.warningLead}</strong> {t.tokenReveal.warningBody}
          </div>
        </div>

        <div className="space-y-1.5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span className="inline-flex items-center gap-1.5 font-medium text-slate-300">
              <KeyRound className="h-3.5 w-3.5 text-[#F472B6]" />
              {t.tokenReveal.virtualToken}
            </span>
            <Badge tone="pink">{created.token.update_mode}</Badge>
          </div>
          <div className="flex items-center justify-between gap-2 rounded-lg border border-[#22283A] bg-[#0B0D14] px-3 py-2.5">
            <code className="break-all font-mono text-xs text-[#34D399] select-all">
              {token}
            </code>
            <CopyButton value={token} label={t.tokenReveal.copyToken} />
          </div>
        </div>

        <div className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-xs font-medium text-slate-300">
              <Code2 className="h-3.5 w-3.5 text-[#38BDF8]" />
              {t.tokenReveal.sdkQuickstart(baseUrl)}
            </span>
            <div className="flex items-center gap-1 rounded-lg border border-[#22283A] bg-[#0B0D14] p-0.5">
              {(Object.keys(snippets) as SdkTab[]).map((k) => (
                <button
                  key={k}
                  type="button"
                  onClick={() => setSdk(k)}
                  className={`rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                    sdk === k
                      ? 'bg-[#181D2B] text-[#38BDF8]'
                      : 'text-slate-400 hover:text-slate-200'
                  }`}
                >
                  {snippets[k].label}
                </button>
              ))}
            </div>
          </div>

          <div className="relative rounded-lg border border-[#22283A] bg-[#0B0D14]">
            <div className="flex items-center justify-between border-b border-[#22283A] px-3 py-1.5">
              <span className="font-mono text-[10px] uppercase text-slate-500">
                {activeSnippet.lang}
              </span>
              <CopyButton value={activeSnippet.code} label={t.tokenReveal.copySnippet} />
            </div>
            <pre className="overflow-x-auto p-3 font-mono text-xs leading-relaxed text-slate-200">
              {activeSnippet.code}
            </pre>
          </div>
        </div>

        <div className="flex justify-end pt-1">
          <Button variant="primary" onClick={onClose}>
            {t.tokenReveal.doneButton}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
