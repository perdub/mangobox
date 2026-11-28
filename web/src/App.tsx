import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Activity,
  AlertCircle,
  Bot,
  CheckCircle2,
  FileSearch,
  KeyRound,
  LayoutDashboard,
  LogOut,
  Menu,
  Radio,
  RefreshCw,
  ShieldAlert,
  Wrench,
  X,
} from 'lucide-react';
import { api, setUnauthorizedHandler } from './api';
import { AuditTab } from './components/AuditTab';
import { BotsTab } from './components/BotsTab';
import { DashboardTab } from './components/DashboardTab';
import { LoginView } from './components/LoginView';
import { MaintenanceTab } from './components/MaintenanceTab';
import { SecurityTab } from './components/SecurityTab';
import { TokensTab } from './components/TokensTab';
import { Button, LangToggle, ThemeToggle } from './components/ui';
import { UpdatesTab } from './components/UpdatesTab';
import { useI18n } from './i18n';
import { tabToHref, useRouteTab } from './router';
import type { AdminStatusDto, BotPublicDto, NavTab, TokenPublicDto } from './types';

export type StreamMode = 'sse' | 'polling' | 'reconnecting';

interface ToastState {
  id: number;
  kind: 'success' | 'error';
  message: string;
}

export default function App() {
  const { t } = useI18n();
  const [authState, setAuthState] = useState<'checking' | 'authed' | 'unauthed'>('checking');
  const [tab, navigate] = useRouteTab();
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

  const [status, setStatus] = useState<AdminStatusDto | null>(null);
  const [streamMode, setStreamMode] = useState<StreamMode>('reconnecting');
  const [reqPerSec, setReqPerSec] = useState<number>(0);
  const prevSampleRef = useRef<{ total: number; atMs: number } | null>(null);

  const [bots, setBots] = useState<BotPublicDto[]>([]);
  const [tokens, setTokens] = useState<TokenPublicDto[]>([]);
  const [refreshing, setRefreshing] = useState(false);
  const [toast, setToast] = useState<ToastState | null>(null);

  const notify = useCallback((message: string, tone: 'success' | 'danger' = 'success') => {
    const id = Date.now() + Math.random();
    setToast({ id, kind: tone === 'danger' ? 'error' : 'success', message });
    window.setTimeout(() => {
      setToast((curr) => (curr?.id === id ? null : curr));
    }, 4200);
  }, []);

  const ingestStatus = useCallback((nextStatus: AdminStatusDto) => {
    const nowMs = Date.now();
    const prev = prevSampleRef.current;
    if (prev && nowMs > prev.atMs) {
      const dtSecs = (nowMs - prev.atMs) / 1000;
      const deltaReq = Math.max(0, nextStatus.requests_total - prev.total);
      setReqPerSec(deltaReq / dtSecs);
    }
    prevSampleRef.current = { total: nextStatus.requests_total, atMs: nowMs };
    setStatus(nextStatus);
  }, []);

  useEffect(() => {
    setUnauthorizedHandler(() => {
      setAuthState('unauthed');
    });
    return () => setUnauthorizedHandler(null);
  }, []);

  const loadCoreData = useCallback(async () => {
    const [st, b, tk] = await Promise.all([api.getStatus(), api.getBots(), api.getTokens()]);
    ingestStatus(st);
    setBots(b);
    setTokens(tk);
  }, [ingestStatus]);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const st = await api.getStatus();
        if (cancelled) return;
        ingestStatus(st);
        const [b, tk] = await Promise.all([api.getBots(), api.getTokens()]);
        if (cancelled) return;
        setBots(b);
        setTokens(tk);
        setAuthState('authed');
      } catch {
        if (!cancelled) {
          setAuthState('unauthed');
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [ingestStatus]);

  // Real-time status subscription via SSE (/admin/api/status/stream) with automatic 2s polling fallback
  useEffect(() => {
    if (authState !== 'authed') {
      return;
    }

    let closed = false;
    let pollTimer: number | null = null;
    let es: EventSource | null = null;

    const startPolling = () => {
      if (closed || pollTimer !== null) return;
      setStreamMode('polling');
      pollTimer = window.setInterval(async () => {
        try {
          const st = await api.getStatus();
          if (!closed) ingestStatus(st);
        } catch {
          // ignore transient poll errors; 401 handler handles logout
        }
      }, 2000);
    };

    const stopPolling = () => {
      if (pollTimer !== null) {
        window.clearInterval(pollTimer);
        pollTimer = null;
      }
    };

    try {
      es = new EventSource('/admin/api/status/stream', { withCredentials: true });
      es.addEventListener('status', (ev) => {
        if (closed) return;
        try {
          const parsed = JSON.parse((ev as MessageEvent<string>).data) as AdminStatusDto;
          stopPolling();
          setStreamMode('sse');
          ingestStatus(parsed);
        } catch {
          // ignore malformed payload
        }
      });
      es.onopen = () => {
        if (!closed) {
          stopPolling();
          setStreamMode('sse');
        }
      };
      es.onerror = () => {
        if (!closed) {
          startPolling();
        }
      };
    } catch {
      startPolling();
    }

    return () => {
      closed = true;
      stopPolling();
      es?.close();
    };
  }, [authState, ingestStatus]);

  // Close mobile drawer on Escape
  useEffect(() => {
    if (!mobileNavOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setMobileNavOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [mobileNavOpen]);

  const handleManualRefresh = async () => {
    setRefreshing(true);
    try {
      await loadCoreData();
    } catch (err) {
      notify(err instanceof Error ? err.message : t.app.refreshError, 'danger');
    } finally {
      setRefreshing(false);
    }
  };

  const handleLogout = async () => {
    try {
      await api.logout();
    } catch {
      // ignore error
    }
    setAuthState('unauthed');
    setStatus(null);
    setBots([]);
    setTokens([]);
  };

  const handleTabSelect = (next: NavTab) => {
    navigate(next);
    setMobileNavOpen(false);
  };

  if (authState === 'checking') {
    return (
      <div className="flex min-h-screen items-center justify-center bg-surface text-on-surface-variant">
        <div className="flex items-center gap-3 text-sm font-medium">
          <RefreshCw className="h-4 w-4 animate-spin text-primary" />
          <span>{t.app.connecting}</span>
        </div>
      </div>
    );
  }

  if (authState === 'unauthed') {
    return (
      <LoginView
        onSuccess={async () => {
          setAuthState('authed');
          try {
            await loadCoreData();
          } catch {
            // handled
          }
        }}
      />
    );
  }

  const navItems: {
    id: NavTab;
    label: string;
    icon: React.ComponentType<{ className?: string }>;
  }[] = [
    { id: 'dashboard', label: t.app.nav.dashboard, icon: LayoutDashboard },
    { id: 'bots', label: t.app.nav.bots, icon: Bot },
    { id: 'tokens', label: t.app.nav.tokens, icon: KeyRound },
    { id: 'security', label: t.app.nav.security, icon: ShieldAlert },
    { id: 'updates', label: t.app.nav.updates, icon: Radio },
    { id: 'audit', label: t.app.nav.audit, icon: FileSearch },
    { id: 'maintenance', label: t.app.nav.maintenance, icon: Wrench },
  ];

  const sup = status?.supervisor;
  const supStatusLabel = !sup?.enabled
    ? t.app.supervisorExternal
    : sup.running
      ? t.app.supervisorOnline
      : t.app.supervisorStopped;

  const currentNav = navItems.find((n) => n.id === tab) ?? navItems[0];

  const renderSidebarContent = () => (
    <div className="flex h-full flex-col">
      <div className="flex h-16 items-center gap-3 border-b border-outline-variant/60 px-5">
        <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-none bg-primary text-on-primary shadow-m3-1">
          <Activity className="h-5 w-5" />
        </div>
        <div className="min-w-0">
          <div className="text-sm font-semibold tracking-tight text-on-surface">MangoBox</div>
          <div className="text-[11px] text-on-surface-variant">{t.app.gatewaySubtitle}</div>
        </div>
      </div>

      <nav className="flex-1 space-y-1 p-3" aria-label="Primary navigation">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = tab === item.id;
          const href = tabToHref(item.id);
          return (
            <a
              key={item.id}
              href={href}
              onClick={(e) => {
                if (!e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey && e.button === 0) {
                  e.preventDefault();
                  handleTabSelect(item.id);
                }
              }}
              aria-current={active ? 'page' : undefined}
              className={`flex min-h-[44px] w-full items-center gap-3 rounded-none px-4 py-2 text-sm font-medium transition duration-150 ${
                active
                  ? 'bg-primary-container text-on-primary-container font-semibold'
                  : 'text-on-surface-variant hover:bg-surface-high hover:text-on-surface'
              }`}
            >
              <Icon className="h-4 w-4 shrink-0" />
              <span className="truncate">{item.label}</span>
            </a>
          );
        })}
      </nav>

      <div className="border-t border-outline-variant/60 p-3 space-y-3">
        <div className="rounded-none border border-outline-variant/60 bg-surface-container px-3.5 py-2.5 text-xs">
          <div className="flex items-center justify-between text-on-surface-variant">
            <span>{t.app.supervisorLabel}</span>
            <span className="font-mono text-[11px] font-medium text-on-surface">
              {supStatusLabel}
            </span>
          </div>
          <div className="mt-1.5 flex items-center justify-between text-[11px] text-on-surface-variant">
            <span>
              {bots.length} {t.dashboard.botsCount(bots.length)}
            </span>
            <span>
              {tokens.length} {t.dashboard.tokensCount(tokens.length)}
            </span>
          </div>
        </div>

        <Button
          variant="ghost"
          className="w-full justify-start text-on-surface-variant"
          onClick={handleLogout}
        >
          <LogOut className="h-4 w-4" />
          <span>{t.app.signOut}</span>
        </Button>
      </div>
    </div>
  );

  return (
    <div className="min-h-screen bg-surface text-on-surface flex">
      {/* Desktop Navigation Drawer (sticky full-height rail) */}
      <aside className="hidden lg:flex lg:sticky lg:top-0 lg:h-screen lg:w-64 lg:shrink-0 lg:flex-col lg:overflow-y-auto border-r border-outline-variant/70 bg-surface-low">
        {renderSidebarContent()}
      </aside>

      {/* Mobile Navigation Sheet */}
      {mobileNavOpen && (
        <div className="fixed inset-0 z-50 lg:hidden flex">
          <div
            className="fixed inset-0 bg-black/50 backdrop-blur-[2px]"
            onClick={() => setMobileNavOpen(false)}
          />
          <div className="relative flex w-72 max-w-[85vw] flex-col border-r border-outline-variant bg-surface-low shadow-m3-3">
            <button
              type="button"
              onClick={() => setMobileNavOpen(false)}
              className="absolute right-3 top-2.5 inline-flex h-11 w-11 items-center justify-center rounded-none text-on-surface-variant hover:bg-surface-high"
              aria-label={t.common.closeModal}
            >
              <X className="h-5 w-5" />
            </button>
            {renderSidebarContent()}
          </div>
        </div>
      )}

      {/* Main Content Shell */}
      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-30 flex h-16 items-center justify-between gap-2 border-b border-outline-variant/70 bg-surface-low/95 px-4 backdrop-blur sm:px-6">
          <div className="flex min-w-0 items-center gap-3">
            <button
              type="button"
              onClick={() => setMobileNavOpen(true)}
              className="inline-flex h-11 w-11 items-center justify-center rounded-none text-on-surface-variant hover:bg-surface-high lg:hidden"
              aria-label={t.app.toggleNav}
            >
              <Menu className="h-5 w-5" />
            </button>
            <div className="truncate text-sm font-semibold text-on-surface lg:hidden">
              MangoBox
            </div>
            <div className="hidden lg:flex items-center gap-2 text-sm text-on-surface-variant">
              <currentNav.icon className="h-4 w-4 text-primary" />
              <span className="font-semibold text-on-surface">{currentNav.label}</span>
            </div>
          </div>

          <div className="flex items-center gap-2 sm:gap-2.5">
            <ThemeToggle />
            <LangToggle />
            <Button
              variant="secondary"
              size="sm"
              onClick={handleManualRefresh}
              disabled={refreshing}
            >
              <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? 'animate-spin' : ''}`} />
              <span className="hidden sm:inline">{t.common.refresh}</span>
            </Button>
          </div>
        </header>

        <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-6 sm:px-6 sm:py-8">
          {tab === 'dashboard' && (
            <DashboardTab
              status={status}
              streamMode={streamMode}
              reqPerSec={reqPerSec}
              bots={bots}
              tokens={tokens}
            />
          )}
          {tab === 'bots' && (
            <BotsTab bots={bots} onReload={loadCoreData} onNotify={notify} />
          )}
          {tab === 'tokens' && (
            <TokensTab
              bots={bots}
              tokens={tokens}
              publicBaseUrl={status?.public_base_url}
              onReload={loadCoreData}
              onNotify={notify}
            />
          )}
          {tab === 'security' && (
            <SecurityTab bots={bots} onNotify={notify} />
          )}
          {tab === 'updates' && <UpdatesTab bots={bots} tokens={tokens} onNotify={notify} />}
          {tab === 'audit' && <AuditTab bots={bots} tokens={tokens} onNotify={notify} />}
          {tab === 'maintenance' && (
            <MaintenanceTab
              status={status}
              bots={bots}
              onReloadStatus={loadCoreData}
              onNotify={notify}
            />
          )}
        </main>
      </div>

      {/* Material Snackbar / Toast */}
      {toast && (
        <div
          role="status"
          className={`fixed bottom-4 right-4 z-50 flex max-w-sm items-center gap-2.5 rounded-none border px-4 py-3 text-sm font-medium shadow-m3-3 ${
            toast.kind === 'success'
              ? 'border-on-success-container/25 bg-success-container text-on-success-container'
              : 'border-on-error-container/25 bg-error-container text-on-error-container'
          }`}
        >
          {toast.kind === 'success' ? (
            <CheckCircle2 className="h-4 w-4 shrink-0" />
          ) : (
            <AlertCircle className="h-4 w-4 shrink-0" />
          )}
          <span>{toast.message}</span>
        </div>
      )}
    </div>
  );
}
