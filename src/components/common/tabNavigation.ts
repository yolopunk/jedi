/** Horizontal tab lists use one tab stop and activate the focused button. */
export function navigateTabs(event: KeyboardEvent) {
  if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return
  if (!(event.currentTarget instanceof HTMLElement) || !(event.target instanceof Element)) return
  const tabs = Array.from(
    event.currentTarget.querySelectorAll<HTMLButtonElement>(':scope > button[role="tab"]:enabled')
  )
  const index = tabs.findIndex(tab => tab.contains(event.target as Node))
  if (index < 0) return
  let next: number
  switch (event.key) {
    case 'Home':
      next = 0
      break
    case 'End':
      next = tabs.length - 1
      break
    case 'ArrowLeft':
      next = (index + tabs.length - 1) % tabs.length
      break
    case 'ArrowRight':
      next = (index + 1) % tabs.length
      break
    default:
      return
  }
  event.preventDefault()
  event.stopPropagation()
  const tab = tabs[next]
  tab?.focus()
  if (next !== index) tab?.click()
}
