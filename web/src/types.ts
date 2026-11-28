export type IngressMode = 'managed_polling' | 'managed_webhook' | 'passthrough';
export type UpdateMode = 'none' | 'fanout' | 'round_robin' | 'sticky_chat';

export interface SupervisorStatus {
  enabled: boolean;
  running: boolean;
  restarts: number;
  last_error: string | null;
  started_at: string | null;
  pid: number | null;
}

export interface AdminStatusDto {
  uptime_secs: number;
  supervisor: SupervisorStatus;
  bots_count: number;
  tokens_count: number;
  requests_total: number;
  requests_allowed: number;
  requests_denied: number;
  requests_rate_limited: number;
  updates_received: number;
  updates_dispatched: number;
  tg_cache_bytes: number;
  public_base_url: string;
}

export interface BotPublicDto {
  id: number;
  tg_bot_id: number;
  name: string;
  username: string;
  real_token_masked: string;
  ingress_mode: IngressMode;
  webhook_url: string;
  last_update_offset: number;
  enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreateBotRequest {
  real_token: string;
  name?: string;
  logout_cloud: boolean;
  ingress_mode?: IngressMode;
}

export interface UpdateBotRequest {
  name?: string;
  real_token?: string;
  ingress_mode?: IngressMode;
  enabled?: boolean;
}

export interface TokenPublicDto {
  id: number;
  bot_id: number;
  name: string;
  token_prefix: string;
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
  virtual_webhook_url: string;
  virtual_webhook_has_secret: boolean;
  virtual_webhook_allowed_updates: string[];
  last_webhook_error: string;
  last_webhook_error_at: string | null;
  pending_update_count: number;
  enabled: boolean;
  last_used_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateTokenRequest {
  bot_id: number;
  name: string;
  allow_methods?: string[];
  deny_methods?: string[];
  allowed_chat_ids?: number[];
  allow_file_download?: boolean;
  rate_limit_rps?: number;
  rate_limit_burst?: number;
  allow_updates?: boolean;
  update_mode?: UpdateMode;
  routing_group?: string;
  filter_update_types?: string[];
  filter_chat_ids?: number[];
  filter_user_ids?: number[];
  filter_command_prefixes?: string[];
  filter_callback_prefixes?: string[];
  enabled?: boolean;
}

export interface UpdateTokenPatch {
  name?: string;
  allow_methods?: string[];
  deny_methods?: string[];
  allowed_chat_ids?: number[];
  allow_file_download?: boolean;
  rate_limit_rps?: number;
  rate_limit_burst?: number;
  allow_updates?: boolean;
  update_mode?: UpdateMode;
  routing_group?: string;
  filter_update_types?: string[];
  filter_chat_ids?: number[];
  filter_user_ids?: number[];
  filter_command_prefixes?: string[];
  filter_callback_prefixes?: string[];
  virtual_webhook_url?: string;
  virtual_webhook_secret?: string;
  virtual_webhook_allowed_updates?: string[];
  enabled?: boolean;
}

export interface CreatedTokenDto {
  token: TokenPublicDto;
  plain_token: string;
}

export interface RecentUpdateEntry {
  update_id: number;
  received_at: string;
  update_type: string;
  chat_id: number | null;
  user_id: number | null;
  command: string | null;
  callback_data: string | null;
  delivered_to_token_ids: number[];
  raw_update: unknown;
}

export interface AuditLogRow {
  id: number;
  timestamp: string;
  bot_id: number | null;
  virtual_token_id: number | null;
  method: string;
  status_code: number;
  decision: string;
  duration_ms: number;
  detail: string;
}

export interface AuditQueryParams {
  bot_id?: number;
  virtual_token_id?: number;
  decision?: string;
  limit?: number;
  offset?: number;
}

export interface CleanupResultDto {
  removed_files: number;
  freed_bytes: number;
  remaining_bytes: number;
}

export interface TelegramBackupConfigDto {
  enabled: boolean;
  bot_id: number | null;
  chat_id: number | null;
  message_thread_id: number | null;
  interval_hours: number;
  last_run_at: string | null;
  last_status: string;
  last_error: string;
  updated_at: string;
}

export interface UpdateTelegramBackupRequest {
  enabled: boolean;
  bot_id: number | null;
  chat_id: number | null;
  message_thread_id: number | null;
  interval_hours: number;
}

export interface TelegramBackupRunResultDto {
  ok: boolean;
  status: string;
  error: string;
  sent_at: string;
  file_size_bytes: number;
}

export type NavTab =
  | 'dashboard'
  | 'bots'
  | 'tokens'
  | 'updates'
  | 'audit'
  | 'maintenance';
