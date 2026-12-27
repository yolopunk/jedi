// English copy for the Agents dispatch namespace.
// Key structure mirrors dispatch-zh.ts; registered as `dispatch` in the i18n entry.
export default {
  composer: {
    hostRecipient: 'Jedi assigns',
    hostHint:
      'Jedi hosts this group: the message will be delegated to {name}. Reassign below if needed.',
    delegationExecutor: 'Jedi hosted · {name} ({role}) will execute',
    reassignLabel: 'Reassign executor',
    reassignAuto: 'Automatic ({name})',
    noDelegateCandidate:
      'No member can be delegated. Resume or enable a member that supports this mode, or pick recipients explicitly.',
    directoryRequired:
      'This group has no project directory yet. Choose one in the members panel before sending.',
    tagHint:
      'Selected members reply. Everyone in the group can see your message. Use private chat for confidential requests.',
    removeTag: 'Remove recipient {name}',
    pausedSuffix: 'paused',
    unavailableSuffix: 'unavailable',
    scheduleButton: 'Schedule',
    scheduleDetected:
      'The input looks like a scheduled-report instruction. You can create a schedule draft; nothing runs until it is confirmed.',
    scheduleOpen: 'Open draft',
  },
}
