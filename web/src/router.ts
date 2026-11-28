import { useCallback, useEffect, useState } from 'react';
import type { NavTab } from './types';

const TAB_ROUTES: Record<NavTab, string> = {
  dashboard: '/admin/',
  bots: '/admin/bots',
  tokens: '/admin/tokens',
  security: '/admin/security',
  updates: '/admin/updates',
  audit: '/admin/audit',
  maintenance: '/admin/maintenance',
};

export function tabToHref(tab: NavTab): string {
  return TAB_ROUTES[tab];
}

export function pathToTab(pathname: string): NavTab {
  const clean = pathname.replace(/\/+$/, '') || '/admin';
  const sub = clean.startsWith('/admin/')
    ? clean.slice('/admin/'.length)
    : clean === '/admin'
      ? ''
      : clean.replace(/^\/+/, '');
  const seg = sub.split('/')[0]?.toLowerCase() ?? '';
  switch (seg) {
    case '':
    case 'dashboard':
      return 'dashboard';
    case 'bots':
      return 'bots';
    case 'tokens':
      return 'tokens';
    case 'security':
      return 'security';
    case 'updates':
      return 'updates';
    case 'audit':
      return 'audit';
    case 'maintenance':
      return 'maintenance';
    default:
      return 'dashboard';
  }
}

export function useRouteTab(): [NavTab, (next: NavTab, replace?: boolean) => void] {
  const [tab, setTab] = useState<NavTab>(() => {
    if (typeof window === 'undefined') return 'dashboard';
    return pathToTab(window.location.pathname);
  });

  useEffect(() => {
    const onPopState = () => {
      setTab(pathToTab(window.location.pathname));
    };
    window.addEventListener('popstate', onPopState);
    return () => window.removeEventListener('popstate', onPopState);
  }, []);

  const navigate = useCallback((next: NavTab, replace = false) => {
    const targetHref = tabToHref(next);
    setTab(next);
    if (typeof window !== 'undefined' && window.location.pathname !== targetHref) {
      if (replace) {
        window.history.replaceState({ tab: next }, '', targetHref);
      } else {
        window.history.pushState({ tab: next }, '', targetHref);
      }
    }
  }, []);

  return [tab, navigate];
}
