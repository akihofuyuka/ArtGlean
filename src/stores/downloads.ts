import { defineStore } from 'pinia'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import {
  clearFinishedDownloads,
  enqueueDownloads,
  filterDownloadedMediaIds,
  getDownloadQueue,
  listDownloadHistory,
  retryFailedDownloads,
} from '@/api/download'
import { isTauriRuntime } from '@/api/feed'
import {
  DOWNLOAD_PROGRESS_EVENT,
  type DownloadedMediaRecord,
  type DownloadRequestItem,
  type DownloadTaskSnapshot,
} from '@/types/download'
import type { ArtworkItem, Platform } from '@/types/media'

function dedupKey(platform: Platform, mediaId: string): string {
  return `${platform}:${mediaId}`
}

export const useDownloadsStore = defineStore('downloads', {
  state: () => ({
    tasks: [] as DownloadTaskSnapshot[],
    history: [] as DownloadedMediaRecord[],
    downloadedKeys: new Set<string>(),
    unlistenProgress: null as UnlistenFn | null,
  }),
  getters: {
    activeCount(state): number {
      return state.tasks.filter(
        (t) => t.state === 'queued' || t.state === 'downloading' || t.state === 'retrying',
      ).length
    },
    failedCount(state): number {
      return state.tasks.filter((t) => t.state === 'failed').length
    },
    isDownloaded: (state) => (platform: Platform, mediaId: string) =>
      state.downloadedKeys.has(dedupKey(platform, mediaId)),
  },
  actions: {
    async init() {
      if (!isTauriRuntime()) return
      try {
        const [queue, hist] = await Promise.all([getDownloadQueue(), listDownloadHistory(120)])
        this.tasks = queue.filter((t) => t.state !== 'completed' && t.state !== 'skipped')
        this.history = hist
        for (const h of hist) {
          this.downloadedKeys.add(dedupKey(h.platform, h.mediaId))
        }
      } catch {
        // Ignore non-fatal init error
      }

      if (!this.unlistenProgress) {
        this.unlistenProgress = await listen<DownloadTaskSnapshot>(
          DOWNLOAD_PROGRESS_EVENT,
          (event) => {
            const snap = event.payload
            if (!snap?.taskId) return
            if (snap.state === 'completed' || snap.state === 'skipped') {
              this.downloadedKeys.add(dedupKey(snap.platform, snap.mediaId))
              this.removeTask(snap.taskId)
              if (snap.state === 'completed') {
                void this.refreshHistory()
              }
            } else {
              this.upsertTask(snap)
            }
          },
        )
      }
    },

    upsertTask(snap: DownloadTaskSnapshot) {
      if (snap.state === 'completed' || snap.state === 'skipped') {
        this.removeTask(snap.taskId)
        return
      }
      const idx = this.tasks.findIndex((t) => t.taskId === snap.taskId)
      if (idx >= 0) {
        this.tasks[idx] = snap
      } else {
        this.tasks.unshift(snap)
      }
    },

    removeTask(taskId: string) {
      const idx = this.tasks.findIndex((t) => t.taskId === taskId)
      if (idx >= 0) {
        this.tasks.splice(idx, 1)
      }
    },

    async syncDownloadedFlags(platform: Platform, mediaIds: string[]) {
      if (!isTauriRuntime() || mediaIds.length === 0) return
      const saved = await filterDownloadedMediaIds(platform, mediaIds)
      for (const id of saved) {
        this.downloadedKeys.add(dedupKey(platform, id))
      }
    },

    async enqueueArtworks(
      artworks: ArtworkItem[],
      artistDisplayName?: string,
      forceRedownload = false,
    ): Promise<DownloadTaskSnapshot[]> {
      const payload: DownloadRequestItem[] = artworks.map((art) => ({
        mediaId: art.mediaId,
        postId: art.postId,
        platform: art.platform,
        artistId: art.artistId,
        artistName: artistDisplayName?.trim() || art.artistName || art.artistId,
        originalUrl: art.originalUrl,
        thumbUrl: art.thumbUrl,
        pageIndex: art.pageIndex,
        forceRedownload,
      }))
      const queued = await enqueueDownloads(payload)
      for (const snap of queued) {
        this.upsertTask(snap)
      }
      return queued
    },

    async retryFailed(): Promise<DownloadTaskSnapshot[]> {
      const retried = await retryFailedDownloads()
      for (const snap of retried) {
        this.upsertTask(snap)
      }
      return retried
    },

    async clearFinished(): Promise<void> {
      this.tasks = await clearFinishedDownloads()
    },

    async refreshHistory(): Promise<void> {
      if (!isTauriRuntime()) return
      this.history = await listDownloadHistory(150)
      for (const h of this.history) {
        this.downloadedKeys.add(dedupKey(h.platform, h.mediaId))
      }
    },
  },
})
