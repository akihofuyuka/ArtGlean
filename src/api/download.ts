import { invoke } from '@tauri-apps/api/core'
import type {
  DownloadedMediaRecord,
  DownloadLocationInfo,
  DownloadRequestItem,
  DownloadTaskSnapshot,
} from '@/types/download'
import type { Platform } from '@/types/media'

export async function enqueueDownloads(
  items: DownloadRequestItem[],
): Promise<DownloadTaskSnapshot[]> {
  return invoke<DownloadTaskSnapshot[]>('enqueue_downloads', { items })
}

export async function getDownloadQueue(): Promise<DownloadTaskSnapshot[]> {
  return invoke<DownloadTaskSnapshot[]>('get_download_queue')
}

export async function retryFailedDownloads(): Promise<DownloadTaskSnapshot[]> {
  return invoke<DownloadTaskSnapshot[]>('retry_failed_downloads')
}

export async function clearFinishedDownloads(): Promise<DownloadTaskSnapshot[]> {
  return invoke<DownloadTaskSnapshot[]>('clear_finished_downloads')
}

export async function filterDownloadedMediaIds(
  platform: Platform,
  mediaIds: string[],
): Promise<string[]> {
  return invoke<string[]>('filter_downloaded_media_ids', {
    platform,
    mediaIds,
  })
}

export async function listDownloadHistory(limit = 100): Promise<DownloadedMediaRecord[]> {
  return invoke<DownloadedMediaRecord[]>('list_download_history', { limit })
}

export async function removeDownloadedMediaRecord(
  platform: Platform,
  mediaId: string,
): Promise<boolean> {
  return invoke<boolean>('remove_downloaded_media_record', { platform, mediaId })
}

export async function reconcileDownloadedMedia(): Promise<number> {
  return invoke<number>('reconcile_downloaded_media')
}

export async function getDataRootDir(): Promise<string> {
  return invoke<string>('get_data_root_dir')
}

export async function getDownloadLocation(): Promise<DownloadLocationInfo> {
  return invoke<DownloadLocationInfo>('get_download_location')
}

export async function pickDownloadFolder(): Promise<DownloadLocationInfo | null> {
  return invoke<DownloadLocationInfo | null>('pick_download_folder_cmd')
}

export async function resetDownloadRootDir(): Promise<DownloadLocationInfo> {
  return invoke<DownloadLocationInfo>('reset_download_root_dir_cmd')
}
