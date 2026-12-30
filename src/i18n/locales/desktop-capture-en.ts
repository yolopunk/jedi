// English copy for the desktop-capture namespace.
// Keys stay in sync with desktop-capture-zh.ts; registered as `desktop.capture` by the architect.
export default {
  // Library header
  title: 'Screenshots & Recording',
  subtitle: 'Organize captures, scrolling shots and videos in one place.',
  regionCapture: 'Region capture',
  recordNav: 'Record',
  /** Recording and scrolling captures both start from the overlay selection */
  recordHint: 'Select a region, then choose “Record video” on the floating toolbar to start.',
  longShotHint:
    'Select a region, then choose “Scrolling capture” on the floating toolbar to stitch.',

  // Kind tabs and badges (design wording: shots / scrolling / recordings)
  tabs: {
    all: 'All',
    image: 'Shots',
    long: 'Scrolling',
    video: 'Recordings',
  },
  kindBadge: {
    image: 'Shot',
    long: 'Long shot',
    video: 'Recording',
  },

  // Toolbar and batch selection
  thumbSize: 'Thumbnails',
  deselect: 'Cancel',
  removeSelected: 'Remove selected',
  emptyFiltered: 'No screenshots match the current filter.',

  // Footer quick links
  quickLinks: {
    ocr: 'Extract text',
    beauty: 'Beautify',
    annotate: 'Annotate',
    longShot: 'Scrolling capture',
    ask: 'Ask Jedi',
  },

  // View modes in the quick-look top bar: preview / annotate / beautify
  // (switching between annotate and beautify keeps the annotations)
  editor: {
    switchLabel: 'View mode',
    preview: 'Preview',
    annotate: 'Annotate',
    beauty: 'Beautify',
  },

  // Screenshot Q&A: the user explicitly attaches a chosen image; it is previewed, never auto-sent
  ask: {
    title: 'Ask Jedi',
    hint: 'Only the image you picked is attached.',
    needImage: 'Capture or import an image first, then ask.',
    failed: 'Could not start the screenshot Q&A: {message}',
  },

  // Annotation (quick look · Mark): draws annotations only; output keeps the
  // original size and pixels
  mark: {
    library: 'Library',
    previewTag: 'Annotation preview',
    annotateHint:
      'Rectangle, arrow and text annotations; keeps the original size and pixels, with no background or frame.',
    originalSize: 'Original size · no background or frame',
    saveCopy: 'Save a copy',
    copyDone: 'Copied to clipboard',
    copyViaCopy:
      'This webview cannot write images to the clipboard directly, so a copy was saved and copied instead.',
    copyFailed: 'Could not copy the annotated image: {message}',
  },

  // Beautify editor (quick look · Beauty)
  beautyPanel: {
    title: 'Beautify screenshot',
    exportImage: 'Export image',
    canvas: 'Canvas background',
    margin: 'Margin',
    radius: 'Radius',
    castShadow: 'Shadow',
    reset: 'Reset defaults',
  },

  // Text extraction (quick look · OCR)
  ocrPanel: {
    title: 'Extract text',
    subtitle: 'Proofread the recognized text before using it.',
    result: 'Recognized text',
    reRecognize: 'Recognize again',
    copyText: 'Copy text',
    charCount: '{count} characters',
    backToLibrary: 'Back to library',
    annotate: 'Annotate',
  },

  // Recording control bar (floating window · Record)
  recordBar: {
    hideAndRecord: 'Hide & record',
    startHint: 'Hide and record. Press {key} to pause and restore controls.',
    record: 'Record',
    hide: 'Hide',
    restore: '{key} pauses and restores controls',
    hideHint: 'Hide controls. Press {key} to pause and restore them.',
    hideFailed: 'Cannot hide. Check your capture shortcut.',
    title: 'Recording controls',
    stop: 'Finish',
    scroll: 'Scrolling capture',
    viewFiles: 'View recordings',
  },
}
