import { invoke } from '@tauri-apps/api/core'

export function workspacePathExists(path: string): Promise<boolean> {
  return invoke<boolean>('workspace_is_directory', { path })
}
