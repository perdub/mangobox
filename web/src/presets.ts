import type { Lang } from './i18n';
import type { UpdateMode } from './types';

export type PresetKey =
  | 'main_full'
  | 'worker_sticky'
  | 'dev_laptop'
  | 'alerts_send_only'
  | 'payments_callback'
  | 'custom';

export interface TokenPresetConfig {
  key: PresetKey;
  label: string;
  tagline: string;
  badgeColor: 'primary' | 'warning' | 'success' | 'neutral';
  suggestedName: string;
  allow_methods: string[];
  deny_methods: string[];
  allowed_chat_ids: number[];
  allow_file_download: boolean;
  rate_limit_rps: number;
  rate_limit_burst: number;
  allow_updates: boolean;
  update_mode: UpdateMode;
  routing_group: string;
  filter_update_types: string[];
  filter_chat_ids: number[];
  filter_user_ids: number[];
  filter_command_prefixes: string[];
  filter_callback_prefixes: string[];
  hint?: string;
}

const PRESET_COPY: Record<
  Lang,
  Record<PresetKey, { label: string; tagline: string; hint?: string }>
> = {
  en: {
    main_full: {
      label: 'Main Bot (Full)',
      tagline: 'Full Telegram Bot API access + fanout updates',
    },
    worker_sticky: {
      label: 'Balanced Worker Replica (sticky_chat)',
      tagline: 'Sharded horizontally by chat_id across replicas in same group',
      hint: 'Deploy multiple tokens in routing_group "workers" with sticky_chat so each chat always routes to the same replica.',
    },
    dev_laptop: {
      label: 'Dev Laptop (Polling + Filter by User/Chat)',
      tagline: 'Safe local dev token scoped to specific tester user/chat IDs',
      hint: 'Fill in Filter User IDs or Filter Chat IDs below so your laptop only receives your own test traffic.',
    },
    alerts_send_only: {
      label: 'Alerts / Send-only',
      tagline: 'Outbound notifications only: no updates, no file downloads',
    },
    payments_callback: {
      label: 'Payments / Callback Microservice',
      tagline: 'Isolated service for invoices, pre-checkout & pay callbacks',
    },
    custom: {
      label: 'Custom',
      tagline: 'Configure RBAC methods, rate limits, and update routing manually',
    },
  },
  ru: {
    main_full: {
      label: 'Основной бот (полный доступ)',
      tagline: 'Полный доступ к Telegram Bot API + рассылка апдейтов всем (fanout)',
    },
    worker_sticky: {
      label: 'Балансируемый воркер (sticky_chat)',
      tagline: 'Горизонтальное шардирование по chat_id между репликами одной группы',
      hint: 'Создайте несколько токенов в группе роутинга "workers" с режимом sticky_chat, чтобы каждый чат всегда попадал на одну и ту же реплику.',
    },
    dev_laptop: {
      label: 'Локальная разработка (Polling + фильтр)',
      tagline: 'Безопасный токен для разработки с фильтром по ID тестировщика или чата',
      hint: 'Укажите Filter User IDs или Filter Chat IDs ниже, чтобы получать на ноутбук только свой тестовый трафик.',
    },
    alerts_send_only: {
      label: 'Алерты / Только отправка',
      tagline: 'Только исходящие уведомления, без апдейтов и скачивания файлов',
    },
    payments_callback: {
      label: 'Платежи / Микросервис коллбэков',
      tagline: 'Изолированный сервис для счетов, pre-checkout и платёжных коллбэков',
    },
    custom: {
      label: 'Своя конфигурация',
      tagline: 'Ручная настройка методов RBAC, лимитов запросов и роутинга апдейтов',
    },
  },
};

const BASE_PRESETS: Omit<TokenPresetConfig, 'label' | 'tagline' | 'hint'>[] = [
  {
    key: 'main_full',
    badgeColor: 'primary',
    suggestedName: 'main-bot',
    allow_methods: ['*'],
    deny_methods: [],
    allowed_chat_ids: [],
    allow_file_download: true,
    rate_limit_rps: 30,
    rate_limit_burst: 60,
    allow_updates: true,
    update_mode: 'fanout',
    routing_group: 'primary',
    filter_update_types: [],
    filter_chat_ids: [],
    filter_user_ids: [],
    filter_command_prefixes: [],
    filter_callback_prefixes: [],
  },
  {
    key: 'worker_sticky',
    badgeColor: 'primary',
    suggestedName: 'worker-replica',
    allow_methods: ['*'],
    deny_methods: ['setWebhook', 'deleteWebhook', 'getWebhookInfo', 'logOut', 'close'],
    allowed_chat_ids: [],
    allow_file_download: true,
    rate_limit_rps: 25,
    rate_limit_burst: 50,
    allow_updates: true,
    update_mode: 'sticky_chat',
    routing_group: 'workers',
    filter_update_types: [],
    filter_chat_ids: [],
    filter_user_ids: [],
    filter_command_prefixes: [],
    filter_callback_prefixes: [],
  },
  {
    key: 'dev_laptop',
    badgeColor: 'warning',
    suggestedName: 'dev-laptop',
    allow_methods: ['*'],
    deny_methods: ['setWebhook', 'deleteWebhook', 'getWebhookInfo', 'logOut', 'close'],
    allowed_chat_ids: [],
    allow_file_download: true,
    rate_limit_rps: 10,
    rate_limit_burst: 20,
    allow_updates: true,
    update_mode: 'fanout',
    routing_group: 'dev',
    filter_update_types: [],
    filter_chat_ids: [],
    filter_user_ids: [],
    filter_command_prefixes: ['/dev', '/debug'],
    filter_callback_prefixes: [],
  },
  {
    key: 'alerts_send_only',
    badgeColor: 'success',
    suggestedName: 'alerts-sender',
    allow_methods: [
      'getMe',
      'sendMessage',
      'sendPhoto',
      'sendDocument',
      'editMessageText',
      'editMessageCaption',
      'deleteMessage',
    ],
    deny_methods: ['setWebhook', 'deleteWebhook', 'getWebhookInfo', 'logOut', 'close'],
    allowed_chat_ids: [],
    allow_file_download: false,
    rate_limit_rps: 10,
    rate_limit_burst: 30,
    allow_updates: false,
    update_mode: 'none',
    routing_group: '',
    filter_update_types: [],
    filter_chat_ids: [],
    filter_user_ids: [],
    filter_command_prefixes: [],
    filter_callback_prefixes: [],
  },
  {
    key: 'payments_callback',
    badgeColor: 'primary',
    suggestedName: 'payments-svc',
    allow_methods: [
      'getMe',
      'sendInvoice',
      'createInvoiceLink',
      'answerPreCheckoutQuery',
      'answerShippingQuery',
      'answerCallbackQuery',
      'sendMessage',
      'editMessageText',
      'editMessageReplyMarkup',
      'refundStarPayment',
    ],
    deny_methods: ['setWebhook', 'deleteWebhook', 'getWebhookInfo', 'logOut', 'close'],
    allowed_chat_ids: [],
    allow_file_download: false,
    rate_limit_rps: 20,
    rate_limit_burst: 40,
    allow_updates: true,
    update_mode: 'fanout',
    routing_group: 'payments',
    filter_update_types: ['message', 'callback_query', 'pre_checkout_query', 'shipping_query'],
    filter_chat_ids: [],
    filter_user_ids: [],
    filter_command_prefixes: ['/pay', '/buy'],
    filter_callback_prefixes: ['pay:', 'checkout:'],
  },
  {
    key: 'custom',
    badgeColor: 'neutral',
    suggestedName: 'custom-token',
    allow_methods: ['*'],
    deny_methods: [],
    allowed_chat_ids: [],
    allow_file_download: true,
    rate_limit_rps: 20,
    rate_limit_burst: 40,
    allow_updates: true,
    update_mode: 'fanout',
    routing_group: '',
    filter_update_types: [],
    filter_chat_ids: [],
    filter_user_ids: [],
    filter_command_prefixes: [],
    filter_callback_prefixes: [],
  },
];

export function getTokenPresets(lang: Lang): TokenPresetConfig[] {
  const copy = PRESET_COPY[lang];
  return BASE_PRESETS.map((base) => ({
    ...base,
    ...copy[base.key],
  }));
}

export const TOKEN_PRESETS: TokenPresetConfig[] = getTokenPresets('en');
