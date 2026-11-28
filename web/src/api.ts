import type {
  AdminStatusDto,
  AuditLogRow,
  AuditQueryParams,
  BotPublicDto,
  CleanupResultDto,
  CreateBotRequest,
  CreatedTokenDto,
  CreateTokenRequest,
  DailyReportRunResultDto,
  DailyReportSummaryDto,
  ObservedHostQueryParams,
  ObservedHostRow,
  RecentUpdateEntry,
  TelegramBackupConfigDto,
  TelegramBackupRunResultDto,
  TelegramSecurityConfigDto,
  TokenPublicDto,
  UpdateBotRequest,
  UpdateTelegramBackupRequest,
  UpdateTelegramSecurityRequest,
  UpdateTokenPatch,
} from './types';

export class ApiError extends Error {
  status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

let onUnauthorized: (() => void) | null = null;

export function setUnauthorizedHandler(handler: (() => void) | null): void {
  onUnauthorized = handler;
}

async function parseErrorMessage(res: Response): Promise<string> {
  try {
    const text = await res.text();
    if (!text) return `${res.status} ${res.statusText}`;
    try {
      const json = JSON.parse(text) as Record<string, unknown>;
      const msg =
        (typeof json.error === 'string' && json.error) ||
        (typeof json.description === 'string' && json.description) ||
        (typeof json.message === 'string' && json.message);
      if (msg) return msg;
    } catch {
      // plain text fallback
    }
    return text;
  } catch {
    return `${res.status} ${res.statusText}`;
  }
}

async function request<T>(
  path: string,
  options: RequestInit = {},
  skipUnauthorizedRedirect = false,
): Promise<T> {
  const headers = new Headers(options.headers);
  headers.set('X-Requested-With', 'XMLHttpRequest');
  if (options.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }

  const res = await fetch(path, {
    ...options,
    credentials: 'include',
    headers,
  });

  if (res.status === 401) {
    if (!skipUnauthorizedRedirect && onUnauthorized) {
      onUnauthorized();
    }
    const msg = await parseErrorMessage(res);
    throw new ApiError(401, msg || 'Unauthorized');
  }

  if (!res.ok) {
    const msg = await parseErrorMessage(res);
    throw new ApiError(res.status, msg);
  }

  if (res.status === 204) {
    return undefined as T;
  }

  const text = await res.text();
  if (!text) {
    return undefined as T;
  }
  return JSON.parse(text) as T;
}

async function downloadFile(urlPath: string, fallbackName: string): Promise<string> {
  const res = await fetch(urlPath, {
    method: 'GET',
    credentials: 'include',
    headers: {
      'X-Requested-With': 'XMLHttpRequest',
    },
  });
  if (res.status === 401) {
    if (onUnauthorized) onUnauthorized();
    throw new ApiError(401, 'Unauthorized');
  }
  if (!res.ok) {
    throw new ApiError(res.status, await parseErrorMessage(res));
  }

  const disp = res.headers.get('Content-Disposition') ?? '';
  const match = /filename="?([^";\n]+)"?/i.exec(disp);
  const filename = match?.[1] || fallbackName;

  const blob = await res.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
  return filename;
}

export const api = {
  login(username: string, password: string): Promise<unknown> {
    return request(
      '/admin/api/login',
      {
        method: 'POST',
        body: JSON.stringify({ username, password }),
      },
      true,
    );
  },

  logout(): Promise<void> {
    return request('/admin/api/logout', { method: 'POST' });
  },

  getStatus(): Promise<AdminStatusDto> {
    return request('/admin/api/status');
  },

  getBots(): Promise<BotPublicDto[]> {
    return request('/admin/api/bots');
  },

  createBot(body: CreateBotRequest): Promise<BotPublicDto> {
    return request('/admin/api/bots', {
      method: 'POST',
      body: JSON.stringify(body),
    });
  },

  updateBot(id: number, body: UpdateBotRequest): Promise<BotPublicDto> {
    return request(`/admin/api/bots/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(body),
    });
  },

  deleteBot(id: number): Promise<void> {
    return request(`/admin/api/bots/${id}`, { method: 'DELETE' });
  },

  logoutCloud(id: number): Promise<unknown> {
    return request(`/admin/api/bots/${id}/logout-cloud`, { method: 'POST' });
  },

  syncWebhook(id: number): Promise<unknown> {
    return request(`/admin/api/bots/${id}/sync-webhook`, { method: 'POST' });
  },

  getTokens(botId?: number): Promise<TokenPublicDto[]> {
    const qs = botId !== undefined ? `?bot_id=${encodeURIComponent(String(botId))}` : '';
    return request(`/admin/api/tokens${qs}`);
  },

  createToken(body: CreateTokenRequest): Promise<CreatedTokenDto> {
    return request('/admin/api/tokens', {
      method: 'POST',
      body: JSON.stringify(body),
    });
  },

  updateToken(id: number, patch: UpdateTokenPatch): Promise<TokenPublicDto> {
    return request(`/admin/api/tokens/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  },

  rotateToken(id: number): Promise<CreatedTokenDto> {
    return request(`/admin/api/tokens/${id}/rotate`, { method: 'POST' });
  },

  deleteToken(id: number): Promise<void> {
    return request(`/admin/api/tokens/${id}`, { method: 'DELETE' });
  },

  getUpdates(botId: number): Promise<RecentUpdateEntry[]> {
    return request(`/admin/api/bots/${botId}/updates`);
  },

  replayUpdate(botId: number, updateId: number, virtualTokenId: number): Promise<unknown> {
    return request(`/admin/api/bots/${botId}/updates/${updateId}/replay`, {
      method: 'POST',
      body: JSON.stringify({ virtual_token_id: virtualTokenId }),
    });
  },

  getAudit(params: AuditQueryParams = {}): Promise<AuditLogRow[]> {
    const sp = new URLSearchParams();
    if (params.bot_id !== undefined) sp.set('bot_id', String(params.bot_id));
    if (params.virtual_token_id !== undefined) {
      sp.set('virtual_token_id', String(params.virtual_token_id));
    }
    if (params.decision) sp.set('decision', params.decision);
    if (params.client_ip) sp.set('client_ip', params.client_ip);
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    if (params.offset !== undefined) sp.set('offset', String(params.offset));
    const qs = sp.toString();
    return request(`/admin/api/audit${qs ? `?${qs}` : ''}`);
  },

  cleanup(): Promise<CleanupResultDto> {
    return request('/admin/api/maintenance/cleanup', { method: 'POST' });
  },

  downloadBackup(): Promise<string> {
    return downloadFile(
      '/admin/api/maintenance/backup',
      `mangobox-backup-${new Date().toISOString().slice(0, 10)}.sqlite`,
    );
  },

  getTelegramBackup(): Promise<TelegramBackupConfigDto> {
    return request('/admin/api/maintenance/telegram-backup');
  },

  saveTelegramBackup(
    body: UpdateTelegramBackupRequest,
  ): Promise<TelegramBackupConfigDto> {
    return request('/admin/api/maintenance/telegram-backup', {
      method: 'PUT',
      body: JSON.stringify(body),
    });
  },

  runTelegramBackup(): Promise<TelegramBackupRunResultDto> {
    return request('/admin/api/maintenance/telegram-backup/run', {
      method: 'POST',
    });
  },

  getObservedHosts(params: ObservedHostQueryParams = {}): Promise<ObservedHostRow[]> {
    const sp = new URLSearchParams();
    if (params.role) sp.set('role', params.role);
    if (params.bot_id !== undefined) sp.set('bot_id', String(params.bot_id));
    if (params.limit !== undefined) sp.set('limit', String(params.limit));
    const qs = sp.toString();
    return request(`/admin/api/security/hosts${qs ? `?${qs}` : ''}`);
  },

  getSecuritySummary(windowHours = 24): Promise<DailyReportSummaryDto> {
    return request(`/admin/api/security/summary?window_hours=${encodeURIComponent(String(windowHours))}`);
  },

  getSecurityConfig(): Promise<TelegramSecurityConfigDto> {
    return request('/admin/api/security/config');
  },

  saveSecurityConfig(body: UpdateTelegramSecurityRequest): Promise<TelegramSecurityConfigDto> {
    return request('/admin/api/security/config', {
      method: 'PUT',
      body: JSON.stringify(body),
    });
  },

  downloadDailyReportPdf(windowHours = 24): Promise<string> {
    return downloadFile(
      `/admin/api/reports/daily.pdf?window_hours=${encodeURIComponent(String(windowHours))}`,
      `mangobox-report-${new Date().toISOString().slice(0, 10)}.pdf`,
    );
  },

  sendDailyReport(): Promise<DailyReportRunResultDto> {
    return request('/admin/api/reports/daily/send', {
      method: 'POST',
    });
  },
};
