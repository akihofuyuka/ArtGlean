import { invoke } from '@tauri-apps/api/core'

export interface WebDavConfig {
  url: string
  username: string
  password: string
  includeDownloaded: boolean
  includeCookies: boolean
}

export interface WebDavRemoteStatus {
  connected: boolean
  hasSnapshot: boolean
  remoteModified?: string
  remoteSize?: number
}

export interface WebDavSyncReport {
  direction: 'push' | 'pull' | string
  syncedAt: number
  artistsCount: number
  ignoredCount: number
  downloadedCount: number
  accountsCount: number
}

export async function getWebDavConfig(): Promise<WebDavConfig> {
  return invoke<WebDavConfig>('get_webdav_config')
}

export async function saveWebDavConfig(config: WebDavConfig): Promise<WebDavConfig> {
  return invoke<WebDavConfig>('save_webdav_config_cmd', { config })
}

export async function testWebDavConnection(config: WebDavConfig): Promise<WebDavRemoteStatus> {
  return invoke<WebDavRemoteStatus>('test_webdav_connection', { config })
}

export async function webdavPushSync(config?: WebDavConfig): Promise<WebDavSyncReport> {
  return invoke<WebDavSyncReport>('webdav_push_sync', { config: config ?? null })
}

export async function webdavPullSync(config?: WebDavConfig): Promise<WebDavSyncReport> {
  return invoke<WebDavSyncReport>('webdav_pull_sync', { config: config ?? null })
}
