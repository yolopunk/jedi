import {
  mdiAlertCircleOutline,
  mdiCheckCircleOutline,
  mdiClockOutline,
  mdiPlayCircleOutline,
  mdiStopCircleOutline,
} from '@mdi/js'
import type { Run } from '@/api/personalTasks'

export const RUN_ICONS: Record<Run['status'], string> = {
  queued: mdiClockOutline,
  running: mdiPlayCircleOutline,
  completed: mdiCheckCircleOutline,
  failed: mdiAlertCircleOutline,
  stopped: mdiStopCircleOutline,
  skipped: mdiStopCircleOutline,
  interrupted: mdiAlertCircleOutline,
  pending: mdiClockOutline,
}

export const RUN_TONES: Record<Run['status'], 'blue' | 'ok' | 'warn' | 'muted'> = {
  queued: 'muted',
  running: 'blue',
  completed: 'ok',
  failed: 'warn',
  stopped: 'muted',
  skipped: 'muted',
  interrupted: 'warn',
  pending: 'warn',
}
