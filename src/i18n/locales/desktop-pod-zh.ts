// desktop.pod 命名空间的中文文案。desktop-pod 子树由架构师聚合到
// desktop.pod，与 desktop-pod-en.ts 保持同键；键名与占位符经
// check-project-rules 的中英对照校验。既有 podcast.* 键继续沿用，
// 这里只放本次重构新增/改述的文案。

export default {
  // 播客首页（订阅库）
  title: '播客',
  subtitle: '我的订阅',
  showCount: '{n} 个节目',
  searchPlaceholder: '搜索订阅',
  tabs: {
    latest: '最新节目',
    later: '稍后听',
    history: '播放历史',
  },
  laterEmpty: '这里还没有节目，点击书签图标即可加入稍后听。',
  latestEmpty: '订阅的节目还没有更新',
  playEpisode: '播放节目',
  toggleLater: '切换稍后听',
  laterAdded: '已加入稍后听',
  laterRemoved: '已移出稍后听',
  laterAdd: '加入稍后听',
  laterRemove: '移出稍后听',
  secondsUnit: '秒',
  buffered: '已缓冲 {n}%',
  minutes: '约 {n} 分钟',

  // 播放器
  nowPlaying: '正在收听',
  nowPlayingSub: '进度自动保存，退出后可续播',
  backToPodcasts: '播客',
  seekSlider: '调整进度',
  back15: '后退 15 秒',
  forward30: '快进 30 秒',
  chaptersTitle: '章节',
  noChapters: '本集没有章节数据',
  jumpToChapter: '跳转到 {time}',

  // 节目详情：问答只在用户明确点击时带入真实简介；节目与单集分开标注，
  // 没有简介就没有可带入的内容
  askShow: '问节目简介',
  askShowTitle: '节目简介 · {show}',
  askShowText: '节目《{show}》的简介：\n{description}',
  askEpisode: '问单集简介',
  askEpisodeTitle: '单集简介 · {episode}',
  askEpisodeText: '节目《{show}》单集《{episode}》的简介：\n{description}',
  askNoDescription: '没有提供简介，无法带入问答',

  // 今日摘要（自动化里的每日播客摘要记录）
  digestLink: '今日摘要',

  // 添加订阅
  addTitle: '添加订阅',
  addSubtitle: '添加一个 RSS 源，或批量导入节目。',
  tabRss: 'RSS 地址',
  tabOpml: '导入 OPML',
  feedUrlLabel: '订阅地址',
  previewButton: '预览订阅',
  previewing: '正在解析订阅…',
  opmlHeading: '迁移已有订阅',
  opmlBody: '从其他播客应用导出 OPML 文件，再选择要保留的节目。',

  // 收听历史
  historySubtitle: '按最后收听倒序；清空历史会删除会话记录，各单集进度与已听完状态保留。',
}
