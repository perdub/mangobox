import React, { useState } from 'react';
import { Lock, ShieldCheck, Terminal } from 'lucide-react';
import { api, ApiError } from '../api';
import { useI18n } from '../i18n';
import { Button, Card, Field, Input, LangToggle } from './ui';

export function LoginView({ onSuccess }: { onSuccess: () => void }) {
  const { t } = useI18n();
  const [username, setUsername] = useState('admin');
  const [password, setPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setLoading(true);
    try {
      await api.login(username.trim(), password);
      onSuccess();
    } catch (err) {
      if (err instanceof ApiError) {
        setError(err.status === 401 ? t.login.invalidCredentials : err.message);
      } else {
        setError(t.login.networkError);
      }
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="relative min-h-screen bg-[#0B0D14] flex flex-col items-center justify-center p-4">
      <div className="absolute top-4 right-4">
        <LangToggle />
      </div>

      <div className="w-full max-w-md space-y-6">
        <div className="flex flex-col items-center text-center">
          <div className="mb-4 flex h-12 w-12 items-center justify-center rounded-2xl border border-[#F59E0B]/40 bg-[#F59E0B]/10 shadow-lg shadow-[#F59E0B]/10">
            <Terminal className="h-6 w-6 text-[#F59E0B]" />
          </div>
          <div className="flex items-center gap-2">
            <h1 className="text-2xl font-bold tracking-tight text-white">MangoBox</h1>
            <span className="rounded border border-[#F472B6]/30 bg-[#F472B6]/10 px-1.5 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-wider text-[#F472B6]">
              {t.login.adminBadge}
            </span>
          </div>
          <p className="mt-1.5 text-xs text-slate-400">{t.login.subtitle}</p>
        </div>

        <Card className="p-6">
          <form onSubmit={handleSubmit} className="space-y-4">
            <div className="flex items-center gap-2 border-b border-[#22283A] pb-3">
              <Lock className="h-4 w-4 text-[#38BDF8]" />
              <span className="text-sm font-medium text-slate-200">{t.login.heading}</span>
            </div>

            {error && (
              <div className="rounded-lg border border-[#FB7185]/40 bg-[#FB7185]/10 px-3 py-2 text-xs text-[#FB7185]">
                {error}
              </div>
            )}

            <Field label={t.login.username}>
              <Input
                type="text"
                autoComplete="username"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                placeholder="admin"
                required
              />
            </Field>

            <Field label={t.login.password}>
              <Input
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="••••••••••••"
                required
              />
            </Field>

            <Button type="submit" variant="primary" className="w-full" disabled={loading}>
              {loading ? t.login.authenticating : t.login.signIn}
            </Button>
          </form>
        </Card>

        <div className="flex items-center justify-center gap-2 text-[11px] text-slate-500">
          <ShieldCheck className="h-3.5 w-3.5 text-[#34D399]" />
          <span>{t.login.securityNote}</span>
        </div>
      </div>
    </div>
  );
}
