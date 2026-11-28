/** @type {import('tailwindcss').Config} */
const withOpacity = (cssVar) => `rgb(var(${cssVar}) / <alpha-value>)`;

export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        surface: {
          DEFAULT: withOpacity('--md-surface'),
          low: withOpacity('--md-surface-low'),
          container: withOpacity('--md-surface-container'),
          high: withOpacity('--md-surface-high'),
        },
        'on-surface': {
          DEFAULT: withOpacity('--md-on-surface'),
          variant: withOpacity('--md-on-surface-variant'),
        },
        outline: {
          DEFAULT: withOpacity('--md-outline'),
          variant: withOpacity('--md-outline-variant'),
        },
        primary: {
          DEFAULT: withOpacity('--md-primary'),
          container: withOpacity('--md-primary-container'),
        },
        'on-primary': {
          DEFAULT: withOpacity('--md-on-primary'),
          container: withOpacity('--md-on-primary-container'),
        },
        'success-container': withOpacity('--md-success-container'),
        'on-success-container': withOpacity('--md-on-success-container'),
        'warning-container': withOpacity('--md-warning-container'),
        'on-warning-container': withOpacity('--md-on-warning-container'),
        error: {
          DEFAULT: withOpacity('--md-error'),
          container: withOpacity('--md-error-container'),
        },
        'on-error': {
          DEFAULT: withOpacity('--md-on-error'),
          container: withOpacity('--md-on-error-container'),
        },
        'code-bg': withOpacity('--md-code-bg'),
        'code-fg': withOpacity('--md-code-fg'),
      },
      fontFamily: {
        sans: [
          'Inter',
          'ui-sans-serif',
          'system-ui',
          '-apple-system',
          'BlinkMacSystemFont',
          'Segoe UI',
          'Roboto',
          'sans-serif',
        ],
        mono: [
          'JetBrains Mono',
          'ui-monospace',
          'SFMono-Regular',
          'Menlo',
          'Monaco',
          'Consolas',
          'monospace',
        ],
      },
      boxShadow: {
        'm3-1': '0 1px 2px rgba(0, 0, 0, 0.08), 0 1px 3px 1px rgba(0, 0, 0, 0.04)',
        'm3-2': '0 2px 6px 2px rgba(0, 0, 0, 0.08), 0 1px 2px rgba(0, 0, 0, 0.06)',
        'm3-3': '0 4px 12px 4px rgba(0, 0, 0, 0.12), 0 2px 4px rgba(0, 0, 0, 0.08)',
      },
    },
  },
  plugins: [],
};
