// English copy for the desktop-tools namespace.
// Keeps the same keys as desktop-tools-zh.ts; registered as `desktop.tools`.
export default {
  title: 'Desktop tools',
  skills: 'Skills & connections',
  hero: {
    context: 'Screenshots & recording',
    heading: 'Capture a piece of screen and ask about it',
    hint: 'Preview or remove the shot before sending.',
    cta: 'Screenshot Q&A',
  },
  allTools: 'All tools',
  onlyPinned: 'Pinned only',
  empty: 'No pinned tools yet. Turn off the filter and add some with the pins.',
  // The four desktop apps: their pins stay in sync with the sidebar group.
  pin: 'Pin',
  pinned: 'Pinned',
  pinHint: 'Synced with the sidebar app pins',
  // Automation and project folders: saved in this library only, not in the sidebar.
  fav: 'Save',
  faved: 'Saved',
  favHint: 'Saved in the tool library only; the sidebar stays unchanged',
  tools: {
    capture: { name: 'Screenshots & recording', desc: 'Region capture, OCR and screen recording' },
    podcast: { name: 'Podcasts', desc: 'Feed updates and daily digests' },
    hosts: { name: 'Hosts', desc: 'Domain mappings and write authorization' },
    wallpapers: { name: 'Wallpapers', desc: 'Desktop backgrounds and rotation preferences' },
    automation: { name: 'Automation', desc: 'Let assistants run tasks on a schedule' },
    space: { name: 'Project folders', desc: 'Manage workspaces and access scope' },
  },
}
