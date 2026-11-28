import React, { useEffect, useState } from 'react';
import { Check, Copy, X } from 'lucide-react';
import { useI18n } from '../i18n';

export type BadgeTone = 'neutral' | 'pink' | 'sky' | 'mango' | 'success' | 'danger';

const TONE_CLASSES: Record<BadgeTone, string> = {
  neutral: 'bg-slate-800/80 text-slate-300 border-[#22283A]',
  pink: 'bg-[#F472B6]/15 text-[#F472B6] border-[#F472B6]/30',
  sky: 'bg-[#38BDF8]/15 text-[#38BDF8] border-[#38BDF8]/30',
  mango: 'bg-[#F59E0B]/15 text-[#F59E0B] border-[#F59E0B]/30',
  success: 'bg-[#34D399]/15 text-[#34D399] border-[#34D399]/30',
  danger: 'bg-[#FB7185]/15 text-[#FB7185] border-[#FB7185]/30',
};

export function Badge({
  children,
  tone = 'neutral',
  className = '',
}: {
  children: React.ReactNode;
  tone?: BadgeTone;
  className?: string;
}) {
  return (
    <span
      className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] font-medium leading-4 ${TONE_CLASSES[tone]} ${className}`}
    >
      {children}
    </span>
  );
}

export function Card({
  children,
  className = '',
}: {
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <div
      className={`rounded-xl border border-[#22283A] bg-[#131722] shadow-sm ${className}`}
    >
      {children}
    </div>
  );
}

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'danger' | 'ghost';
  size?: 'sm' | 'md';
}

export function Button({
  variant = 'secondary',
  size = 'md',
  className = '',
  children,
  ...rest
}: ButtonProps) {
  const sizeCls = size === 'sm' ? 'px-2.5 py-1.5 text-xs' : 'px-3.5 py-2 text-sm';
  const variantCls =
    variant === 'primary'
      ? 'bg-[#F59E0B] text-[#0B0D14] font-semibold hover:bg-[#fbbf24] border border-transparent'
      : variant === 'danger'
        ? 'bg-[#FB7185]/15 text-[#FB7185] border border-[#FB7185]/30 hover:bg-[#FB7185]/25'
        : variant === 'ghost'
          ? 'bg-transparent text-slate-300 border border-transparent hover:bg-[#181D2B] hover:text-white'
          : 'bg-[#181D2B] text-slate-200 border border-[#22283A] hover:border-[#34405E] hover:bg-[#1E2436]';

  return (
    <button
      {...rest}
      className={`inline-flex items-center justify-center gap-1.5 rounded-lg transition-colors disabled:opacity-50 disabled:cursor-not-allowed ${sizeCls} ${variantCls} ${className}`}
    >
      {children}
    </button>
  );
}

export function Input({
  className = '',
  ...rest
}: React.InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      {...rest}
      className={`w-full rounded-lg border border-[#22283A] bg-[#0B0D14] px-3 py-2 text-sm text-slate-100 placeholder-slate-500 outline-none transition-colors focus:border-[#38BDF8] ${className}`}
    />
  );
}

export function Select({
  className = '',
  children,
  ...rest
}: React.SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select
      {...rest}
      className={`w-full rounded-lg border border-[#22283A] bg-[#0B0D14] px-3 py-2 text-sm text-slate-100 outline-none transition-colors focus:border-[#38BDF8] ${className}`}
    >
      {children}
    </select>
  );
}

export function Field({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: React.ReactNode;
}) {
  return (
    <label className="block space-y-1.5">
      <span className="block text-xs font-medium text-slate-300">{label}</span>
      {children}
      {hint && <span className="block text-[11px] text-slate-500">{hint}</span>}
    </label>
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
  children: React.ReactNode;
}) {
  const { t } = useI18n();

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className={`w-full ${maxWidth} max-h-[90vh] flex flex-col rounded-xl border border-[#22283A] bg-[#131722] shadow-2xl`}
      >
        <div className="flex items-start justify-between gap-4 border-b border-[#22283A] px-5 py-4">
          <div>
            <h2 className="text-base font-semibold text-white">{title}</h2>
            {subtitle && <p className="mt-0.5 text-xs text-slate-400">{subtitle}</p>}
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-[#181D2B] hover:text-white"
            aria-label={t.common.closeModal}
          >
            <X className="h-4 w-4" />
          </button>
        </div>
        <div className="overflow-y-auto px-5 py-4">{children}</div>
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
  size?: 'sm' | 'md';
}) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // ignore clipboard errors
    }
  }

  return (
    <Button type="button" variant="secondary" size={size} onClick={handleCopy}>
      {copied ? (
        <>
          <Check className="h-3.5 w-3.5 text-[#34D399]" />
          <span className="text-[#34D399]">{t.common.copied}</span>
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
      className={`inline-flex items-center rounded-lg border border-[#22283A] bg-[#0B0D14] p-0.5 font-mono text-[11px] ${className}`}
      role="group"
      aria-label={t.common.language}
    >
      <button
        type="button"
        onClick={() => setLang('en')}
        aria-pressed={lang === 'en'}
        className={`rounded-md px-2 py-0.5 font-semibold transition-colors ${
          lang === 'en'
            ? 'bg-[#181D2B] text-[#38BDF8]'
            : 'text-slate-400 hover:text-slate-200'
        }`}
      >
        EN
      </button>
      <span className="px-0.5 text-slate-600 select-none">|</span>
      <button
        type="button"
        onClick={() => setLang('ru')}
        aria-pressed={lang === 'ru'}
        className={`rounded-md px-2 py-0.5 font-semibold transition-colors ${
          lang === 'ru'
            ? 'bg-[#181D2B] text-[#F472B6]'
            : 'text-slate-400 hover:text-slate-200'
        }`}
      >
        RU
      </button>
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  description,
  action,
}: {
  icon: React.ReactNode;
  title: string;
  description: string;
  action?: React.ReactNode;
}) {
  return (
    <Card className="flex flex-col items-center justify-center px-6 py-12 text-center">
      <div className="mb-3 rounded-xl border border-[#22283A] bg-[#0B0D14] p-3 text-slate-400">
        {icon}
      </div>
      <h3 className="text-sm font-semibold text-white">{title}</h3>
      <p className="mt-1 max-w-md text-xs text-slate-400">{description}</p>
      {action && <div className="mt-4">{action}</div>}
    </Card>
  );
}
