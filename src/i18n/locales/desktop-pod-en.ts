// English messages for the desktop.pod namespace. Keys stay in sync with
// desktop-pod-zh.ts; placeholders are verified by check-project-rules.
// Existing podcast.* keys remain in use; this file only carries copy
// introduced or reworded by the redesign.

export default {
  // Podcast home (subscription library)
  title: 'Podcasts',
  subtitle: 'My subscriptions',
  showCount: '{n} shows',
  searchPlaceholder: 'Search subscriptions',
  tabs: {
    latest: 'Latest episodes',
    later: 'Listen later',
    history: 'History',
  },
  laterEmpty: 'Nothing here yet — use the bookmark icon to save an episode for later.',
  latestEmpty: 'No new episodes from your subscriptions yet',
  playEpisode: 'Play episode',
  toggleLater: 'Toggle listen later',
  laterAdded: 'Saved for later',
  laterRemoved: 'Removed from Listen later',
  laterAdd: 'Save for later',
  laterRemove: 'Remove from Listen later',
  secondsUnit: 's',
  buffered: '{n}% buffered',
  minutes: '{n} min',

  // Player
  nowPlaying: 'Now playing',
  nowPlayingSub: 'Progress is saved automatically; resume anytime',
  backToPodcasts: 'Podcasts',
  seekSlider: 'Seek',
  back15: 'Back 15 seconds',
  forward30: 'Forward 30 seconds',
  chaptersTitle: 'Chapters',
  noChapters: 'This episode has no chapter data',
  jumpToChapter: 'Jump to {time}',

  // Show detail: asking brings in the real description only on an explicit
  // click; shows and episodes are labelled separately, and no description
  // means there is nothing to bring in
  askShow: 'Ask about this show',
  askShowTitle: 'Show description · {show}',
  askShowText: 'Description of the show "{show}":\n{description}',
  askEpisode: 'Ask about this episode',
  askEpisodeTitle: 'Episode description · {episode}',
  askEpisodeText: 'Description of the episode "{episode}" from "{show}":\n{description}',
  askNoDescription: 'No description was provided, so there is nothing to ask about',

  // Today's digest (the daily podcast digest runs under Automation)
  digestLink: 'Today’s digest',

  // Add subscription
  addTitle: 'Add subscription',
  addSubtitle: 'Add an RSS feed or import shows in bulk.',
  tabRss: 'RSS feed',
  tabOpml: 'Import OPML',
  feedUrlLabel: 'Feed URL',
  previewButton: 'Preview feed',
  previewing: 'Resolving feed…',
  opmlHeading: 'Move existing subscriptions',
  opmlBody: 'Export an OPML file from your current podcast app, then pick the shows to keep.',

  // Listening history
  historySubtitle:
    'Sorted by last played. Clearing history removes sessions; per-episode progress and finished states are kept.',
}
