import type { Platform } from './media'

export const DOWNLOAD_PROGRESS_EVENT = 'artglean://download-progress'

export type DownloadTaskState =
  | 'queued'
  | 'downloading'
  | 'retrying'
  | 'completed'
  | 'skipped'
  | 'failed'

export interface DownloadRequestItem {
  mediaId: string
  postId: string
  platform: Platform
  artistId: string
  artistName: string
  originalUrl: string
  thumbUrl: string
  pageIndex: number
  forceRedownload?: boolean
}

export interface DownloadTaskSnapshot {
  taskId: string
  platform: Platform
  mediaId: string
  postId: string
  artistId: string
  artistName: string
  originalUrl: string
  thumbUrl: string
  pageIndex: number
  state: DownloadTaskState
  attempt: number
  maxAttempts: number
  bytesDownloaded: number
  totalBytes?: number
  savedPath?: string
  error?: string
  updatedAt: number
}

export interface DownloadedMediaRecord {
  platform: Platform
  mediaId: string
  postId: string
  artistId: string
  originalUrl: string
  savedPath: string
  downloadedAt: number
}

export interface DownloadLocationInfo {
  rawPath: string
  displayPath: string
  isDefault: boolean
  isMobile: boolean
}
