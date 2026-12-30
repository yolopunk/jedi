// desktop-chat 命名空间的中文文案（对话与执行工作单，画板 02 / 06）。
// 与 desktop-chat-en.ts 保持同键；由架构师注册为 `desktop.chat`。
// 设计稿里的演示数据（示例会话、模拟计时、假成功提示）不进入应用：
// 所有状态都来自真实 store（agents 审批、aiChat 运行元数据）。

export default {
  // 执行请求卡（画板 02 .request）：真实授权只作用于当前请求
  request: {
    returnToRequest: '回到 {name} 发起请求的对话审批',
    ask: '允许 {name} 执行 {tool} 吗？',
    allowOnce: '仅允许本次',
    deny: '拒绝执行',
    allowed: '已允许本次执行',
    denied: '已拒绝本次执行',
    afterDeny: '任务已暂停，文件保持原样。可以在下方补充要求，调整方案。',
    viewArgs: '查看调用参数',
    hideArgs: '收起参数',
    argsLabel: '调用参数',
    scopeNote: '仅本次请求有效；后续调用仍会询问。',
    emptyArgs: '该工具未携带参数。',
  },

  // 补充要求与报告引用（画板 02 尾部气泡、画板 06 追问）
  followup: {
    quotedReport: '引用任务报告',
  },

  // 执行详情侧栏（画板 02 .inspector），默认收起
  inspector: {
    open: '执行详情',
    close: '关闭详情',
    title: '执行计划',
    empty: '暂无执行记录',
    env: '执行环境',
    envMember: '{name} · {engine}',
    envLocal: '本地执行',
    envApproval: '写入前询问',
    approvals: '待确认授权',
    viewPermissions: '查看权限',
  },

  // 调用链入口（沿用原字面量措辞，改为键值以便翻译）
  trace: {
    title: '查看调用 / 执行链路',
  },

  // compose=1 的一次性首页请求：确认过的请求开新会话走已有发送链，
  // 引擎不匹配 / 图片不支持 / 需要授权时保留草稿并解释，绝不误发旧会话。
  compose: {
    waiting: '另有 {count} 份草稿待确认',
    returnToRun: '另一段对话正在执行，返回查看',
    stopBeforeDelete: '请先停止这段对话的执行，再删除',
    deleting: '正在删除对话',
    deleteFailed: '删除对话失败，请重试。{message}',
    busy: '当前对话仍在运行。结束后可在新会话中发送。',
    otherImages: '输入区还有其他附件。请先移除，避免带入新会话。',
    noWorkspace: '项目对话需要指定工作目录，请选择 Codex 或 Claude Code。',

    engineMismatch:
      '首页请求的引擎 {engine} 与当前选择的 {current} 不同，内容已保留为草稿；确认引擎后可直接发送。',
    engineUnavailable: '首页请求的引擎 {engine} 当前不可用，内容已保留为草稿。',
    imageUnsupported: '当前引擎不支持图片。请更换引擎或移除图片。',
    needsAuth: '当前引擎需要登录或授权，内容已保留为草稿；完成授权后可直接发送。',
    draftReady: '草稿已就绪，点击发送会在新会话中开始。',
  },
}
