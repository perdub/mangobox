import React, { createContext, useContext, useEffect, useMemo, useState } from 'react';

export type Lang = 'en' | 'ru';

const STORAGE_KEY = 'mangobox_lang';

function detectInitialLang(): Lang {
  try {
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved === 'en' || saved === 'ru') return saved;
    if (typeof navigator !== 'undefined' && navigator.language?.toLowerCase().startsWith('ru')) {
      return 'ru';
    }
  } catch {
    // ignore storage/navigator errors
  }
  return 'en';
}

export interface DocLinkTranslation {
  title: string;
  desc: string;
  url: string;
}

export interface Translations {
  common: {
    refresh: string;
    cancel: string;
    saveChanges: string;
    saving: string;
    edit: string;
    enable: string;
    disable: string;
    enabled: string;
    disabled: string;
    copy: string;
    copied: string;
    closeModal: string;
    yes: string;
    no: string;
    none: string;
    loading: string;
    language: string;
    themeLabel: string;
    lightTheme: string;
    darkTheme: string;
  };
  login: {
    adminBadge: string;
    subtitle: string;
    heading: string;
    username: string;
    password: string;
    signIn: string;
    authenticating: string;
    invalidCredentials: string;
    networkError: string;
    securityNote: string;
  };
  app: {
    connecting: string;
    gatewaySubtitle: string;
    toggleNav: string;
    nav: {
      dashboard: string;
      bots: string;
      tokens: string;
      security: string;
      updates: string;
      audit: string;
      maintenance: string;
    };
    supervisorLabel: string;
    supervisorExternal: string;
    supervisorOnline: string;
    supervisorStopped: string;
    signOut: string;
    refreshError: string;
  };
  dashboard: {
    title: string;
    subtitle: string;
    liveSse: string;
    livePolling: string;
    liveReconnecting: string;
    reqPerSec: (rate: string) => string;
    liveTelemetry: string;
    totalTraffic: string;
    uptime: string;
    botsCount: (n: number) => string;
    tokensCount: (n: number) => string;
    apiRequests: string;
    reqOk: (n: string) => string;
    reqDenied: (n: string) => string;
    reqLimited: (n: string) => string;
    updatesPipeline: string;
    dispatchedToTokens: string;
    diskCache: string;
    janitorManaged: string;
    supervisorTitle: string;
    supervisorDisabled: string;
    supervisorRunning: string;
    supervisorStopped: string;
    pid: string;
    restarts: string;
    startedAt: string;
    endpointTitle: string;
    botApiCompatible: string;
    endpointDescBefore: string;
    endpointDescAfter: string;
    botApiPath: string;
    fileDownloadPath: string;
    docsTitle: string;
    externalReferences: string;
    docLinks: DocLinkTranslation[];
  };
  bots: {
    title: string;
    subtitle: string;
    addBot: string;
    emptyTitle: string;
    emptyDesc: string;
    ingressLabels: {
      managed_polling: string;
      managed_webhook: string;
      passthrough: string;
    };
    ingressDescriptions: {
      managed_polling: string;
      managed_webhook: string;
      passthrough: string;
    };
    tgId: string;
    token: string;
    offset: string;
    updated: string;
    webhookIngressUrl: string;
    ingressAria: (name: string) => string;
    syncWebhook: string;
    syncWebhookTitle: string;
    logoutCloud: string;
    logoutCloudTitle: string;
    addModalTitle: string;
    addModalSubtitle: string;
    realTokenLabel: string;
    realTokenHint: string;
    displayNameOptional: string;
    displayNameHint: string;
    displayNamePlaceholder: string;
    ingressModeLabel: string;
    logoutCloudTitleCheck: string;
    logoutCloudDesc: string;
    adding: string;
    editModalTitle: (name?: string) => string;
    displayName: string;
    replaceTokenLabel: string;
    replaceTokenHint: string;
    replaceTokenPlaceholder: string;
    deleteModalTitle: string;
    deleteModalSubtitle: string;
    deleteConfirmBefore: string;
    deleteConfirmAfter: string;
    deleting: string;
    deleteBot: string;
    toasts: {
      added: string;
      addFailed: string;
      updated: string;
      updateFailed: string;
      toggled: (name: string, enabled: boolean) => string;
      toggleFailed: string;
      ingressUpdated: (mode: string) => string;
      ingressFailed: string;
      synced: (handle: string) => string;
      syncFailed: string;
      loggedOut: (handle: string) => string;
      logoutFailed: string;
      deleted: string;
      deleteFailed: string;
    };
  };
  tokens: {
    title: string;
    subtitle: string;
    filterByBotAria: string;
    allBots: (count: number) => string;
    searchPlaceholder: string;
    clearSearchAria: string;
    statusAll: string;
    statusEnabled: string;
    statusDisabled: string;
    statusErrors: string;
    allModes: string;
    allSecurity: string;
    secAutoLock: string;
    secFirewall: string;
    secWebhook: string;
    secPolling: string;
    sortNewest: string;
    sortName: string;
    sortLastUsed: string;
    sortQueue: string;
    viewCards: string;
    viewTable: string;
    showingCount: (shown: number, total: number) => string;
    resetFilters: string;
    noMatchesTitle: string;
    noMatchesDesc: string;
    colToken: string;
    colPolicy: string;
    colRouting: string;
    colActivity: string;
    colActions: string;
    createButton: string;
    noBotsTitle: string;
    noBotsDesc: string;
    emptyTitle: string;
    emptyDesc: string;
    groupPrefix: string;
    botPrefix: string;
    rbacTitle: string;
    allowLabel: string;
    denyLabel: string;
    chatsLabel: string;
    rateStats: (rps: number, burst: number) => string;
    filesLabel: string;
    filtersTitle: string;
    updatesDisabled: string;
    allUpdatesAndChats: string;
    filterTypesPrefix: string;
    filterChatsPrefix: string;
    filterUsersPrefix: string;
    filterCmdsPrefix: string;
    filterCbPrefix: string;
    deliveryTitle: string;
    queuePrefix: string;
    secretLabel: string;
    secretConfigured: string;
    pollingModeBefore: string;
    pollingModeAfter: string;
    lastUsed: string;
    webhookError: string;
    rotate: string;
    rotateTitle: string;
    createModalTitle: string;
    createModalSubtitle: string;
    presetLabel: string;
    creating: string;
    createSubmit: string;
    editModalTitle: (name: string) => string;
    deleteModalTitle: string;
    deleteConfirmBefore: string;
    deleteConfirmMid: string;
    deleteConfirmAfter: string;
    deleting: string;
    deleteSubmit: string;
    form: {
      targetBot: string;
      tokenName: string;
      randomizeName: string;
      tokenComment: string;
      tokenCommentPlaceholder: string;
      rbacSection: string;
      allowMethods: string;
      allowMethodsHint: string;
      allowMethodsPlaceholder: string;
      denyMethods: string;
      allowedChatIds: string;
      allowedChatIdsHint: string;
      rateLimitRps: string;
      rateLimitBurst: string;
      allowFileDownload: string;
      tokenEnabled: string;
      routingSection: string;
      receiveUpdates: string;
      updateMode: string;
      updateModes: {
        fanout: string;
        sticky_chat: string;
        round_robin: string;
        none: string;
      };
      routingGroup: string;
      routingGroupHint: string;
      filterUpdateTypes: string;
      filterUpdateTypesHint: string;
      filterChatIds: string;
      filterChatIdsHint: string;
      filterUserIds: string;
      filterUserIdsHint: string;
      filterCommandPrefixes: string;
      filterCommandPrefixesHint: string;
      filterCallbackPrefixes: string;
      filterCallbackPrefixesHint: string;
      webhookSection: string;
      webhookUrl: string;
      webhookUrlHint: string;
      webhookSecret: string;
      webhookSecretHint: string;
      webhookSecretPlaceholder: string;
      webhookAllowedUpdates: string;
      securitySection: string;
      allowedIps: string;
      allowedIpsHint: string;
      allowedAsns: string;
      allowedAsnsHint: string;
      autoBlockBlacklist: string;
      autoBlockBlacklistHint: string;
    };
    toasts: {
      selectBotFirst: string;
      createFailed: string;
      updated: string;
      updateFailed: string;
      toggled: (name: string, enabled: boolean) => string;
      toggleFailed: string;
      rotateFailed: string;
      deleted: string;
      deleteFailed: string;
    };
  };
  tokenReveal: {
    rotatedTitle: (name: string) => string;
    createdTitle: (name: string) => string;
    subtitle: string;
    warningLead: string;
    warningBody: string;
    virtualToken: string;
    copyToken: string;
    gatewayEndpoint: string;
    copyEndpoint: string;
    sdkQuickstart: (baseUrl: string) => string;
    copySnippet: string;
    regenerateButton: string;
    disabledNotice: string;
    enableNow: string;
    doneButton: string;
  };
  updates: {
    title: string;
    subtitle: string;
    selectBotAria: string;
    noBots: string;
    autoOn: string;
    autoOff: string;
    noBotTitle: string;
    noBotDesc: string;
    emptyTitle: string;
    emptyDesc: string;
    toggleJsonAria: string;
    unknownType: string;
    chatTag: (id: number) => string;
    userTag: (id: number) => string;
    cmdTag: (cmd: string) => string;
    cbTag: (cb: string) => string;
    delivered: string;
    replay: string;
    replayModalTitle: (id?: number) => string;
    replayModalSubtitle: string;
    targetTokenLabel: string;
    replaying: string;
    replaySubmit: string;
    toasts: {
      loadFailed: string;
      replayed: (updateId: number, target: string) => string;
      replayFailed: string;
    };
  };
  audit: {
    title: string;
    subtitle: string;
    filterBotAria: string;
    allBots: string;
    filterTokenAria: string;
    allTokens: string;
    filterDecisionAria: string;
    allDecisions: string;
    decisions: {
      allowed: string;
      denied: string;
      rate_limited: string;
      upstream_error: string;
    };
    limitAria: string;
    lastRows: (n: number) => string;
    emptyTitle: string;
    emptyDesc: string;
    headers: {
      timestamp: string;
      botToken: string;
      client: string;
      method: string;
      status: string;
      decision: string;
      duration: string;
      detail: string;
    };
    msUnit: string;
    loadFailed: string;
  };
  security: {
    title: string;
    subtitle: string;
    downloadPdf: string;
    downloadingPdf: string;
    sendPdfNow: string;
    sendingPdf: string;
    pdfDownloaded: (name: string) => string;
    pdfSentOk: (bytes: string) => string;
    pdfSendFailed: string;
    summaryTotal: string;
    summaryBlocked: string;
    summaryAutoDisabled: string;
    summaryHosts: string;
    hostsTitle: string;
    hostsSubtitle: string;
    allRoles: string;
    roleApiClient: string;
    roleUpdateSender: string;
    roleWebhookTarget: string;
    hostsEmpty: string;
    colIpHost: string;
    colAsnCountry: string;
    colRole: string;
    colLastActivity: string;
    colCount: string;
    topBotsTitle: string;
    topTokensTitle: string;
    topDestinationsTitle: string;
    blockedBadge: (n: number) => string;
    configTitle: string;
    configSubtitle: string;
    alertsEnabled: string;
    dailyReportEnabled: string;
    botLabel: string;
    inheritBackup: string;
    chatIdLabel: string;
    threadIdLabel: string;
    reportHourLabel: string;
    saveConfig: string;
    savingConfig: string;
    configSaved: string;
    configSaveFailed: string;
    lastReportLabel: string;
    neverReported: string;
    statusOk: string;
    statusError: string;
    tokenStatusActive: string;
    tokenStatusBlocked: string;
  };
  maintenance: {
    title: string;
    subtitle: string;
    janitorTitle: string;
    janitorDescBefore: string;
    janitorDescAfter: string;
    cleanupComplete: string;
    removedFiles: string;
    spaceFreed: string;
    remainingCache: string;
    runningJanitor: string;
    runCleanup: string;
    backupTitle: string;
    backupDesc: string;
    preparingSnapshot: string;
    downloadBackup: string;
    metricsTitle: string;
    metricsDesc: string;
    openMetrics: string;
    docsTitle: string;
    tgBackup: {
      title: string;
      subtitle: string;
      badgeEnabled: string;
      badgeDisabled: string;
      enabledLabel: string;
      botLabel: string;
      selectBotPlaceholder: string;
      chatIdLabel: string;
      chatIdHint: string;
      threadIdLabel: string;
      threadIdHint: string;
      intervalLabel: string;
      intervalHint: string;
      saveButton: string;
      savingButton: string;
      runNowButton: string;
      runningNowButton: string;
      lastRunLabel: string;
      neverRun: string;
      statusOk: string;
      statusError: string;
      hint: string;
    };
    toasts: {
      cleanupDone: (files: number, bytes: string) => string;
      cleanupFailed: string;
      backupDownloaded: (filename: string) => string;
      backupFailed: string;
      tgBackupLoadFailed: string;
      tgBackupInvalidChatId: string;
      tgBackupInvalidThreadId: string;
      tgBackupSaved: string;
      tgBackupSaveFailed: string;
      tgBackupSent: (bytes: string) => string;
      tgBackupRunFailed: (err: string) => string;
    };
  };
}

function pluralRu(n: number, one: string, few: string, many: string): string {
  const abs = Math.abs(n) % 100;
  const last = abs % 10;
  if (abs > 10 && abs < 20) return many;
  if (last > 1 && last < 5) return few;
  if (last === 1) return one;
  return many;
}

const EN: Translations = {
  common: {
    refresh: 'Refresh',
    cancel: 'Cancel',
    saveChanges: 'Save Changes',
    saving: 'Saving…',
    edit: 'Edit',
    enable: 'Enable',
    disable: 'Disable',
    enabled: 'Enabled',
    disabled: 'Disabled',
    copy: 'Copy',
    copied: 'Copied',
    closeModal: 'Close modal',
    yes: 'yes',
    no: 'no',
    none: 'none',
    loading: 'Loading',
    language: 'Language',
    themeLabel: 'Theme',
    lightTheme: 'Light',
    darkTheme: 'Dark',
  },
  login: {
    adminBadge: 'Admin',
    subtitle: 'Local Telegram Bot API Gateway & Virtual Token Console',
    heading: 'Sign in to Gateway',
    username: 'Username',
    password: 'Password',
    signIn: 'Sign In',
    authenticating: 'Authenticating…',
    invalidCredentials: 'Invalid username or password.',
    networkError: 'Unable to reach MangoBox API.',
    securityNote: 'Session cookie + CSRF header protection active',
  },
  app: {
    connecting: 'Connecting to MangoBox…',
    gatewaySubtitle: 'Bot API Gateway',
    toggleNav: 'Toggle navigation',
    nav: {
      dashboard: 'Dashboard',
      bots: 'Bots',
      tokens: 'Tokens & Routing',
      security: 'Security & Reports',
      updates: 'Live Updates',
      audit: 'Audit Log',
      maintenance: 'Maintenance',
    },
    supervisorLabel: 'tg-api supervisor',
    supervisorExternal: 'external',
    supervisorOnline: 'online',
    supervisorStopped: 'stopped',
    signOut: 'Sign Out',
    refreshError: 'Failed to refresh gateway data.',
  },
  dashboard: {
    title: 'Gateway Overview',
    subtitle: 'Live process health, API traffic counters, and upstream cache usage',
    liveSse: 'Live stream (SSE)',
    livePolling: 'Polling (2s)',
    liveReconnecting: 'Reconnecting',
    reqPerSec: (rate) => `${rate} req/s`,
    liveTelemetry: 'Live Gateway Telemetry',
    totalTraffic: 'Traffic Breakdown',
    uptime: 'Gateway Uptime',
    botsCount: (n) => (n === 1 ? 'bot' : 'bots'),
    tokensCount: (n) => (n === 1 ? 'token' : 'tokens'),
    apiRequests: 'API Requests',
    reqOk: (n) => `${n} ok`,
    reqDenied: (n) => `${n} denied`,
    reqLimited: (n) => `${n} limited`,
    updatesPipeline: 'Updates Pipeline',
    dispatchedToTokens: 'Dispatched to tokens',
    diskCache: 'tg-api Disk Cache',
    janitorManaged: 'Managed by Janitor cleanup policy',
    supervisorTitle: 'Local Bot API Supervisor',
    supervisorDisabled: 'Disabled (External / Cloud)',
    supervisorRunning: 'Running',
    supervisorStopped: 'Stopped',
    pid: 'PID',
    restarts: 'Restarts',
    startedAt: 'Started At',
    endpointTitle: 'Gateway Base Endpoint',
    botApiCompatible: 'Bot API Compatible',
    endpointDescBefore: 'Point any Telegram Bot SDK (',
    endpointDescAfter: ') to this base URL using a Virtual Token:',
    botApiPath: 'Bot API Path',
    fileDownloadPath: 'File Download Path',
    docsTitle: 'Official Telegram Documentation',
    externalReferences: 'External references',
    docLinks: [
      {
        title: 'Telegram Apps & API ID',
        desc: 'Register an application to obtain api_id and api_hash for local Bot API server.',
        url: 'https://my.telegram.org/apps',
      },
      {
        title: 'Obtaining api_id Guide',
        desc: 'Official step-by-step guide for generating Telegram MTProto credentials.',
        url: 'https://core.telegram.org/api/obtaining_api_id',
      },
      {
        title: 'Telegram Bot API Reference',
        desc: 'Complete specification of Bot API methods, updates, webhooks, and types.',
        url: 'https://core.telegram.org/bots/api',
      },
      {
        title: 'Using a Local Bot API Server',
        desc: 'Details on 2 GB file uploads/downloads, logOut from cloud, and local webhooks.',
        url: 'https://core.telegram.org/bots/api#using-a-local-bot-api-server',
      },
    ],
  },
  bots: {
    title: 'Telegram Bots',
    subtitle: 'Manage upstream real bot tokens, ingress mode (polling vs webhook), and cloud migration',
    addBot: 'Add Bot',
    emptyTitle: 'No bots configured',
    emptyDesc: 'Register your first Telegram bot token from @BotFather to start issuing Virtual Tokens.',
    ingressLabels: {
      managed_polling: 'Managed Polling',
      managed_webhook: 'Managed Webhook',
      passthrough: 'Passthrough',
    },
    ingressDescriptions: {
      managed_polling: 'managed_polling (Gateway polls getUpdates)',
      managed_webhook: 'managed_webhook (Telegram pushes to Gateway)',
      passthrough: 'passthrough (Direct client getUpdates)',
    },
    tgId: 'TG ID:',
    token: 'Token:',
    offset: 'Offset:',
    updated: 'Updated:',
    webhookIngressUrl: 'Webhook Ingress URL:',
    ingressAria: (name) => `Ingress mode for ${name}`,
    syncWebhook: 'Sync Webhook',
    syncWebhookTitle: 'Sync Telegram upstream webhook / ingress',
    logoutCloud: 'Logout Cloud',
    logoutCloudTitle: 'Call logOut on api.telegram.org when switching to Local Bot API',
    addModalTitle: 'Add Telegram Bot',
    addModalSubtitle: 'MangoBox validates the real token via getMe and stores it securely.',
    realTokenLabel: 'Real Bot Token',
    realTokenHint: 'Format: 123456789:ABCdefGHI... from @BotFather',
    displayNameOptional: 'Display Name (optional)',
    displayNameHint: "Defaults to the Telegram bot's first_name",
    displayNamePlaceholder: 'Production Support Bot',
    ingressModeLabel: 'Ingress Mode',
    logoutCloudTitleCheck: 'Logout from Cloud Bot API',
    logoutCloudDesc:
      'Required once when migrating an existing bot from api.telegram.org to a local telegram-bot-api server.',
    adding: 'Adding…',
    editModalTitle: (name) => `Edit Bot${name ? `: ${name}` : ''}`,
    displayName: 'Display Name',
    replaceTokenLabel: 'Replace Real Token (optional)',
    replaceTokenHint: 'Leave blank to keep existing token',
    replaceTokenPlaceholder: 'Leave blank to keep current token',
    deleteModalTitle: 'Delete Bot',
    deleteModalSubtitle: 'This removes the bot and invalidates its virtual tokens.',
    deleteConfirmBefore: 'Are you sure you want to delete',
    deleteConfirmAfter: '?',
    deleting: 'Deleting…',
    deleteBot: 'Delete Bot',
    toasts: {
      added: 'Bot added successfully.',
      addFailed: 'Failed to create bot.',
      updated: 'Bot updated.',
      updateFailed: 'Failed to update bot.',
      toggled: (name, enabled) => `${name} ${enabled ? 'disabled' : 'enabled'}.`,
      toggleFailed: 'Toggle failed.',
      ingressUpdated: (mode) => `Ingress mode updated to ${mode}.`,
      ingressFailed: 'Ingress update failed.',
      synced: (handle) => `Synced webhook / ingress for @${handle}.`,
      syncFailed: 'Sync webhook failed.',
      loggedOut: (handle) => `Logged out @${handle} from cloud Bot API.`,
      logoutFailed: 'Cloud logOut failed.',
      deleted: 'Bot deleted.',
      deleteFailed: 'Delete failed.',
    },
  },
  tokens: {
    title: 'Virtual Tokens & Routing',
    subtitle: 'Per-service RBAC, rate limits, IP/ASN firewall, update routing, and virtual webhook status',
    filterByBotAria: 'Filter tokens by bot',
    allBots: (count) => `All Bots (${count})`,
    searchPlaceholder: 'Search by name, prefix, bot, group, method, webhook URL, IP or ASN...',
    clearSearchAria: 'Clear search',
    statusAll: 'All',
    statusEnabled: 'Active',
    statusDisabled: 'Disabled',
    statusErrors: 'Errors',
    allModes: 'All modes',
    allSecurity: 'All rules',
    secAutoLock: 'Auto-Lock ON',
    secFirewall: 'IP / ASN Firewall',
    secWebhook: 'Webhook active',
    secPolling: 'Polling mode',
    sortNewest: 'Sort: Newest',
    sortName: 'Sort: Name (A-Z)',
    sortLastUsed: 'Sort: Last used',
    sortQueue: 'Sort: Queue depth',
    viewCards: 'Cards',
    viewTable: 'Table',
    showingCount: (shown, total) => `${shown} of ${total} tokens`,
    resetFilters: 'Reset filters',
    noMatchesTitle: 'No tokens match your search',
    noMatchesDesc: 'Try adjusting your query or clearing active status/bot/routing filters.',
    colToken: 'Token / Bot',
    colPolicy: 'Policy & Firewall',
    colRouting: 'Routing & Delivery',
    colActivity: 'Queue / Last Used',
    colActions: 'Actions',
    createButton: 'Create Virtual Token',
    noBotsTitle: 'Add a Bot first',
    noBotsDesc:
      'Virtual Tokens belong to a Telegram Bot. Add a bot in the Bots tab before creating tokens.',
    emptyTitle: 'No virtual tokens yet',
    emptyDesc:
      'Create scoped Virtual Tokens using presets for main bots, sticky_chat workers, dev laptops, or alerts.',
    groupPrefix: 'group:',
    botPrefix: 'Bot:',
    rbacTitle: 'RBAC & Rate Limit',
    allowLabel: 'Allow:',
    denyLabel: 'Deny:',
    chatsLabel: 'Chats:',
    rateStats: (rps, burst) => `${rps} rps / ${burst} burst`,
    filesLabel: 'files:',
    filtersTitle: 'Update Filters',
    updatesDisabled: 'Updates disabled (send-only)',
    allUpdatesAndChats: 'All update types & chats',
    filterTypesPrefix: 'types:',
    filterChatsPrefix: 'chats:',
    filterUsersPrefix: 'users:',
    filterCmdsPrefix: 'cmds:',
    filterCbPrefix: 'cb:',
    deliveryTitle: 'Delivery & Queue',
    queuePrefix: 'queue:',
    secretLabel: 'secret:',
    secretConfigured: 'configured',
    pollingModeBefore: 'Mode: Virtual',
    pollingModeAfter: 'polling',
    lastUsed: 'Last used:',
    webhookError: 'Webhook error',
    rotate: 'Regenerate',
    rotateTitle: 'Quickly generate a new token and revoke the previous one',
    createModalTitle: 'Create Virtual Token',
    createModalSubtitle:
      'Start from a curated preset or customize RBAC, rate limits, and update routing.',
    presetLabel: 'Preset',
    creating: 'Creating…',
    createSubmit: 'Create Token',
    editModalTitle: (name) => `Edit Virtual Token: ${name}`,
    deleteModalTitle: 'Delete Virtual Token',
    deleteConfirmBefore: 'Delete virtual token',
    deleteConfirmMid: '(',
    deleteConfirmAfter: ')? Any client using this token will immediately receive 401 errors.',
    deleting: 'Deleting…',
    deleteSubmit: 'Delete Token',
    form: {
      targetBot: 'Target Bot',
      tokenName: 'Token Name',
      randomizeName: 'Random Bocchi Name',
      tokenComment: 'Comment / Note (optional)',
      tokenCommentPlaceholder: 'Service owner, environment, webhook contact, or purpose...',
      rbacSection: 'Method RBAC & Rate Limits',
      allowMethods: 'Allow Methods (comma-separated)',
      allowMethodsHint: 'Use * for all methods',
      allowMethodsPlaceholder: '*, or sendMessage, editMessageText',
      denyMethods: 'Deny Methods (comma-separated)',
      allowedChatIds: 'Allowed Chat IDs (outbound)',
      allowedChatIdsHint: 'Empty = any chat',
      rateLimitRps: 'Rate Limit (RPS)',
      rateLimitBurst: 'Rate Limit Burst',
      allowFileDownload: 'Allow file downloads (/file/bot...)',
      tokenEnabled: 'Token Enabled',
      routingSection: 'Update Routing & Filters',
      receiveUpdates: 'Receive Updates',
      updateMode: 'Update Mode',
      updateModes: {
        fanout: 'fanout (every matching token gets a copy)',
        sticky_chat: 'sticky_chat (consistent hash by chat_id)',
        round_robin: 'round_robin (balance across group)',
        none: 'none (send-only)',
      },
      routingGroup: 'Routing Group',
      routingGroupHint:
        'Tokens sharing a routing_group share round_robin / sticky_chat distribution',
      filterUpdateTypes: 'Filter Update Types',
      filterUpdateTypesHint: 'e.g. message, callback_query',
      filterChatIds: 'Filter Chat IDs',
      filterChatIdsHint: 'Comma-separated integers',
      filterUserIds: 'Filter User IDs',
      filterUserIdsHint: 'Comma-separated Telegram user IDs',
      filterCommandPrefixes: 'Filter Command Prefixes',
      filterCommandPrefixesHint: 'e.g. /pay, /dev',
      filterCallbackPrefixes: 'Filter Callback Prefixes',
      filterCallbackPrefixesHint: 'e.g. pay:, order:',
      webhookSection: 'Virtual Webhook Override',
      webhookUrl: 'Virtual Webhook URL',
      webhookUrlHint: 'Clear to switch back to getUpdates polling',
      webhookSecret: 'Webhook Secret Token (optional)',
      webhookSecretHint: 'Leave blank to keep existing',
      webhookSecretPlaceholder: 'Leave blank to keep unchanged',
      webhookAllowedUpdates: 'Allowed Updates (comma-separated)',
      securitySection: 'IP / ASN Firewall & Blacklist Lockdown',
      allowedIps: 'Allowed Client IPs / CIDRs',
      allowedIpsHint: 'e.g. 203.0.113.0/24, 10.0.0.5 (empty = allow all)',
      allowedAsns: 'Allowed ASNs',
      allowedAsnsHint: 'e.g. AS13335, 24940 (empty = allow all)',
      autoBlockBlacklist: 'Auto-disable token on any policy violation',
      autoBlockBlacklistHint: 'Immediately lock token and alert Telegram on blocked or non-whitelisted methods, disallowed chats, disallowed IP/ASN, or update polling/webhooks on send-only tokens',
    },
    toasts: {
      selectBotFirst: 'Select a bot first.',
      createFailed: 'Failed to create token.',
      updated: 'Virtual token updated.',
      updateFailed: 'Update failed.',
      toggled: (name, enabled) => `${name} ${enabled ? 'disabled' : 'enabled'}.`,
      toggleFailed: 'Toggle failed.',
      rotateFailed: 'Failed to regenerate token.',
      deleted: 'Virtual token deleted.',
      deleteFailed: 'Delete failed.',
    },
  },
  tokenReveal: {
    rotatedTitle: (name) => `Token Regenerated: ${name}`,
    createdTitle: (name) => `Virtual Token Created: ${name}`,
    subtitle:
      'Copy this token now. MangoBox stores only its SHA-256 hash and cannot display it again.',
    warningLead: 'One-time reveal:',
    warningBody: 'Save this token in your service secret store before closing this dialog.',
    virtualToken: 'Virtual Token',
    copyToken: 'Copy Token',
    gatewayEndpoint: 'Gateway Endpoint (API Root)',
    copyEndpoint: 'Copy Endpoint',
    sdkQuickstart: (baseUrl) => `SDK & CLI Quickstart (${baseUrl})`,
    copySnippet: 'Copy Snippet',
    regenerateButton: 'Regenerate',
    disabledNotice: 'This token is currently disabled (e.g. after an auto-lockdown).',
    enableNow: 'Enable token',
    doneButton: "Done, I've Saved the Token",
  },
  updates: {
    title: 'Live Updates & Replay',
    subtitle:
      'Inspect recent updates received by the gateway and replay any update to a Virtual Token',
    selectBotAria: 'Select bot',
    noBots: 'No bots available',
    autoOn: 'Auto: ON (3s)',
    autoOff: 'Auto: OFF',
    noBotTitle: 'No bot selected',
    noBotDesc: 'Add a bot first in the Bots tab to inspect incoming updates.',
    emptyTitle: 'No recent updates captured yet',
    emptyDesc:
      'Incoming updates from managed_polling or managed_webhook will appear here in real time.',
    toggleJsonAria: 'Toggle raw JSON',
    unknownType: 'unknown',
    chatTag: (id) => `chat:${id}`,
    userTag: (id) => `user:${id}`,
    cmdTag: (cmd) => `cmd: ${cmd}`,
    cbTag: (cb) => `cb: ${cb}`,
    delivered: 'Delivered:',
    replay: 'Replay',
    replayModalTitle: (id) => `Replay Update #${id ?? ''}`,
    replayModalSubtitle:
      'Re-dispatch this captured Telegram update directly to a selected Virtual Token.',
    targetTokenLabel: 'Target Virtual Token',
    replaying: 'Replaying…',
    replaySubmit: 'Replay Update',
    toasts: {
      loadFailed: 'Failed to load updates.',
      replayed: (updateId, target) => `Replayed update #${updateId} to ${target}.`,
      replayFailed: 'Replay failed.',
    },
  },
  audit: {
    title: 'Audit Log',
    subtitle:
      'Policy decisions, upstream latencies, and error diagnostics across all Bot API calls',
    filterBotAria: 'Filter by bot',
    allBots: 'All Bots',
    filterTokenAria: 'Filter by virtual token',
    allTokens: 'All Virtual Tokens',
    filterDecisionAria: 'Filter by decision',
    allDecisions: 'All Decisions',
    decisions: {
      allowed: 'allowed',
      denied: 'denied',
      rate_limited: 'rate_limited',
      upstream_error: 'upstream_error',
    },
    limitAria: 'Row limit',
    lastRows: (n) => `Last ${n} rows`,
    emptyTitle: 'No audit entries found',
    emptyDesc: 'Try clearing filters or send a Bot API request through a Virtual Token.',
    headers: {
      timestamp: 'Timestamp',
      botToken: 'Bot / Token',
      client: 'Client IP / Host / ASN',
      method: 'Method',
      status: 'Status',
      decision: 'Decision',
      duration: 'Duration',
      detail: 'Detail',
    },
    msUnit: 'ms',
    loadFailed: 'Failed to load audit log.',
  },
  security: {
    title: 'Security, Hosts & Daily PDF Reports',
    subtitle: 'Observed caller IPs/hostnames/ASNs, update senders, and 24-hour PDF activity digests',
    downloadPdf: 'Download 24h PDF',
    downloadingPdf: 'Generating PDF...',
    sendPdfNow: 'Send PDF to Telegram',
    sendingPdf: 'Sending PDF...',
    pdfDownloaded: (name) => `Downloaded PDF report: ${name}`,
    pdfSentOk: (bytes) => `Sent 24h PDF report to Telegram (${bytes}).`,
    pdfSendFailed: 'Failed to send daily PDF report.',
    summaryTotal: '24h Requests',
    summaryBlocked: '24h Denied / Blocked',
    summaryAutoDisabled: 'Auto-Disabled Keys',
    summaryHosts: 'Observed Hosts',
    hostsTitle: 'Observed IPs, Hostnames & ASNs',
    hostsSubtitle: 'Real client IPs (Cloudflare / proxy aware), inbound webhook senders, and webhook delivery targets',
    allRoles: 'All Roles',
    roleApiClient: 'API Clients',
    roleUpdateSender: 'Update Senders',
    roleWebhookTarget: 'Webhook Targets',
    hostsEmpty: 'No client IPs or hosts recorded yet.',
    colIpHost: 'IP / Hostname',
    colAsnCountry: 'ASN / Country',
    colRole: 'Role',
    colLastActivity: 'Last Method / Target',
    colCount: 'Reqs / Blocked',
    topBotsTitle: '24h Activity by Bot',
    topTokensTitle: '24h Activity by Virtual Token',
    topDestinationsTitle: 'Top Called Methods & Targets',
    blockedBadge: (n) => `${n} blocked`,
    configTitle: 'Security Alerts & Daily PDF Schedule',
    configSubtitle: 'Send instant Telegram alerts on token lockdown or IP/ASN block, plus a daily 24h PDF summary',
    alertsEnabled: 'Send instant Telegram alerts on token lockdown / IP block',
    dailyReportEnabled: 'Enable daily 24h PDF report to Telegram',
    botLabel: 'Delivery Bot (optional override)',
    inheritBackup: 'Use Telegram Backup bot / chat',
    chatIdLabel: 'Chat / Channel ID (optional override)',
    threadIdLabel: 'Topic / Thread ID (optional)',
    reportHourLabel: 'Daily Send Hour (UTC, 0-23)',
    saveConfig: 'Save Security Settings',
    savingConfig: 'Saving...',
    configSaved: 'Security & report settings saved.',
    configSaveFailed: 'Failed to save security settings.',
    lastReportLabel: 'Last PDF report:',
    neverReported: 'Never sent yet',
    statusOk: 'ok',
    statusError: 'error',
    tokenStatusActive: 'Active',
    tokenStatusBlocked: 'Blocked',
  },
  maintenance: {
    title: 'Maintenance & Operations',
    subtitle:
      'Disk cache janitor, consistent SQLite backups, Prometheus metrics, and Telegram references',
    janitorTitle: 'Janitor Cache Cleanup',
    janitorDescBefore: 'Prune stale downloaded files in the local',
    janitorDescAfter: 'working directory according to configured retention and disk cap rules.',
    cleanupComplete: 'Cleanup complete',
    removedFiles: 'Removed files',
    spaceFreed: 'Space freed',
    remainingCache: 'Remaining cache',
    runningJanitor: 'Running Janitor…',
    runCleanup: 'Run Cleanup Now',
    backupTitle: 'SQLite Database Backup',
    backupDesc:
      'Download a point-in-time snapshot of MangoBox state including encrypted bot tokens, virtual token policies, and audit logs.',
    preparingSnapshot: 'Preparing Snapshot…',
    downloadBackup: 'Download SQLite Backup',
    metricsTitle: 'Prometheus Metrics',
    metricsDesc:
      'Scrape endpoint exposing request counters, rate-limit drops, update dispatch counts, webhook delivery status, and supervisor restarts.',
    openMetrics: 'Open /metrics',
    docsTitle: 'Telegram Bot API Reference Links',
    tgBackup: {
      title: 'Auto-Backup to Telegram',
      subtitle:
        'Periodically send a consistent SQLite snapshot (VACUUM INTO) as a document to a Telegram channel or chat.',
      badgeEnabled: 'Scheduled',
      badgeDisabled: 'Off',
      enabledLabel: 'Enable scheduled Telegram backups',
      botLabel: 'Sender Bot',
      selectBotPlaceholder: 'Select a bot…',
      chatIdLabel: 'Chat / Channel ID',
      chatIdHint: 'e.g. -1001234567890',
      threadIdLabel: 'Topic / Thread ID (optional)',
      threadIdHint: 'Supergroup forum topic ID',
      intervalLabel: 'Interval (hours)',
      intervalHint: 'Minimum 1 hour',
      saveButton: 'Save Settings',
      savingButton: 'Saving…',
      runNowButton: 'Send Backup Now',
      runningNowButton: 'Sending…',
      lastRunLabel: 'Last backup:',
      neverRun: 'Never sent yet',
      statusOk: 'ok',
      statusError: 'error',
      hint: 'Add the selected bot to the target channel/chat with permission to send messages, and keep MANGOBOX_MASTER_KEY backed up separately (it is required to decrypt stored bot tokens on restore).',
    },
    toasts: {
      cleanupDone: (files, bytes) => `Janitor removed ${files} files (${bytes} freed).`,
      cleanupFailed: 'Cleanup failed.',
      backupDownloaded: (filename) => `Downloaded SQLite backup: ${filename}`,
      backupFailed: 'Backup download failed.',
      tgBackupLoadFailed: 'Failed to load Telegram backup settings.',
      tgBackupInvalidChatId: 'Enter a valid numeric Chat / Channel ID (e.g. -1001234567890).',
      tgBackupInvalidThreadId: 'Topic / Thread ID must be an integer.',
      tgBackupSaved: 'Telegram auto-backup settings saved.',
      tgBackupSaveFailed: 'Failed to save Telegram backup settings.',
      tgBackupSent: (bytes) => `SQLite backup sent to Telegram (${bytes}).`,
      tgBackupRunFailed: (err) => `Telegram backup failed: ${err}`,
    },
  },
};

const RU: Translations = {
  common: {
    refresh: 'Обновить',
    cancel: 'Отмена',
    saveChanges: 'Сохранить',
    saving: 'Сохранение…',
    edit: 'Изменить',
    enable: 'Включить',
    disable: 'Отключить',
    enabled: 'Включён',
    disabled: 'Отключён',
    copy: 'Копировать',
    copied: 'Скопировано',
    closeModal: 'Закрыть окно',
    yes: 'да',
    no: 'нет',
    none: 'нет',
    loading: 'Загрузка',
    language: 'Язык',
    themeLabel: 'Тема',
    lightTheme: 'Светлая',
    darkTheme: 'Тёмная',
  },
  login: {
    adminBadge: 'Админ',
    subtitle: 'Локальный шлюз Telegram Bot API и консоль виртуальных токенов',
    heading: 'Вход в шлюз',
    username: 'Имя пользователя',
    password: 'Пароль',
    signIn: 'Войти',
    authenticating: 'Вход…',
    invalidCredentials: 'Неверный логин или пароль.',
    networkError: 'Не удалось подключиться к API MangoBox.',
    securityNote: 'Защита сессионной cookie и CSRF-заголовком активна',
  },
  app: {
    connecting: 'Подключение к MangoBox…',
    gatewaySubtitle: 'Шлюз Bot API',
    toggleNav: 'Открыть меню',
    nav: {
      dashboard: 'Дашборд',
      bots: 'Боты',
      tokens: 'Токены и роутинг',
      security: 'Безопасность и отчёты',
      updates: 'Живые апдейты',
      audit: 'Журнал аудита',
      maintenance: 'Обслуживание',
    },
    supervisorLabel: 'Супервизор tg-api',
    supervisorExternal: 'внешний',
    supervisorOnline: 'работает',
    supervisorStopped: 'остановлен',
    signOut: 'Выйти',
    refreshError: 'Не удалось обновить данные шлюза.',
  },
  dashboard: {
    title: 'Обзор шлюза',
    subtitle: 'Состояние процессов, счётчики трафика API и использование кэша в реальном времени',
    liveSse: 'Поток (SSE)',
    livePolling: 'Опрос (2с)',
    liveReconnecting: 'Переподключение',
    reqPerSec: (rate) => `${rate} запр/с`,
    liveTelemetry: 'Телеметрия шлюза в реальном времени',
    totalTraffic: 'Структура трафика',
    uptime: 'Время работы шлюза',
    botsCount: (n) => pluralRu(n, 'бот', 'бота', 'ботов'),
    tokensCount: (n) => pluralRu(n, 'токен', 'токена', 'токенов'),
    apiRequests: 'Запросы к API',
    reqOk: (n) => `${n} разреш.`,
    reqDenied: (n) => `${n} отклон.`,
    reqLimited: (n) => `${n} лимит`,
    updatesPipeline: 'Поток апдейтов',
    dispatchedToTokens: 'Доставлено в токены',
    diskCache: 'Дисковый кэш tg-api',
    janitorManaged: 'Управляется политикой очистки Janitor',
    supervisorTitle: 'Супервизор Local Bot API',
    supervisorDisabled: 'Отключён (внешний / облако)',
    supervisorRunning: 'Запущен',
    supervisorStopped: 'Остановлен',
    pid: 'PID',
    restarts: 'Перезапуски',
    startedAt: 'Запущен',
    endpointTitle: 'Базовый URL шлюза',
    botApiCompatible: 'Совместим с Bot API',
    endpointDescBefore: 'Укажите этот базовый URL в любом Telegram Bot SDK (',
    endpointDescAfter: '), используя виртуальный токен:',
    botApiPath: 'Путь Bot API',
    fileDownloadPath: 'Путь скачивания файлов',
    docsTitle: 'Официальная документация Telegram',
    externalReferences: 'Внешние ресурсы',
    docLinks: [
      {
        title: 'Telegram Apps и API ID',
        desc: 'Регистрация приложения для получения api_id и api_hash локального сервера Bot API.',
        url: 'https://my.telegram.org/apps',
      },
      {
        title: 'Руководство по получению api_id',
        desc: 'Официальная пошаговая инструкция по созданию учётных данных Telegram MTProto.',
        url: 'https://core.telegram.org/api/obtaining_api_id',
      },
      {
        title: 'Справочник Telegram Bot API',
        desc: 'Полная спецификация методов, апдейтов, вебхуков и типов Bot API.',
        url: 'https://core.telegram.org/bots/api',
      },
      {
        title: 'Использование локального Bot API-сервера',
        desc: 'Подробности о загрузке файлов до 2 ГБ, выходе из облака (logOut) и локальных вебхуках.',
        url: 'https://core.telegram.org/bots/api#using-a-local-bot-api-server',
      },
    ],
  },
  bots: {
    title: 'Telegram-боты',
    subtitle:
      'Управление реальными токенами ботов, режимом приёма апдейтов (polling/webhook) и миграцией из облака',
    addBot: 'Добавить бота',
    emptyTitle: 'Боты ещё не добавлены',
    emptyDesc:
      'Добавьте первый токен бота от @BotFather, чтобы начать выпускать виртуальные токены.',
    ingressLabels: {
      managed_polling: 'Управляемый Polling',
      managed_webhook: 'Управляемый Webhook',
      passthrough: 'Прямой (Passthrough)',
    },
    ingressDescriptions: {
      managed_polling: 'managed_polling (шлюз сам опрашивает getUpdates)',
      managed_webhook: 'managed_webhook (Telegram шлёт вебхуки в шлюз)',
      passthrough: 'passthrough (клиент сам вызывает getUpdates)',
    },
    tgId: 'TG ID:',
    token: 'Токен:',
    offset: 'Offset:',
    updated: 'Обновлён:',
    webhookIngressUrl: 'URL входящего вебхука:',
    ingressAria: (name) => `Режим приёма для ${name}`,
    syncWebhook: 'Синхр. вебхук',
    syncWebhookTitle: 'Синхронизировать входящий вебхук / ingress в Telegram',
    logoutCloud: 'Выйти из облака',
    logoutCloudTitle: 'Вызвать logOut на api.telegram.org при переходе на локальный Bot API',
    addModalTitle: 'Добавить Telegram-бота',
    addModalSubtitle: 'MangoBox проверит реальный токен через getMe и надёжно сохранит его.',
    realTokenLabel: 'Реальный токен бота',
    realTokenHint: 'Формат: 123456789:ABCdefGHI... от @BotFather',
    displayNameOptional: 'Отображаемое имя (необязательно)',
    displayNameHint: 'По умолчанию берётся first_name бота из Telegram',
    displayNamePlaceholder: 'Бот техподдержки',
    ingressModeLabel: 'Режим приёма апдейтов (Ingress)',
    logoutCloudTitleCheck: 'Выйти из облачного Bot API (logOut)',
    logoutCloudDesc:
      'Требуется один раз при переносе существующего бота с api.telegram.org на локальный сервер telegram-bot-api.',
    adding: 'Добавление…',
    editModalTitle: (name) => `Редактировать бота${name ? `: ${name}` : ''}`,
    displayName: 'Отображаемое имя',
    replaceTokenLabel: 'Заменить реальный токен (необязательно)',
    replaceTokenHint: 'Оставьте пустым, чтобы сохранить текущий токен',
    replaceTokenPlaceholder: 'Оставьте пустым, чтобы не менять',
    deleteModalTitle: 'Удалить бота',
    deleteModalSubtitle: 'Бот будет удалён, а все его виртуальные токены перестанут работать.',
    deleteConfirmBefore: 'Вы уверены, что хотите удалить бота',
    deleteConfirmAfter: '?',
    deleting: 'Удаление…',
    deleteBot: 'Удалить бота',
    toasts: {
      added: 'Бот успешно добавлен.',
      addFailed: 'Не удалось добавить бота.',
      updated: 'Бот обновлён.',
      updateFailed: 'Не удалось обновить бота.',
      toggled: (name, enabled) => `${name} ${enabled ? 'отключён' : 'включён'}.`,
      toggleFailed: 'Не удалось изменить статус.',
      ingressUpdated: (mode) => `Режим приёма изменён на ${mode}.`,
      ingressFailed: 'Не удалось обновить режим приёма.',
      synced: (handle) => `Вебхук / ingress синхронизирован для @${handle}.`,
      syncFailed: 'Не удалось синхронизировать вебхук.',
      loggedOut: (handle) => `Бот @${handle} вышел из облачного Bot API.`,
      logoutFailed: 'Ошибка выхода из облачного Bot API.',
      deleted: 'Бот удалён.',
      deleteFailed: 'Не удалось удалить бота.',
    },
  },
  tokens: {
    title: 'Виртуальные токены и роутинг',
    subtitle:
      'Политики RBAC, лимиты, IP/ASN-файрвол, маршрутизация апдейтов и статус вебхуков',
    filterByBotAria: 'Фильтр токенов по боту',
    allBots: (count) => `Все боты (${count})`,
    searchPlaceholder: 'Поиск по имени, префиксу, боту, группе, методу, webhook URL, IP или ASN...',
    clearSearchAria: 'Очистить поиск',
    statusAll: 'Все',
    statusEnabled: 'Активные',
    statusDisabled: 'Отключённые',
    statusErrors: 'С ошибками',
    allModes: 'Все режимы',
    allSecurity: 'Все фильтры',
    secAutoLock: 'Auto-Lock ВКЛ',
    secFirewall: 'IP / ASN защита',
    secWebhook: 'Вебхук',
    secPolling: 'Polling',
    sortNewest: 'Сорт: Новые',
    sortName: 'Сорт: Имя (А-Я)',
    sortLastUsed: 'Сорт: Последнее исп.',
    sortQueue: 'Сорт: Очередь',
    viewCards: 'Карточки',
    viewTable: 'Таблица',
    showingCount: (shown, total) => `Показано ${shown} из ${total}`,
    resetFilters: 'Сбросить фильтры',
    noMatchesTitle: 'Токены не найдены',
    noMatchesDesc: 'Попробуйте изменить поисковый запрос или сбросить активные фильтры.',
    colToken: 'Токен / Бот',
    colPolicy: 'Политики и защита',
    colRouting: 'Роутинг и доставка',
    colActivity: 'Очередь / Активность',
    colActions: 'Действия',
    createButton: 'Создать виртуальный токен',
    noBotsTitle: 'Сначала добавьте бота',
    noBotsDesc:
      'Виртуальные токены привязываются к Telegram-боту. Сначала добавьте бота на вкладке «Боты».',
    emptyTitle: 'Виртуальных токенов пока нет',
    emptyDesc:
      'Создавайте ограниченные виртуальные токены по пресетам для основного бота, воркеров sticky_chat, разработки или алертов.',
    groupPrefix: 'группа:',
    botPrefix: 'Бот:',
    rbacTitle: 'RBAC и лимиты',
    allowLabel: 'Разрешено:',
    denyLabel: 'Запрещено:',
    chatsLabel: 'Чаты:',
    rateStats: (rps, burst) => `${rps} rps / всплеск ${burst}`,
    filesLabel: 'файлы:',
    filtersTitle: 'Фильтры апдейтов',
    updatesDisabled: 'Апдейты отключены (только отправка)',
    allUpdatesAndChats: 'Все типы апдейтов и чаты',
    filterTypesPrefix: 'типы:',
    filterChatsPrefix: 'чаты:',
    filterUsersPrefix: 'юзеры:',
    filterCmdsPrefix: 'команды:',
    filterCbPrefix: 'коллбэки:',
    deliveryTitle: 'Доставка и очередь',
    queuePrefix: 'очередь:',
    secretLabel: 'секрет:',
    secretConfigured: 'настроен',
    pollingModeBefore: 'Режим: виртуальный polling',
    pollingModeAfter: '',
    lastUsed: 'Использован:',
    webhookError: 'Ошибка вебхука',
    rotate: 'Перегенерировать',
    rotateTitle: 'Быстро выпустить новый токен и отозвать предыдущий',
    createModalTitle: 'Создать виртуальный токен',
    createModalSubtitle:
      'Выберите готовый пресет или настройте RBAC, лимиты и маршрутизацию апдейтов вручную.',
    presetLabel: 'Пресет',
    creating: 'Создание…',
    createSubmit: 'Создать токен',
    editModalTitle: (name) => `Редактировать токен: ${name}`,
    deleteModalTitle: 'Удалить виртуальный токен',
    deleteConfirmBefore: 'Удалить виртуальный токен',
    deleteConfirmMid: '(',
    deleteConfirmAfter: ')? Все клиенты с этим токеном сразу начнут получать ошибку 401.',
    deleting: 'Удаление…',
    deleteSubmit: 'Удалить токен',
    form: {
      targetBot: 'Целевой бот',
      tokenName: 'Имя токена',
      randomizeName: 'Случайное имя (Bocchi)',
      tokenComment: 'Комментарий (необязательно)',
      tokenCommentPlaceholder: 'Владелец сервиса, контур, назначение ключа...',
      rbacSection: 'RBAC методов и лимиты запросов',
      allowMethods: 'Разрешённые методы (через запятую)',
      allowMethodsHint: 'Укажите * для всех методов',
      allowMethodsPlaceholder: '*, или sendMessage, editMessageText',
      denyMethods: 'Запрещённые методы (через запятую)',
      allowedChatIds: 'Разрешённые Chat ID (исходящие)',
      allowedChatIdsHint: 'Пусто = любые чаты',
      rateLimitRps: 'Лимит запросов (RPS)',
      rateLimitBurst: 'Допустимый всплеск (Burst)',
      allowFileDownload: 'Разрешить скачивание файлов (/file/bot...)',
      tokenEnabled: 'Токен включён',
      routingSection: 'Маршрутизация и фильтры апдейтов',
      receiveUpdates: 'Принимать апдейты',
      updateMode: 'Режим доставки апдейтов',
      updateModes: {
        fanout: 'fanout (копия каждому подходящему токену)',
        sticky_chat: 'sticky_chat (привязка к воркеру по chat_id)',
        round_robin: 'round_robin (равномерно по группе)',
        none: 'none (только отправка)',
      },
      routingGroup: 'Группа маршрутизации',
      routingGroupHint:
        'Токены с одинаковым routing_group делят нагрузку в режимах round_robin / sticky_chat',
      filterUpdateTypes: 'Фильтр типов апдейтов',
      filterUpdateTypesHint: 'напр. message, callback_query',
      filterChatIds: 'Фильтр Chat ID',
      filterChatIdsHint: 'Целые числа через запятую',
      filterUserIds: 'Фильтр User ID',
      filterUserIdsHint: 'Telegram ID пользователей через запятую',
      filterCommandPrefixes: 'Фильтр префиксов команд',
      filterCommandPrefixesHint: 'напр. /pay, /dev',
      filterCallbackPrefixes: 'Фильтр префиксов callback_data',
      filterCallbackPrefixesHint: 'напр. pay:, order:',
      webhookSection: 'Переопределение виртуального вебхука',
      webhookUrl: 'URL виртуального вебхука',
      webhookUrlHint: 'Очистите, чтобы вернуться к опросу getUpdates',
      webhookSecret: 'Секретный токен вебхука (необязательно)',
      webhookSecretHint: 'Оставьте пустым, чтобы сохранить текущий',
      webhookSecretPlaceholder: 'Оставьте пустым, чтобы не менять',
      webhookAllowedUpdates: 'Разрешённые апдейты (через запятую)',
      securitySection: 'Фильтр IP / ASN и автоблокировка',
      allowedIps: 'Разрешённые IP / CIDR',
      allowedIpsHint: 'напр. 203.0.113.0/24, 10.0.0.5 (пусто = все IP)',
      allowedAsns: 'Разрешённые ASN',
      allowedAsnsHint: 'напр. AS13335, 24940 (пусто = все ASN)',
      autoBlockBlacklist: 'Автоблокировка токена при любом нарушении политики',
      autoBlockBlacklistHint: 'Мгновенно отключает токен и шлёт уведомление в Telegram при запрещённом/неразрешённом методе, чужом chat_id, неразрешённом IP/ASN или попытке получить апдейты с send-only токена',
    },
    toasts: {
      selectBotFirst: 'Сначала выберите бота.',
      createFailed: 'Не удалось создать токен.',
      updated: 'Виртуальный токен обновлён.',
      updateFailed: 'Не удалось обновить токен.',
      toggled: (name, enabled) => `${name} ${enabled ? 'отключён' : 'включён'}.`,
      toggleFailed: 'Не удалось изменить статус.',
      rotateFailed: 'Не удалось перегенерировать токен.',
      deleted: 'Виртуальный токен удалён.',
      deleteFailed: 'Не удалось удалить токен.',
    },
  },
  tokenReveal: {
    rotatedTitle: (name) => `Токен перегенерирован: ${name}`,
    createdTitle: (name) => `Виртуальный токен создан: ${name}`,
    subtitle:
      'Скопируйте токен сейчас. MangoBox хранит только его SHA-256 хэш и не сможет показать его снова.',
    warningLead: 'Однократный показ:',
    warningBody: 'Сохраните этот токен в хранилище секретов вашего сервиса перед закрытием окна.',
    virtualToken: 'Виртуальный токен',
    copyToken: 'Копировать токен',
    gatewayEndpoint: 'Эндпоинт шлюза (API Root)',
    copyEndpoint: 'Копировать URL',
    sdkQuickstart: (baseUrl) => `Быстрый старт SDK и cURL (${baseUrl})`,
    copySnippet: 'Копировать код',
    regenerateButton: 'Перегенерировать',
    disabledNotice: 'Этот токен сейчас отключён (например, после автоблокировки).',
    enableNow: 'Включить токен',
    doneButton: 'Готово, я сохранил токен',
  },
  updates: {
    title: 'Живые апдейты и повтор (Replay)',
    subtitle:
      'Просмотр последних входящих апдейтов шлюза и повторная отправка любого апдейта в виртуальный токен',
    selectBotAria: 'Выберите бота',
    noBots: 'Нет доступных ботов',
    autoOn: 'Авто: ВКЛ (3с)',
    autoOff: 'Авто: ВЫКЛ',
    noBotTitle: 'Бот не выбран',
    noBotDesc: 'Сначала добавьте бота на вкладке «Боты», чтобы просматривать входящие апдейты.',
    emptyTitle: 'Входящих апдейтов пока нет',
    emptyDesc:
      'Апдейты, поступающие через managed_polling или managed_webhook, будут появляться здесь в реальном времени.',
    toggleJsonAria: 'Показать или скрыть JSON',
    unknownType: 'неизвестно',
    chatTag: (id) => `чат:${id}`,
    userTag: (id) => `юзер:${id}`,
    cmdTag: (cmd) => `команда: ${cmd}`,
    cbTag: (cb) => `коллбэк: ${cb}`,
    delivered: 'Доставлено:',
    replay: 'Повторить',
    replayModalTitle: (id) => `Повтор апдейта #${id ?? ''}`,
    replayModalSubtitle:
      'Повторно отправить этот сохранённый апдейт Telegram напрямую в выбранный виртуальный токен.',
    targetTokenLabel: 'Целевой виртуальный токен',
    replaying: 'Отправка…',
    replaySubmit: 'Повторить апдейт',
    toasts: {
      loadFailed: 'Не удалось загрузить апдейты.',
      replayed: (updateId, target) => `Апдейт #${updateId} повторно отправлен в ${target}.`,
      replayFailed: 'Не удалось повторить апдейт.',
    },
  },
  audit: {
    title: 'Журнал аудита',
    subtitle:
      'Решения политик доступа, задержки upstream и диагностика ошибок по всем вызовам Bot API',
    filterBotAria: 'Фильтр по боту',
    allBots: 'Все боты',
    filterTokenAria: 'Фильтр по виртуальному токену',
    allTokens: 'Все виртуальные токены',
    filterDecisionAria: 'Фильтр по решению',
    allDecisions: 'Все решения',
    decisions: {
      allowed: 'разрешено (allowed)',
      denied: 'запрещено (denied)',
      rate_limited: 'лимит (rate_limited)',
      upstream_error: 'ошибка upstream',
    },
    limitAria: 'Количество записей',
    lastRows: (n) => `Последние ${n} записей`,
    emptyTitle: 'Записей аудита не найдено',
    emptyDesc: 'Попробуйте сбросить фильтры или отправьте запрос к Bot API через виртуальный токен.',
    headers: {
      timestamp: 'Время',
      botToken: 'Бот / Токен',
      client: 'IP / Хост / ASN',
      method: 'Метод',
      status: 'Статус',
      decision: 'Решение',
      duration: 'Длительность',
      detail: 'Детали',
    },
    msUnit: 'мс',
    loadFailed: 'Не удалось загрузить журнал аудита.',
  },
  security: {
    title: 'Безопасность, хосты и PDF-отчёты',
    subtitle: 'Реальные IP/хосты/ASN клиентов (Cloudflare), источники апдейтов и суточные PDF-сводки',
    downloadPdf: 'Скачать PDF за 24ч',
    downloadingPdf: 'Генерация PDF...',
    sendPdfNow: 'Отправить PDF в Telegram',
    sendingPdf: 'Отправка PDF...',
    pdfDownloaded: (name) => `PDF-отчёт скачан: ${name}`,
    pdfSentOk: (bytes) => `PDF-отчёт за 24ч отправлен в Telegram (${bytes}).`,
    pdfSendFailed: 'Не удалось отправить PDF-отчёт.',
    summaryTotal: 'Запросы (24ч)',
    summaryBlocked: 'Блокировки (24ч)',
    summaryAutoDisabled: 'Заблок. ключи',
    summaryHosts: 'Уникальные хосты',
    hostsTitle: 'Адреса, имена хостов и ASN',
    hostsSubtitle: 'Реальные IP (с поддержкой Cloudflare), отправители вебхуков и целевые URL',
    allRoles: 'Все роли',
    roleApiClient: 'API-клиенты',
    roleUpdateSender: 'Отправители апдейтов',
    roleWebhookTarget: 'Целевые вебхуки',
    hostsEmpty: 'Сетевые адреса пока не зафиксированы.',
    colIpHost: 'IP / Хост',
    colAsnCountry: 'ASN / Страна',
    colRole: 'Роль',
    colLastActivity: 'Метод / Цель',
    colCount: 'Запр. / Блок.',
    topBotsTitle: 'Активность по ботам (24ч)',
    topTokensTitle: 'Активность по ключам (24ч)',
    topDestinationsTitle: 'Топ методов и направлений',
    blockedBadge: (n) => `${n} заблок.`,
    configTitle: 'Уведомления и ежедневный PDF-отчёт',
    configSubtitle: 'Мгновенные алерты в Telegram (IP, токен, метод) и ежесуточный PDF-отчёт',
    alertsEnabled: 'Шли Telegram-уведомления при автоблокировке токена или блоке по IP/ASN',
    dailyReportEnabled: 'Отправлять ежедневный PDF-отчёт в Telegram (раз в сутки)',
    botLabel: 'Бот для отправки (если отличается от бэкапа)',
    inheritBackup: 'Использовать настройки бота/чата из бэкапа',
    chatIdLabel: 'ID чата / канала (если отличается)',
    threadIdLabel: 'ID темы / топика (необязательно)',
    reportHourLabel: 'Час отправки отчёта (UTC, 0-23)',
    saveConfig: 'Сохранить настройки',
    savingConfig: 'Сохранение...',
    configSaved: 'Настройки безопасности и отчётов сохранены.',
    configSaveFailed: 'Не удалось сохранить настройки.',
    lastReportLabel: 'Последний PDF-отчёт:',
    neverReported: 'Ещё не отправлялся',
    statusOk: 'ok',
    statusError: 'ошибка',
    tokenStatusActive: 'Активен',
    tokenStatusBlocked: 'Заблокирован',
  },
  maintenance: {
    title: 'Обслуживание и эксплуатация',
    subtitle:
      'Очистка дискового кэша (Janitor), резервные копии SQLite, метрики Prometheus и документация Telegram',
    janitorTitle: 'Очистка кэша (Janitor)',
    janitorDescBefore: 'Удаление устаревших скачанных файлов в рабочей директории локального',
    janitorDescAfter: 'согласно настроенным правилам хранения и лимиту диска.',
    cleanupComplete: 'Очистка завершена',
    removedFiles: 'Удалено файлов',
    spaceFreed: 'Освобождено места',
    remainingCache: 'Осталось в кэше',
    runningJanitor: 'Выполняется очистка…',
    runCleanup: 'Запустить очистку',
    backupTitle: 'Резервная копия БД SQLite',
    backupDesc:
      'Скачать согласованный снимок состояния MangoBox, включая зашифрованные токены ботов, политики виртуальных токенов и журнал аудита.',
    preparingSnapshot: 'Подготовка снимка…',
    downloadBackup: 'Скачать бэкап SQLite',
    metricsTitle: 'Метрики Prometheus',
    metricsDesc:
      'Эндпоинт для сбора метрик: счётчики запросов, отбросы по rate-limit, статистика доставки апдейтов и вебхуков, перезапуски супервизора.',
    openMetrics: 'Открыть /metrics',
    docsTitle: 'Справочные ссылки Telegram Bot API',
    tgBackup: {
      title: 'Автобэкап в Telegram',
      subtitle:
        'Периодическая отправка консистентного снимка SQLite (VACUUM INTO) документом в Telegram-канал или чат.',
      badgeEnabled: 'По расписанию',
      badgeDisabled: 'Выкл',
      enabledLabel: 'Включить автобэкап в Telegram',
      botLabel: 'Бот для отправки',
      selectBotPlaceholder: 'Выберите бота…',
      chatIdLabel: 'Chat / Channel ID',
      chatIdHint: 'например, -1001234567890',
      threadIdLabel: 'Topic / Thread ID (опционально)',
      threadIdHint: 'ID топика в супергруппе',
      intervalLabel: 'Интервал (часы)',
      intervalHint: 'Минимум 1 час',
      saveButton: 'Сохранить',
      savingButton: 'Сохранение…',
      runNowButton: 'Отправить бэкап сейчас',
      runningNowButton: 'Отправка…',
      lastRunLabel: 'Последний запуск:',
      neverRun: 'Ещё не отправлялся',
      statusOk: 'ok',
      statusError: 'ошибка',
      hint: 'Бот должен быть добавлен в целевой канал/чат с правом отправки сообщений. Для расшифровки токенов ботов при восстановлении из бэкапа обязательно понадобится MANGOBOX_MASTER_KEY.',
    },
    toasts: {
      cleanupDone: (files, bytes) =>
        `Janitor удалил ${files} ${pluralRu(files, 'файл', 'файла', 'файлов')} (освобождено ${bytes}).`,
      cleanupFailed: 'Не удалось выполнить очистку.',
      backupDownloaded: (filename) => `Скачан бэкап SQLite: ${filename}`,
      backupFailed: 'Не удалось скачать резервную копию.',
      tgBackupLoadFailed: 'Не удалось загрузить настройки автобэкапа в Telegram.',
      tgBackupInvalidChatId: 'Укажите корректный числовой Chat / Channel ID (например -1001234567890).',
      tgBackupInvalidThreadId: 'Topic / Thread ID должен быть целым числом.',
      tgBackupSaved: 'Настройки автобэкапа в Telegram сохранены.',
      tgBackupSaveFailed: 'Не удалось сохранить настройки автобэкапа.',
      tgBackupSent: (bytes) => `Бэкап SQLite отправлен в Telegram (${bytes}).`,
      tgBackupRunFailed: (err) => `Ошибка отправки бэкапа: ${err}`,
    },
  },
};

const DICTIONARIES: Record<Lang, Translations> = {
  en: EN,
  ru: RU,
};

interface I18nContextValue {
  lang: Lang;
  setLang: (lang: Lang) => void;
  t: Translations;
}

const I18nContext = createContext<I18nContextValue>({
  lang: 'en',
  setLang: () => {},
  t: EN,
});

export function I18nProvider({ children }: { children: React.ReactNode }) {
  const [lang, setLangState] = useState<Lang>(detectInitialLang);

  const setLang = (next: Lang) => {
    setLangState(next);
    try {
      window.localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // ignore storage errors
    }
  };

  useEffect(() => {
    if (typeof document !== 'undefined') {
      document.documentElement.lang = lang;
    }
  }, [lang]);

  const value = useMemo<I18nContextValue>(
    () => ({
      lang,
      setLang,
      t: DICTIONARIES[lang],
    }),
    [lang],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
