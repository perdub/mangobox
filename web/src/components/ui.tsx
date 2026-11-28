import { useEffect, useState, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from 'react';
import { Check, Copy, Moon, Sun, X } from 'lucide-react';
import { useI18n } from '../i18n';
import { useTheme } from '../theme';

export type BadgeTone = 'neutral' | 'primary' | 'success' | 'warning' | 'danger';

const BADGE_CLASSES: Record<BadgeTone, string> = {
  neutral: 'bg-surface-container text-on-surface-variant border-outline-variant',
  primary: 'bg-primary-container text-on-primary-container border-primary/25',
  success: 'bg-success-container text-on-success-container border-on-success-container/20',
  warning: 'bg-warning-container text-on-warning-container border-on-warning-container/20',
  danger: 'bg-error-container text-on-error-container border-on-error-container/25',
};

export function Badge({
  tone = 'neutral',
  children,
  className = '',
}: {
  tone?: BadgeTone;
  children: ReactNode;
  className?: string;
}) {
  return (
    <span
      className={`inline-flex items-center gap-1 rounded-none border px-2.5 py-0.5 text-xs font-medium tracking-tight ${BADGE_CLASSES[tone]} ${className}`}
    >
      {children}
    </span>
  );
}

export function Card({
  children,
  className = '',
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={`rounded-none border border-outline-variant/70 bg-surface-low shadow-m3-1 ${className}`}
    >
      {children}
    </div>
  );
}

type ButtonVariant = 'primary' | 'tonal' | 'secondary' | 'ghost' | 'danger';
type ButtonSize = 'sm' | 'md';

export function Button({
  variant = 'secondary',
  size = 'md',
  children,
  className = '',
  type = 'button',
  ...props
}: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: ButtonVariant;
  size?: ButtonSize;
}) {
  const variantCls: Record<ButtonVariant, string> = {
    primary:
      'rounded-none bg-primary text-on-primary hover:opacity-90 font-semibold border border-transparent shadow-m3-1',
    tonal:
      'rounded-none bg-primary-container text-on-primary-container hover:opacity-90 font-medium border border-transparent',
    secondary:
      'rounded-none bg-surface-container hover:bg-surface-high text-on-surface border border-outline-variant font-medium',
    ghost:
      'rounded-none bg-transparent hover:bg-surface-high text-on-surface-variant hover:text-on-surface border border-transparent font-medium',
    danger:
      'rounded-none bg-error-container hover:opacity-90 text-on-error-container border border-on-error-container/25 font-medium',
  };

  const sizeCls: Record<ButtonSize, string> = {
    sm: 'px-3 py-1.5 text-xs min-h-[34px]',
    md: 'px-4 py-2 text-sm min-h-[40px]',
  };

  return (
    <button
      type={type}
      className={`inline-flex items-center justify-center gap-2 whitespace-nowrap transition duration-150 disabled:cursor-not-allowed disabled:opacity-50 ${variantCls[variant]} ${sizeCls[size]} ${className}`}
      {...props}
    >
      {children}
    </button>
  );
}

export function Input({
  className = '',
  ...props
}: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      className={`w-full min-h-[40px] rounded-none border border-outline-variant bg-surface-low px-3 py-2 text-sm text-on-surface placeholder-on-surface-variant/60 transition duration-150 focus:border-primary focus:outline-none focus:ring-2 focus:ring-primary/25 ${className}`}
      {...props}
    />
  );
}

export function Select({
  className = '',
  children,
  ...props
}: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select
      className={`w-full min-h-[40px] rounded-none border border-outline-variant bg-surface-low px-3 py-2 text-sm text-on-surface transition duration-150 focus:border-primary focus:outline-none focus:ring-2 focus:ring-primary/25 ${className}`}
      {...props}
    >
      {children}
    </select>
  );
}

export function Field({
  label,
  hint,
  htmlFor,
  children,
}: {
  label: string;
  hint?: string;
  htmlFor?: string;
  children: ReactNode;
}) {
  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <label htmlFor={htmlFor} className="text-xs font-medium text-on-surface">
          {label}
        </label>
        {hint && <span className="text-[11px] text-on-surface-variant">{hint}</span>}
      </div>
      {children}
    </div>
  );
}

export function Modal({
  open,
  onClose,
  title,
  subtitle,
  maxWidth = 'max-w-xl',
  children,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  subtitle?: string;
  maxWidth?: string;
  children: ReactNode;
}) {
  const { t } = useI18n();

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-3 backdrop-blur-[2px] sm:p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <div
        className={`relative flex max-h-[90vh] w-full flex-col overflow-hidden rounded-none border border-outline-variant bg-surface-low shadow-m3-3 ${maxWidth}`}
      >
        <div className="flex items-start justify-between gap-4 border-b border-outline-variant/60 px-6 py-4">
          <div className="min-w-0">
            <h2 className="text-base font-semibold text-on-surface">{title}</h2>
            {subtitle && (
              <p className="mt-0.5 text-xs text-on-surface-variant">{subtitle}</p>
            )}
          </div>
          <button
            type="button"
            onClick={onClose}
            className="inline-flex h-11 w-11 shrink-0 items-center justify-center rounded-none text-on-surface-variant transition hover:bg-surface-high hover:text-on-surface"
            aria-label={t.common.closeModal}
          >
            <X className="h-5 w-5" />
          </button>
        </div>
        <div className="overflow-y-auto px-6 py-5">{children}</div>
      </div>
    </div>
  );
}

export function CopyButton({
  value,
  label,
  size = 'sm',
}: {
  value: string;
  label?: string;
  size?: ButtonSize;
}) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // clipboard unavailable
    }
  };

  return (
    <Button variant="secondary" size={size} onClick={handleCopy}>
      {copied ? (
        <>
          <Check className="h-3.5 w-3.5 text-on-success-container" />
          <span className="text-on-success-container">{t.common.copied}</span>
        </>
      ) : (
        <>
          <Copy className="h-3.5 w-3.5" />
          <span>{label ?? t.common.copy}</span>
        </>
      )}
    </Button>
  );
}

export function LangToggle({ className = '' }: { className?: string }) {
  const { lang, setLang, t } = useI18n();

  return (
    <div
      className={`inline-flex items-center rounded-none border border-outline-variant bg-surface-container p-0.5 text-xs font-medium ${className}`}
      role="group"
      aria-label={t.common.language}
    >
      {(['en', 'ru'] as const).map((code) => {
        const active = lang === code;
        return (
          <button
            key={code}
            type="button"
            onClick={() => setLang(code)}
            aria-pressed={active}
            className={`min-h-[32px] rounded-none px-3 py-1 transition duration-150 ${
              active
                ? 'bg-primary-container text-on-primary-container font-semibold'
                : 'text-on-surface-variant hover:text-on-surface'
            }`}
          >
            {code.toUpperCase()}
          </button>
        );
      })}
    </div>
  );
}

export function ThemeToggle({ className = '' }: { className?: string }) {
  const { theme, toggleTheme } = useTheme();
  const { t } = useI18n();
  const isDark = theme === 'dark';

  return (
    <button
      type="button"
      onClick={toggleTheme}
      aria-label={`${t.common.themeLabel}: ${isDark ? t.common.darkTheme : t.common.lightTheme}`}
      title={isDark ? t.common.lightTheme : t.common.darkTheme}
      className={`inline-flex min-h-[36px] items-center gap-1.5 rounded-none border border-outline-variant bg-surface-container px-3 py-1 text-xs font-medium text-on-surface transition duration-150 hover:bg-surface-high ${className}`}
    >
      {isDark ? <Sun className="h-3.5 w-3.5" /> : <Moon className="h-3.5 w-3.5" />}
      <span>{isDark ? t.common.darkTheme : t.common.lightTheme}</span>
    </button>
  );
}

export function EmptyState({
  icon,
  title,
  description,
  action,
}: {
  icon: ReactNode;
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center justify-center rounded-none border border-dashed border-outline-variant bg-surface-low px-6 py-12 text-center">
      <div className="mb-3 flex h-12 w-12 items-center justify-center rounded-none bg-primary-container text-on-primary-container">
        {icon}
      </div>
      <h3 className="text-sm font-semibold text-on-surface">{title}</h3>
      <p className="mt-1 max-w-md text-xs text-on-surface-variant">{description}</p>
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}
