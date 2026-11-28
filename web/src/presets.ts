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
  badgeColor: 'pink' | 'sky' | 'mango' | 'success' | 'neutral';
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

export const TOKEN_PRESETS: TokenPresetConfig[] = [
  {
    key: 'main_full',
    label: 'Main Bot (Full)',
    tagline: 'Full Telegram Bot API access + fanout updates',
    badgeColor: 'pink',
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
    label: 'Balanced Worker Replica (sticky_chat)',
    tagline: 'Sharded horizontally by chat_id across replicas in same group',
    badgeColor: 'sky',
    suggestedName: 'worker-replica',
    allow_methods: ['*'],
    deny_methods: ['logOut', 'close'],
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
    hint: 'Deploy multiple tokens in routing_group "workers" with sticky_chat so each chat always routes to the same replica.',
  },
  {
    key: 'dev_laptop',
    label: 'Dev Laptop (Polling + Filter by User/Chat)',
    tagline: 'Safe local dev token scoped to specific tester user/chat IDs',
    badgeColor: 'mango',
    suggestedName: 'dev-laptop',
    allow_methods: ['*'],
    deny_methods: ['setWebhook', 'deleteWebhook', 'logOut', 'close'],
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
    hint: 'Fill in Filter User IDs or Filter Chat IDs below so your laptop only receives your own test traffic.',
  },
  {
    key: 'alerts_send_only',
    label: 'Alerts / Send-only',
    tagline: 'Outbound notifications only — no updates, no file downloads',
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
    deny_methods: [],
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
    label: 'Payments / Callback Microservice',
    tagline: 'Isolated service for invoices, pre-checkout & pay callbacks',
    badgeColor: 'pink',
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
    deny_methods: [],
    allowed_chat_ids: [],
    allow_file_download: false,
    rate_limit_rps: 20,
    rate_limit_burst: 40,
    allow_updates: true,
    update_mode: 'fanout',
    routing_group: 'payments',
    filter_update_types: ['callback_query', 'pre_checkout_query', 'shipping_query'],
    filter_chat_ids: [],
    filter_user_ids: [],
    filter_command_prefixes: ['/pay', '/buy'],
    filter_callback_prefixes: ['pay:', 'checkout:'],
  },
  {
    key: 'custom',
    label: 'Custom',
    tagline: 'Configure RBAC methods, rate limits, and update routing manually',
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
