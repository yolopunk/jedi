// desktop-capture 命名空间的中文文案。
// 与 desktop-capture-en.ts 保持同键；由架构师注册为 `desktop.capture`。
export default {
  // 资源库页头
  title: '截图与录屏',
  subtitle: '在一个地方整理图片、长截图和视频。',
  regionCapture: '区域截图',
  recordNav: '录屏',
  /** 录屏与长截图都要先经覆盖窗框选区域，这里给出真实入口的指引 */
  recordHint: '框选区域后，在悬浮工具条选择「录视频」开始录制。',
  longShotHint: '框选区域后，在悬浮工具条选择「截长图」开始拼接。',

  // 类型页签与角标（设计稿措辞：截图 / 长截图 / 录屏）
  tabs: {
    all: '全部',
    image: '截图',
    long: '长截图',
    video: '录屏',
  },
  kindBadge: {
    image: '截图',
    long: '长截图',
    video: '录屏',
  },

  // 工具条与多选
  thumbSize: '缩略图',
  deselect: '取消',
  removeSelected: '移除所选',
  emptyFiltered: '没有符合条件的截图。',

  // 底部快捷入口
  quickLinks: {
    ocr: '提取文字',
    beauty: '图片美化',
    annotate: '标注',
    longShot: '滚动长截图',
    ask: '问问 Jedi',
  },

  // 快速预览顶栏的查看模式：预览 / 标注 / 美化（标注与美化之间切换不丢标注）
  editor: {
    switchLabel: '查看模式',
    preview: '预览',
    annotate: '标注',
    beauty: '美化',
  },

  // 截图问答：用户主动附加指定图片，由问答面板预览，绝不自动发送
  ask: {
    title: '问问 Jedi',
    hint: '当前只附上了你选择的图片。',
    needImage: '先截图或导入一张图片，再发起提问。',
    failed: '无法发起截图问答：{message}',
  },

  // 标注（快速预览 · Mark）：只画标注，输出保持原图尺寸与像素
  mark: {
    library: '资源库',
    previewTag: '标注预览',
    annotateHint: '矩形、箭头、文字标注；默认保留原图尺寸与像素，无背景无边框。',
    originalSize: '原图尺寸 · 无背景无边框',
    saveCopy: '保存副本',
    copyDone: '已复制到剪贴板',
    copyViaCopy: '当前环境不能直接把图片写入剪贴板，已保存副本并复制。',
    copyFailed: '复制标注图片失败：{message}',
  },

  // 美化编辑（快速预览 · Beauty）
  beautyPanel: {
    title: '美化截图',
    exportImage: '导出图片',
    canvas: '画布背景',
    margin: '外边距',
    radius: '圆角',
    castShadow: '投影',
    reset: '恢复默认',
  },

  // 提取文字（快速预览 · Ocr）
  ocrPanel: {
    title: '提取文字',
    subtitle: '选中图片中的内容，校对后再使用。',
    result: '识别结果',
    reRecognize: '重新识别',
    copyText: '复制文字',
    charCount: '{count} 个字符',
    backToLibrary: '返回图库',
    annotate: '标注',
  },

  // 录屏控制条（悬浮窗 · Record）
  recordBar: {
    hideAndRecord: '隐藏并录制',
    startHint: '隐藏并录制，按 {key} 暂停并找回控制条',
    record: '录制',
    hide: '隐藏',
    restore: '按 {key} 暂停并找回',
    hideHint: '隐藏控制条，按 {key} 暂停并找回',
    hideFailed: '未能隐藏，请检查截图快捷键',
    title: '录屏控制',
    stop: '结束',
    scroll: '滚动长图',
    viewFiles: '查看录屏资源',
  },
}
