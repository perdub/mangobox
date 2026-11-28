import React, { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  Bot,
  FileText,
  KeyRound,
  LayoutDashboard,
  LogOut,
  Menu,
  Radio,
  Terminal,
  Wrench,
  X,
} from 'lucide-react';
import { api, ApiError, setUnauthorizedHandler } from './api';
import { AuditTab } from './components/AuditTab';
import { BotsTab } from './components/BotsTab';
import { DashboardTab } from './components/DashboardTab';
import { LoginView } from './components/LoginView';
import { MaintenanceTab } from './components/MaintenanceTab';
import { TokensTab } from './components/TokensTab';
import { UpdatesTab } from './components/UpdatesTab';
import { LangToggle } from './components/ui';
import { useI18n } from './i18n';
import type { AdminStatusDto, BotPublicDto, NavTab, TokenPublicDto } from './types';

interface NavItemConfig {
  id: NavTab;
  icon: React.ComponentType<{ className?: string }>;
}

const NAV_ITEMS: NavItemConfig[] = [
  { id: 'dashboard', icon: LayoutDashboard },
  { id: 'bots', icon: Bot },
  { id: 'tokens', icon: KeyRound },
  { id: 'updates', icon: Radio },
  { id: 'audit', icon: FileText },
  { id: 'maintenance', icon: Wrench },
];

export function App() {
  const { t } = useI18n();
  const [authState, setAuthState] = useState<'checking' | 'unauthenticated' | 'authenticated'>(
    'checking',
  );
  const [activeTab, setActiveTab] = useState<NavTab>('dashboard');
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

  const [status, setStatus] = useState<AdminStatusDto | null>(null);
  const [bots, setBots] = useState<BotPublicDto[]>([]);
  const [tokens, setTokens] = useState<TokenPublicDto[]>([]);
  const [loading, setLoading] = useState(false);

  const [toast, setToast] = useState<{
    message: string;
    tone: 'success' | 'danger';
  } | null>(null);

  const notify = useCallback((message: string, tone: 'success' | 'danger' = 'success') => {
    setToast({ message, tone });
    window.setTimeout(() => {
      setToast((curr) => (curr?.message === message ? null : curr));
    }, 4000);
  }, []);

  useEffect(() => {
    setUnauthorizedHandler(() => {
      setAuthState('unauthenticated');
      setStatus(null);
      setBots([]);
      setTokens([]);
    });
    return () => setUnauthorizedHandler(null);
  }, []);

  const loadCoreData = useCallback(async () => {
    setLoading(true);
    try {
      const [s, b, tokenList] = await Promise.all([
        api.getStatus(),
        api.getBots(),
        api.getTokens(),
      ]);
      setStatus(s);
      setBots(b);
      setTokens(tokenList);
      setAuthState('authenticated');
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        setAuthState('unauthenticated');
      } else {
        setAuthState('authenticated');
        notify(
          err instanceof ApiError ? err.message : t.app.refreshError,
          'danger',
        );
      }
    } finally {
      setLoading(false);
    }
  }, [notify, t.app.refreshError]);

  useEffect(() => {
    void loadCoreData();
  }, [loadCoreData]);

  async function handleLogout() {
    try {
      await api.logout();
    } catch {
      // clear locally regardless
    }
    setAuthState('unauthenticated');
    setStatus(null);
    setBots([]);
    setTokens([]);
  }

  if (authState === 'checking') {
    return (
      <div className="min-h-screen bg-[#0B0D14] flex items-center justify-center">
        <div className="flex items-center gap-3 text-sm text-slate-400">
          <Activity className="h-4 w-4 animate-pulse text-[#F59E0B]" />
          <span>{t.app.connecting}</span>
        </div>
      </div>
    );
  }

  if (authState === 'unauthenticated') {
    return <LoginView onSuccess={() => void loadCoreData()} />;
  }

  const supRunning = status?.supervisor.enabled ? status.supervisor.running : null;

  return (
    <div className="min-h-screen bg-[#0B0D14] text-slate-100 flex flex-col lg:flex-row">
      {/* Mobile Header */}
      <header className="flex items-center justify-between border-b border-[#22283A] bg-[#131722] px-4 py-3 lg:hidden">
        <div className="flex items-center gap-2">
          <Terminal className="h-5 w-5 text-[#F59E0B]" />
          <span className="font-bold text-white">MangoBox</span>
        </div>
        <div className="flex items-center gap-2">
          <LangToggle />
          <button
            type="button"
            onClick={() => setMobileNavOpen((v) => !v)}
            className="rounded-lg border border-[#22283A] p-1.5 text-slate-300"
            aria-label={t.app.toggleNav}
          >
            {mobileNavOpen ? <X className="h-5 w-5" /> : <Menu className="h-5 w-5" />}
          </button>
        </div>
      </header>

      {/* Sidebar */}
      <aside
        className={`${
          mobileNavOpen ? 'flex' : 'hidden'
        } lg:flex w-full lg:w-60 shrink-0 flex-col justify-between border-b lg:border-b-0 lg:border-r border-[#22283A] bg-[#131722]`}
      >
        <div className="p-4 space-y-6">
          <div className="hidden lg:flex items-center justify-between">
            <div className="flex items-center gap-2.5">
              <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-[#F59E0B]/40 bg-[#F59E0B]/10">
                <Terminal className="h-4 w-4 text-[#F59E0B]" />
              </div>
              <div>
                <div className="text-sm font-bold tracking-tight text-white">MangoBox</div>
                <div className="text-[10px] font-mono uppercase tracking-wider text-[#F472B6]">
                  {t.app.gatewaySubtitle}
                </div>
              </div>
            </div>
          </div>

          <nav className="space-y-1">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const active = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => {
                    setActiveTab(item.id);
                    setMobileNavOpen(false);
                  }}
                  className={`w-full flex items-center justify-between rounded-lg px-3 py-2 text-xs font-medium transition-colors ${
                    active
                      ? 'bg-[#181D2B] text-white border border-[#22283A]'
                      : 'text-slate-400 hover:bg-[#181D2B]/60 hover:text-slate-200 border border-transparent'
                  }`}
                >
                  <span className="flex items-center gap-2.5">
                    <Icon
                      className={`h-4 w-4 ${active ? 'text-[#F59E0B]' : 'text-slate-500'}`}
                    />
                    {t.app.nav[item.id]}
                  </span>
                  {item.id === 'bots' && (
                    <span className="font-mono text-[11px] text-slate-500 tabular-nums">
                      {bots.length}
                    </span>
                  )}
                  {item.id === 'tokens' && (
                    <span className="font-mono text-[11px] text-slate-500 tabular-nums">
                      {tokens.length}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        <div className="border-t border-[#22283A] p-4 space-y-3">
          <div className="hidden lg:flex items-center justify-between text-[11px] text-slate-400">
            <span>{t.common.language}</span>
            <LangToggle />
          </div>

          <div className="flex items-center justify-between text-[11px] text-slate-400">
            <span>{t.app.supervisorLabel}</span>
            {supRunning === null ? (
              <span className="font-mono text-slate-500">{t.app.supervisorExternal}</span>
            ) : supRunning ? (
              <span className="inline-flex items-center gap-1 text-[#34D399]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#34D399]" />
                {t.app.supervisorOnline}
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 text-[#FB7185]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#FB7185]" />
                {t.app.supervisorStopped}
              </span>
            )}
          </div>

          <button
            type="button"
            onClick={handleLogout}
            className="flex w-full items-center justify-center gap-2 rounded-lg border border-[#22283A] bg-[#0B0D14] px-3 py-2 text-xs font-medium text-slate-300 transition-colors hover:border-[#FB7185]/40 hover:text-[#FB7185]"
          >
            <LogOut className="h-3.5 w-3.5" />
            {t.app.signOut}
          </button>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 min-w-0 p-4 sm:p-6 lg:p-7">
        <div className="mx-auto max-w-6xl">
          {activeTab === 'dashboard' && (
            <DashboardTab
              status={status}
              loading={loading}
              onRefresh={() => void loadCoreData()}
            />
          )}

          {activeTab === 'bots' && (
            <BotsTab
              bots={bots}
              onReload={loadCoreData}
              onNotify={notify}
            />
          )}

          {activeTab === 'tokens' && (
            <TokensTab
              bots={bots}
              tokens={tokens}
              publicBaseUrl={status?.public_base_url}
              onReload={loadCoreData}
              onNotify={notify}
            />
          )}

          {activeTab === 'updates' && (
            <UpdatesTab bots={bots} tokens={tokens} onNotify={notify} />
          )}

          {activeTab === 'audit' && (
            <AuditTab bots={bots} tokens={tokens} onNotify={notify} />
          )}

          {activeTab === 'maintenance' && (
            <MaintenanceTab
              bots={bots}
              status={status}
              onReloadStatus={loadCoreData}
              onNotify={notify}
            />
          )}
        </div>
      </main>

      {/* Toast Notification */}
      {toast && (
        <div className="fixed bottom-4 right-4 z-50 max-w-sm">
          <div
            className={`rounded-lg border px-4 py-2.5 text-xs font-medium shadow-xl ${
              toast.tone === 'danger'
                ? 'border-[#FB7185]/40 bg-[#131722] text-[#FB7185]'
                : 'border-[#34D399]/40 bg-[#131722] text-[#34D399]'
            }`}
          >
            {toast.message}
          </div>
        </div>
      )}
    </div>
  );
}

export default App;
