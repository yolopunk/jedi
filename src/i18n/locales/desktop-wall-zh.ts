// 知识壁纸模块文案（desktop.wall 命名空间）。desktop-wall 子树由 i18n 入口
// 聚合到 desktop.wall，键名与占位符经 check-project-rules 的中英对照校验。

export default {
  // 图库页头
  title: '知识壁纸',
  subtitle: '把常用的开发知识放到桌面。',
  openFolder: '打开目录',
  refresh: '刷新',

  // 当前桌面横幅
  heroLabel: '当前桌面',
  heroUnknown: '尚未检测到桌面壁纸',
  heroUnmatched: '已设为桌面壁纸，不在图库中',
  heroView: '查看当前壁纸',
  heroDetect: '重新检测当前壁纸',

  // 筛选与搜索
  tabAll: '全部',
  totalCount: '共 {n} 张',
  searchPlaceholder: '搜索知识壁纸',

  // 缩略图与加载
  thumbCurrent: '当前',
  loading: '正在加载壁纸…',
  imageFailed: '图片加载失败',
  retryImage: '重试',
  emptyTitle: '没有匹配的壁纸。',
  emptyHint: '换个关键词或分类试试。',

  // 详情预览
  detailBack: '返回图库',
  detailNamespace: '知识壁纸',
  detailAlt: '壁纸预览',
  zoomIn: '查看大图',
  prevImage: '上一张',
  nextImage: '下一张',
  position: '{pos} / {total}',

  // 桌面显示方式
  displayTitle: '桌面显示方式',
  layoutLabel: '布局',
  setDesktop: '设为桌面',
  appliedLabel: '已设为桌面',
  openLocation: '打开文件位置',
  modeFill: '填充',
  modeFit: '适应',
  modeCenter: '居中',
  modeSpan: '跨屏',
  modeStretch: '拉伸',
  modeTile: '平铺',
  hintFill: '等比例铺满，裁去超出部分',
  hintFit: '保留完整画面',
  hintCenter: '图片居中显示，不缩放',
  hintSpan: '跨显示器延展预览',
  hintStretch: '按屏幕尺寸缩放，可能变形',
  hintTile: '重复排列小图',

  // 数据操作与反馈
  currentWallpaper: '当前壁纸',
  getCurrentError: '无法获取当前壁纸信息',
  setSuccess: '壁纸设置成功',
  setError: '设置壁纸失败，请重试',
  loadError: '加载壁纸列表失败',
  openFolderError: '打开文件位置失败',
  dismiss: '关闭提示',
  close: '关闭',
}
