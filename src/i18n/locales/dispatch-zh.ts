// Agent 群聊派发（dispatch 命名空间）的中文文案。
// 与 dispatch-en.ts 保持同键；由 i18n 入口注册为 `dispatch`。
export default {
  composer: {
    hostRecipient: '由 Jedi 指派',
    hostHint: 'Jedi 主持：这条消息将委派给 {name} 执行，可在下方改派。',
    delegationExecutor: 'Jedi 主持 · 将由 {name}（{role}）执行',
    reassignLabel: '改派执行成员',
    reassignAuto: '自动（{name}）',
    noDelegateCandidate: '没有可委派的成员：请恢复或启用一位支持当前模式的成员，或显式选择收件人。',
    directoryRequired: '此群组尚未绑定项目目录，请先在成员面板选择目录后再发送。',
    tagHint: '已选成员会回复。消息仍进入共享群聊，私密请求请改用单聊。',
    removeTag: '移除收件人 {name}',
    pausedSuffix: '已暂停',
    unavailableSuffix: '不可用',
    scheduleButton: '定时任务',
    scheduleDetected: '输入内容包含定时指令，可创建定时任务草稿；草稿确认前不会执行。',
    scheduleOpen: '打开定时草稿',
  },
}
