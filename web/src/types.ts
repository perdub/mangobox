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
  comment: string;
  token_prefix: string;
  allow_methods: string[];
  deny_methods: string[];
  allowed_chat_ids: number[];
  allowed_ips: string[];
  allowed_asns: number[];
  auto_block_on_blacklist: boolean;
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
  comment?: string;
  allow_methods?: string[];
  deny_methods?: string[];
  allowed_chat_ids?: number[];
  allowed_ips?: string[];
  allowed_asns?: number[];
  auto_block_on_blacklist?: boolean;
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
  comment?: string;
  allow_methods?: string[];
  deny_methods?: string[];
  allowed_chat_ids?: number[];
  allowed_ips?: string[];
  allowed_asns?: number[];
  auto_block_on_blacklist?: boolean;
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
  client_ip: string;
  client_host: string;
  client_asn: number | null;
  client_as_name: string;
  client_country: string;
  direction: string;
}

export interface AuditQueryParams {
  bot_id?: number;
  virtual_token_id?: number;
  decision?: string;
  client_ip?: string;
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

export interface ObservedHostRow {
  id: number;
  ip: string;
  hostname: string;
  asn: number | null;
  as_name: string;
  country: string;
  role: 'api_client' | 'update_sender' | 'webhook_target' | string;
  bot_id: number | null;
  virtual_token_id: number | null;
  last_method: string;
  last_target: string;
  request_count: number;
  blocked_count: number;
  first_seen_at: string;
  last_seen_at: string;
}

export interface ObservedHostQueryParams {
  role?: string;
  bot_id?: number;
  limit?: number;
}

export interface TelegramSecurityConfigDto {
  alerts_enabled: boolean;
  daily_report_enabled: boolean;
  bot_id: number | null;
  chat_id: number | null;
  message_thread_id: number | null;
  report_hour_utc: number;
  last_report_at: string | null;
  last_report_status: string;
  last_report_error: string;
  updated_at: string;
}

export interface UpdateTelegramSecurityRequest {
  alerts_enabled: boolean;
  daily_report_enabled: boolean;
  bot_id: number | null;
  chat_id: number | null;
  message_thread_id: number | null;
  report_hour_utc: number;
}

export interface DailyReportRunResultDto {
  ok: boolean;
  status: string;
  error: string;
  sent_at: string;
  pdf_size_bytes: number;
}

export interface BotActivityStat {
  bot_id: number | null;
  bot_name: string;
  username: string;
  requests_total: number;
  allowed_count: number;
  denied_count: number;
  rate_limited_count: number;
}

export interface TokenActivityStat {
  virtual_token_id: number | null;
  token_name: string;
  token_prefix: string;
  bot_name: string;
  enabled: boolean;
  requests_total: number;
  allowed_count: number;
  denied_count: number;
  rate_limited_count: number;
}

export interface MethodTargetStat {
  method: string;
  target: string;
  requests_total: number;
  denied_count: number;
}

export interface DailyReportSummaryDto {
  generated_at: string;
  window_hours: number;
  window_start: string;
  total_requests: number;
  allowed_requests: number;
  denied_requests: number;
  rate_limited_requests: number;
  upstream_errors: number;
  auto_disabled_tokens: number;
  observed_hosts_total: number;
  top_bots: BotActivityStat[];
  top_tokens: TokenActivityStat[];
  top_hosts: ObservedHostRow[];
  top_destinations: MethodTargetStat[];
  recent_security_events: AuditLogRow[];
}

export type NavTab =
  | 'dashboard'
  | 'bots'
  | 'tokens'
  | 'security'
  | 'updates'
  | 'audit'
  | 'maintenance';
