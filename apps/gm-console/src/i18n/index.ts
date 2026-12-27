export type Locale = 'zh-CN' | 'en';

export const DEFAULT_LOCALE: Locale = 'zh-CN';

export const SUPPORTED_LOCALES: Locale[] = ['zh-CN', 'en'];

/**
 * Translation table shape. Every key the UI uses must be present in
 * every locale; missing keys trip the `t()` runtime warning so the
 * translator picks them up before shipping.
 */
export interface Messages {
  app: {
    title: string;
    subtitle: string;
    nav: {
      repos: string;
      vault: string;
      settings: string;
    };
    actions: {
      retry: string;
      copy: string;
      copied: string;
      save: string;
      cancel: string;
      delete: string;
      restore: string;
      back: string;
      open: string;
      close: string;
      submit: string;
    };
    states: {
      loading: string;
      empty: string;
      error: string;
      networkError: string;
      serverError: string;
    };
    common: {
      yes: string;
      no: string;
      on: string;
      off: string;
      bytes: string;
      version: string;
      versions: string;
      head: string;
      headSha: string;
      headRef: string;
      refCount: string;
      lastUpdated: string;
      path: string;
      sha256: string;
      changeNote: string;
      createdAt: string;
      size: string;
      delta: string;
      base: string;
      headVer: string;
    };
  };
  home: {
    title: string;
    description: string;
    repoCount: (n: number) => string;
    new: string;
    create: string;
    name: string;
    visibility: string;
    filter: string;
    noMatch: string;
    visibilities: { private: string; internal: string; public: string };
  };
  repo: {
    cloneUrl: string;
    cloneHint: string;
    refs: string;
    log: string;
    noRefs: string;
    noLog: string;
    refName: string;
    refSha: string;
    logSha: string;
    logSubject: string;
    notFound: string;
  };
  mr: {
    mergedShout: string;
    state: {
      opened: string;
      merged: string;
      closed: string;
      all: string;
    };
    tab: {
      overview: string;
      changes: string;
      commits: string;
      conflicts: string;
    };
    fileStatus: {
      added: string;
      deleted: string;
      modified: string;
      renamed: string;
      copied: string;
      type_changed: string;
    };
    check: {
      source_branch: (d: string | number) => string;
      has_commits: () => string;
      not_draft: () => string;
      up_to_date: (d: string | number) => string;
      no_conflicts: (d: string | number) => string;
      approved: (d: string | number) => string;
      no_changes_requested: (d: string | number) => string;
      threads_resolved: (d: string | number) => string;
    };
    event: {
      opened: string;
      closed: string;
      reopened: string;
      merged: string;
      merged_by_push: string;
      pushed: string;
      retitled: string;
      retargeted: string;
      draft: string;
      ready: string;
      approved: string;
      unapproved: string;
      approvals_reset: string;
      changes_requested: string;
    };
    new: string;
    create: string;
    none: string;
    source: string;
    target: string;
    pickBranch: string;
    title: string;
    description: string;
    noDescription: string;
    reviewers: string;
    namesHint: string;
    nobody: string;
    asDraft: string;
    draft: string;
    edit: string;
    edited: string;
    close: string;
    reopen: string;
    activity: string;
    comment: string;
    commentPlaceholder: string;
    addComment: string;
    startThread: string;
    commentOnLine: (d: string | number) => string;
    confirmDeleteNote: string;
    thread: string;
    reply: string;
    resolve: string;
    unresolve: string;
    resolvedBy: (d: string | number) => string;
    show: string;
    hide: string;
    outdated: string;
    suggestion: string;
    insertSuggestion: string;
    apply: string;
    applied: string;
    suggestionApplied: string;
    removesLines: string;
    version: string;
    latest: string;
    binary: string;
    tooLarge: string;
    noChanges: string;
    approvals: string;
    approve: string;
    unapprove: string;
    requestChanges: string;
    whatToChange: string;
    approvedBy: (d: string | number) => string;
    noApprovals: string;
    codeOwner: (d: string | number) => string;
    autoApproved: string;
    unresolvedCount: (d: string | number) => string;
    approvalCount: (d: string | number) => string;
    ready: string;
    notReady: string;
    merge: string;
    squashAndMerge: (d: string | number) => string;
    removeSource: string;
    editMessages: string;
    mergeMessage: string;
    squashMessage: string;
    cannotMerge: (d: string | number) => string;
    mergedToast: string;
    isClosed: string;
    mergedBy: (a: string | number, b: string | number) => string;
    mergedByPush: (d: string | number) => string;
    rebase: string;
    rebased: string;
    markReady: string;
    resolveConflicts: string;
    conflictsResolved: string;
    resolveLocally: string;
    keepBoth: string;
    writeOwn: string;
    noLines: string;
    commitResolution: (d: string | number) => string;
  };
  rules: {
    section: {
      protected_branches: string;
      protected_tags: string;
      push_rules: string;
      merge_requests: string;
    };
    hint: {
      protected_branches: string;
      protected_tags: string;
      push_rules: string;
      merge_requests: string;
    };
    roles: {
      developer: string;
      maintainer: string;
      owner: string;
      none: string;
    };
    pushRule: {
      commit_message: string;
      commit_message_forbidden: string;
      branch_name: string;
      author_email: string;
      file_name_forbidden: string;
      max_file_size_mb: string;
      prevent_secrets: string;
      deny_delete_tag: string;
      require_dco: string;
    };
    mergeRule: {
      remove_source_branch: string;
      require_resolved_threads: string;
      prevent_author_approval: string;
      prevent_committer_approval: string;
      reset_approvals_on_push: string;
    };
    methods: {
      merge: string;
      semi_linear: string;
      fast_forward: string;
    };
    squashes: {
      never: string;
      allow: string;
      encourage: string;
      require: string;
    };
    role: string;
    users: string;
    teams: string;
    push: string;
    merge: string;
    create: string;
    branchPattern: string;
    tagPattern: string;
    forcePush: string;
    codeOwners: string;
    remove: string;
    add: string;
    nothingProtected: string;
    method: string;
    squash: string;
    approvalRules: string;
    noApprovalRules: string;
    ruleName: string;
    required: string;
    approverUsers: string;
    targetPattern: string;
  };
  nav: {
    overview: string;
    mergeRequests: string;
    members: string;
    rules: string;
    repository: string;
    repositories: string;
    work: string;
    admin: string;
    users: string;
    teams: string;
    audit: string;
    notFound: string;
  };
  admin: {
    roles: {
      guest: string;
      reporter: string;
      developer: string;
      maintainer: string;
      owner: string;
    };
    user: string;
    team: string;
    human: string;
    service: string;
    kind: string;
    name: string;
    userName: string;
    role: string;
    membersHint: string;
    usersHint: string;
    teamsHint: string;
    auditHint: string;
    addMember: string;
    addUser: string;
    addTeam: string;
    teamName: string;
    remove: string;
    nameTaken: string;
    noMembers: string;
    noUsers: string;
    noTeams: string;
    noTokens: string;
    noAudit: string;
    emptyTeam: string;
    administrator: string;
    disabled: string;
    makeAdmin: string;
    dropAdmin: string;
    enable: string;
    disable: string;
    tokens: string;
    newToken: string;
    tokenName: string;
    days: string;
    scopes: string;
    revoke: string;
    neverExpires: string;
    tokenOnce: string;
    roleOf: (value: string) => string;
    removeNamed: (value: string) => string;
    removeUserConfirm: (value: string) => string;
    revokeNamed: (value: string) => string;
    created: (value: string) => string;
    expires: (value: string) => string;
  };
  vault: {
    title: string;
    description: string;
    keyCount: (n: number) => string;
    keyName: string;
    byteLen: string;
    versionCount: string;
    currentValue: string;
    hideValue: string;
    showValue: string;
    timeline: string;
    noVersions: string;
    diff: {
      title: string;
      pickBase: string;
      pickHead: string;
      objectChanged: (yes: boolean) => string;
      fileSizeDelta: (n: number) => string;
      run: string;
      baseGreater: string;
    };
    restore: {
      title: string;
      pickVersion: string;
      confirmHint: string;
      success: (newVer: number) => string;
      error: string;
    };
    delete: {
      confirm: string;
      success: string;
    };
    notFound: string;
  };
  settings: {
    title: string;
    description: string;
    gitgitPassword: string;
    gitgitPasswordHint: string;
    saveSuccess: string;
    backendStatus: string;
    backendOnline: string;
    backendOffline: string;
    backendVersion: string;
  };
  errors: {
    title: string;
    boundary: string;
    reload: string;
    notFoundTitle: string;
    notFoundDescription: string;
    goHome: string;
    unauthenticated: string;
  };
  login: {
    shout: string;
    title: string;
    description: string;
    user: string;
    password: string;
    submit: string;
    failed: string;
    unreachable: string;
    checking: string;
    signOut: string;
  };
}

export type MessagesByLocale = Record<Locale, Messages>;
