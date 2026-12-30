// English copy for the desktop-chat namespace (conversation & execution work order, boards 02 / 06).
// Keys stay in sync with desktop-chat-zh.ts; registered as `desktop.chat` by the architect.
// Prototype demo data (sample sessions, simulated timers, fake success toasts) never enters
// the app: every state comes from the real stores (agents approvals, aiChat run metadata).

export default {
  // Execution request card (board 02 .request): a real approval covers the current request only
  request: {
    returnToRequest: 'Review the request in the original conversation with {name}',
    ask: 'Allow {name} to run {tool}?',
    allowOnce: 'Allow this once',
    deny: 'Deny',
    allowed: 'Allowed for this run',
    denied: 'Denied for this run',
    afterDeny:
      'The task is paused and files stay untouched. Add a follow-up below to adjust the plan.',
    viewArgs: 'View arguments',
    hideArgs: 'Hide arguments',
    argsLabel: 'Arguments',
    scopeNote: 'Covers this request only; later calls ask again.',
    emptyArgs: 'This tool carries no arguments.',
  },

  // Follow-up and report quotes (board 02 tail bubble, board 06 ask-a-question)
  followup: {
    quotedReport: 'Quoting task report',
  },

  // Execution-details side panel (board 02 .inspector), collapsed by default
  inspector: {
    open: 'Execution details',
    close: 'Close details',
    title: 'Execution plan',
    empty: 'No runs yet',
    env: 'Execution environment',
    envMember: '{name} · {engine}',
    envLocal: 'Runs locally',
    envApproval: 'Asks before writing',
    approvals: 'Awaiting approval',
    viewPermissions: 'View permissions',
  },

  // Trace entry (keeps the original literal wording, now translatable)
  trace: {
    title: 'View calls / execution chain',
  },

  // One-shot home request via compose=1: a confirmed request starts a new session through the
  // existing send chain; engine mismatch / unsupported image / missing authorization keeps the
  // draft and explains — never mis-delivering into an open session.
  compose: {
    waiting: '{count} more awaiting review',
    returnToRun: 'Another conversation is running. Return to it',
    stopBeforeDelete: 'Stop this conversation before deleting it',
    deleting: 'Deleting conversation',
    deleteFailed: 'Could not delete conversation. Try again. {message}',
    busy: 'Wait for the current conversation to finish, then send in a new chat.',
    otherImages: 'Remove unrelated attachments before starting the new conversation.',
    noWorkspace: 'Choose Codex or Claude Code to run in the project directory.',

    engineMismatch:
      'The home request asked for {engine}, but {current} is selected. The text stays as a draft; switch the engine and send when ready.',
    engineUnavailable:
      'The engine {engine} from the home request is unavailable right now. The text stays as a draft.',
    imageUnsupported: 'Switch to an engine with image support or remove the image.',
    needsAuth:
      'The selected engine needs sign-in or authorization. The text stays as a draft; send again once authorized.',
    draftReady: 'Draft ready — sending starts a new session.',
  },
}
