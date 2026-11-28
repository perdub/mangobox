import { useState } from 'react';
import { AlertTriangle, Code2, Globe, KeyRound, Power, RotateCw } from 'lucide-react';
import { useI18n } from '../i18n';
import type { CreatedTokenDto } from '../types';
import { resolveGatewayBaseUrl } from '../utils/format';
import { Badge, Button, CopyButton, Modal } from './ui';

type SdkTab =
  | 'curl'
  | 'aiogram'
  | 'ptb'
  | 'telebot'
  | 'dotnet'
  | 'grammy'
  | 'telegraf'
  | 'go';

export function TokenRevealModal({
  created,
  publicBaseUrl,
  mode,
  regenerating = false,
  onRegenerate,
  onEnable,
  onClose,
}: {
  created: CreatedTokenDto | null;
  publicBaseUrl?: string;
  mode: 'create' | 'rotate';
  regenerating?: boolean;
  onRegenerate?: () => void;
  onEnable?: () => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [sdk, setSdk] = useState<SdkTab>('aiogram');

  if (!created) return null;

  const baseUrl = resolveGatewayBaseUrl(publicBaseUrl);
  const token = created.plain_token;

  const snippets: Record<SdkTab, { label: string; lang: string; code: string }> = {
    curl: {
      label: 'cURL',
      lang: 'bash',
      code: `# 1. Check bot identity (getMe)
curl -s "${baseUrl}/bot${token}/getMe" | jq .

# 2. Send message
curl -s -X POST "${baseUrl}/bot${token}/sendMessage" \\
  -H "Content-Type: application/json" \\
  -d '{"chat_id": 123456789, "text": "Hello via MangoBox!"}'

# 3. Download file returned by getFile
curl -O "${baseUrl}/file/bot${token}/documents/file_0.pdf"`,
    },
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
    telebot: {
      label: 'pyTelegramBotAPI',
      lang: 'python',
      code: `import telebot
from telebot import apihelper

apihelper.API_URL = "${baseUrl}/bot{0}/{1}"
apihelper.FILE_URL = "${baseUrl}/file/bot{0}/{1}"

bot = telebot.TeleBot("${token}")`,
    },
    dotnet: {
      label: 'Telegram.Bot (C#)',
      lang: 'csharp',
      code: `using Telegram.Bot;

var options = new TelegramBotClientOptions(
    token: "${token}",
    baseUrl: "${baseUrl}"
);
var bot = new TelegramBotClient(options);

var me = await bot.GetMe();
Console.WriteLine($"Connected as @{me.Username}");`,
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
    telegraf: {
      label: 'Telegraf',
      lang: 'typescript',
      code: `import { Telegraf } from "telegraf";

const bot = new Telegraf("${token}", {
  telegram: {
    apiRoot: "${baseUrl}",
  },
});`,
    },
    go: {
      label: 'Go (tgbotapi)',
      lang: 'go',
      code: `package main

import tgbotapi "github.com/go-telegram-bot-api/telegram-bot-api/v5"

func main() {
    bot, err := tgbotapi.NewBotAPIWithAPIEndpoint(
        "${token}",
        "${baseUrl}/bot%s/%s",
    )
    if err != nil {
        panic(err)
    }
    _ = bot
}`,
    },
  };

  const activeSnippet = snippets[sdk];

  return (
    <Modal
      open={Boolean(created)}
      onClose={onClose}
      maxWidth="max-w-3xl"
      title={
        mode === 'rotate'
          ? t.tokenReveal.rotatedTitle(created.token.name)
          : t.tokenReveal.createdTitle(created.token.name)
      }
      subtitle={t.tokenReveal.subtitle}
    >
      <div className="space-y-4">
        <div className="flex items-start gap-2.5 rounded-none border border-on-warning-container/25 bg-warning-container p-3 text-xs text-on-warning-container">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <div>
            <strong>{t.tokenReveal.warningLead}</strong> {t.tokenReveal.warningBody}
          </div>
        </div>

        {/* Token + Endpoint quick copy cards (stacked full width) */}
        <div className="space-y-3">
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-xs text-on-surface-variant">
              <span className="inline-flex items-center gap-1.5 font-medium text-on-surface">
                <KeyRound className="h-3.5 w-3.5 text-primary" />
                {t.tokenReveal.virtualToken}
              </span>
              <Badge tone="primary">{created.token.update_mode}</Badge>
            </div>
            <div className="flex items-center justify-between gap-2 rounded-none border border-outline-variant bg-surface-container px-3 py-2.5">
              <code className="min-w-0 flex-1 break-all font-mono text-xs font-semibold text-primary select-all">
                {token}
              </code>
              <CopyButton value={token} label={t.tokenReveal.copyToken} />
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-xs text-on-surface-variant">
              <span className="inline-flex items-center gap-1.5 font-medium text-on-surface">
                <Globe className="h-3.5 w-3.5 text-primary" />
                {t.tokenReveal.gatewayEndpoint}
              </span>
            </div>
            <div className="flex items-center justify-between gap-2 rounded-none border border-outline-variant bg-surface-container px-3 py-2.5">
              <code className="min-w-0 flex-1 break-all font-mono text-xs font-semibold text-on-surface select-all">
                {baseUrl}
              </code>
              <CopyButton value={baseUrl} label={t.tokenReveal.copyEndpoint} />
            </div>
          </div>
        </div>

        {/* SDK & CLI Snippets */}
        <div className="space-y-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-xs font-medium text-on-surface">
              <Code2 className="h-3.5 w-3.5 text-primary" />
              {t.tokenReveal.sdkQuickstart(baseUrl)}
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-1.5 rounded-none border border-outline-variant bg-surface-container p-1">
            {(Object.keys(snippets) as SdkTab[]).map((k) => (
              <button
                key={k}
                type="button"
                onClick={() => setSdk(k)}
                className={`rounded-none px-3 py-1 text-xs font-medium transition-colors ${
                  sdk === k
                    ? 'bg-primary-container text-on-primary-container font-semibold'
                    : 'text-on-surface-variant hover:bg-surface-high hover:text-on-surface'
                }`}
              >
                {snippets[k].label}
              </button>
            ))}
          </div>

          <div className="relative rounded-none border border-outline-variant bg-code-bg">
            <div className="flex items-center justify-between border-b border-outline-variant/60 px-3 py-1.5">
              <span className="font-mono text-[10px] uppercase text-on-surface-variant">
                {activeSnippet.lang}
              </span>
              <CopyButton value={activeSnippet.code} label={t.tokenReveal.copySnippet} />
            </div>
            <pre className="overflow-x-auto p-3 font-mono text-xs leading-relaxed text-code-fg">
              {activeSnippet.code}
            </pre>
          </div>
        </div>

        {!created.token.enabled && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-none border border-on-error-container/25 bg-error-container p-3 text-xs text-on-error-container">
            <span>{t.tokenReveal.disabledNotice}</span>
            {onEnable && (
              <Button size="sm" disabled={regenerating} onClick={onEnable}>
                <Power className="h-3.5 w-3.5" />
                <span>{t.tokenReveal.enableNow}</span>
              </Button>
            )}
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div>
            {onRegenerate && (
              <Button
                type="button"
                disabled={regenerating}
                onClick={onRegenerate}
                title={t.tokens.rotateTitle}
              >
                <RotateCw className={`h-3.5 w-3.5 text-on-warning-container ${regenerating ? 'animate-spin' : ''}`} />
                <span>{t.tokenReveal.regenerateButton}</span>
              </Button>
            )}
          </div>
          <Button variant="primary" onClick={onClose}>
            {t.tokenReveal.doneButton}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
