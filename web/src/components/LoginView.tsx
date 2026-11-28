import { useState, type FormEvent } from 'react';
import { Lock, LogIn, ShieldCheck } from 'lucide-react';
import { api, ApiError } from '../api';
import { useI18n } from '../i18n';
import { Button, Card, Field, Input, LangToggle, ThemeToggle } from './ui';

export function LoginView({ onSuccess }: { onSuccess: () => void }) {
  const { t } = useI18n();
  const [username, setUsername] = useState('admin');
  const [password, setPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setLoading(true);
    try {
      await api.login(username.trim(), password);
      onSuccess();
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        setError(t.login.invalidCredentials);
      } else if (err instanceof Error) {
        setError(err.message);
      } else {
        setError(t.login.networkError);
      }
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="min-h-screen flex flex-col justify-between bg-surface px-4 py-6 text-on-surface">
      <div className="mx-auto flex w-full max-w-5xl items-center justify-end gap-2">
        <ThemeToggle />
        <LangToggle />
      </div>

      <div className="mx-auto w-full max-w-md my-auto py-8">
        <div className="mb-7 text-center">
          <div className="mx-auto mb-4 flex h-12 w-12 items-center justify-center rounded-none bg-primary-container text-on-primary-container shadow-m3-1">
            <ShieldCheck className="h-6 w-6" />
          </div>
          <div className="flex items-center justify-center gap-2">
            <h1 className="text-2xl font-semibold tracking-tight text-on-surface">
              MangoBox
            </h1>
            <span className="rounded-none border border-primary/25 bg-primary-container px-2.5 py-0.5 text-[11px] font-semibold uppercase tracking-wide text-on-primary-container">
              {t.login.adminBadge}
            </span>
          </div>
          <p className="mt-1.5 text-sm text-on-surface-variant">{t.login.subtitle}</p>
        </div>

        <Card className="p-6 sm:p-7 shadow-m3-2">
          <div className="mb-5 flex items-center gap-2 text-sm font-semibold text-on-surface">
            <Lock className="h-4 w-4 text-primary" />
            <span>{t.login.heading}</span>
          </div>

          <form onSubmit={handleSubmit} className="space-y-4">
            <Field label={t.login.username} htmlFor="login-username">
              <Input
                id="login-username"
                autoComplete="username"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                required
              />
            </Field>

            <Field label={t.login.password} htmlFor="login-password">
              <Input
                id="login-password"
                type="password"
                autoComplete="current-password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                required
                autoFocus
              />
            </Field>

            {error && (
              <div
                role="alert"
                className="rounded-none border border-on-error-container/25 bg-error-container px-3.5 py-2.5 text-xs font-medium text-on-error-container"
              >
                {error}
              </div>
            )}

            <Button
              type="submit"
              variant="primary"
              className="w-full"
              disabled={loading || !username.trim() || !password}
            >
              <LogIn className="h-4 w-4" />
              <span>{loading ? t.login.authenticating : t.login.signIn}</span>
            </Button>
          </form>

          <p className="mt-5 border-t border-outline-variant/60 pt-4 text-center text-[11px] text-on-surface-variant">
            {t.login.securityNote}
          </p>
        </Card>
      </div>

      <div />
    </div>
  );
}
