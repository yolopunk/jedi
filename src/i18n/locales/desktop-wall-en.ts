// Knowledge wallpaper module strings (desktop.wall namespace). The subtree is
// aggregated into desktop.wall by the i18n entry; keys are validated against
// zh by the project-rules locale check.

export default {
  // Gallery header
  title: 'Knowledge Wallpapers',
  subtitle: 'Put your dev knowledge on the desktop.',
  openFolder: 'Open Folder',
  refresh: 'Refresh',

  // Current-desktop hero
  heroLabel: 'Current desktop',
  heroUnknown: 'No desktop wallpaper detected yet',
  heroUnmatched: 'Set as desktop wallpaper, not in this gallery',
  heroView: 'View current wallpaper',
  heroDetect: 'Re-detect current wallpaper',

  // Filters and search
  tabAll: 'All',
  totalCount: '{n} wallpapers',
  searchPlaceholder: 'Search wallpapers',

  // Thumbnails and loading
  thumbCurrent: 'Current',
  loading: 'Loading wallpapers…',
  imageFailed: 'Image failed to load',
  retryImage: 'Retry',
  emptyTitle: 'No matching wallpapers.',
  emptyHint: 'Try another keyword or category.',

  // Detail preview
  detailBack: 'Back to gallery',
  detailNamespace: 'Knowledge wallpaper',
  detailAlt: 'Wallpaper preview',
  zoomIn: 'View full size',
  prevImage: 'Previous',
  nextImage: 'Next',
  position: '{pos} / {total}',

  // Desktop display mode
  displayTitle: 'Desktop display mode',
  layoutLabel: 'Layout',
  setDesktop: 'Set as desktop',
  appliedLabel: 'Applied to desktop',
  openLocation: 'Show in folder',
  modeFill: 'Fill',
  modeFit: 'Fit',
  modeCenter: 'Center',
  modeSpan: 'Span',
  modeStretch: 'Stretch',
  modeTile: 'Tile',
  hintFill: 'Scale proportionally to fill, cropping the overflow',
  hintFit: 'Keep the whole picture visible',
  hintCenter: 'Show the picture centered at original size',
  hintSpan: 'Stretch across all monitors',
  hintStretch: 'Scale to screen size, may distort',
  hintTile: 'Repeat the picture in tiles',

  // Data operations and feedback
  currentWallpaper: 'Current wallpaper',
  getCurrentError: 'Could not read the current wallpaper',
  setSuccess: 'Wallpaper applied',
  setError: 'Failed to set the wallpaper, try again',
  loadError: 'Failed to load wallpapers',
  openFolderError: 'Failed to open the folder',
  dismiss: 'Dismiss',
  close: 'Close',
}
