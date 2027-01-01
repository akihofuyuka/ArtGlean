import { defineStore } from 'pinia'
import { fetchBilibiliFeed, fetchXFeed, isTauriRuntime } from '@/api/feed'
import { useAppStore } from '@/stores/app'
import { useArtistsStore } from '@/stores/artists'
import { useDownloadsStore } from '@/stores/downloads'
import { useFilterStore } from '@/stores/filter'
import type { ArtistRecord } from '@/types/artist'
import { normalizeAppError, type AppErrorPayload } from '@/types/error'
import type { SoftFilterResult } from '@/types/filter'
import type { ArtworkItem } from '@/types/media'
import { evaluateSoftFilter } from '@/utils/softFilter'

export interface FeedArtworkEntry extends ArtworkItem {
  /** Monotonic page/batch key used by MasonryInfiniteGrid for incremental append without scroll reset. */
  batchKey: number
}

function readSavedMobileColumns(): 2 | 3 {
  try {
    return localStorage.getItem('artglean:mobile-columns') === '3' ? 3 : 2
  } catch {
    return 2
  }
}

export const useFeedStore = defineStore('feed', {
  state: () => ({
    currentArtist: null as ArtistRecord | null,
    feedSessionKey: 0,
    activeRequestId: 0,
    batchCounter: 0,
    items: [] as FeedArtworkEntry[],
    nextCursor: undefined as string | undefined,
    hasMore: false,
    loading: false,
    pausedByCircuitBreaker: false,
    skippedEmptyPages: 0,
    error: null as AppErrorPayload | null,
    selectedIds: new Set<string>(),
    selectionMode: false,
    hideDownloaded: false,
    collapseMultiImagePosts: false,
    mobileColumns: readSavedMobileColumns() as 2 | 3,
  }),
  getters: {
    activeArtist(state): ArtistRecord | null {
      if (!state.currentArtist) return null
      const artistsStore = useArtistsStore()
      return (
        artistsStore.artists.find((a) => a.id === state.currentArtist?.id) ?? state.currentArtist
      )
    },
    filterEvaluationMap(state): Map<string, SoftFilterResult> {
      const filterStore = useFilterStore()
      const artist = this.activeArtist
      const map = new Map<string, SoftFilterResult>()
      for (const item of state.items) {
        const isIgnored = filterStore.isIgnored(item.platform, item.mediaId)
        map.set(item.mediaId, evaluateSoftFilter(item, filterStore.rules, artist, isIgnored))
      }
      return map
    },
    filteredOutCount(): number {
      let count = 0
      for (const res of this.filterEvaluationMap.values()) {
        if (res.filtered) count += 1
      }
      return count
    },
    visibleItems(state): FeedArtworkEntry[] {
      const downloads = useDownloadsStore()
      const filterStore = useFilterStore()
      const evalMap = this.filterEvaluationMap
      const filterActive = filterStore.rules.enabled

      return state.items.filter((item) => {
        if (filterActive && evalMap.get(item.mediaId)?.filtered) {
          return false
        }
        if (state.hideDownloaded && downloads.isDownloaded(item.platform, item.mediaId)) {
          return false
        }
        return true
      })
    },
    /** Items actually rendered as cards in the masonry wall (deduplicated per post when collapsed). */
    displayItems(state): FeedArtworkEntry[] {
      const visible = this.visibleItems
      if (!state.collapseMultiImagePosts) return visible
      const seenPosts = new Set<string>()
      const collapsed: FeedArtworkEntry[] = []
      for (const item of visible) {
        const key = `${item.platform}:${item.postId}`
        if (seenPosts.has(key)) continue
        seenPosts.add(key)
        collapsed.push(item)
      }
      return collapsed
    },
    /** Returns all visible images belonging to a given post (used when opening a collapsed post card). */
    postVisibleItems() {
      return (platform: string, postId: string): FeedArtworkEntry[] =>
        this.visibleItems.filter((i) => i.platform === platform && i.postId === postId)
    },
    selectedArtworks(state): FeedArtworkEntry[] {
      return state.items.filter((i) => state.selectedIds.has(i.mediaId))
    },
    selectedCount(state): number {
      return state.selectedIds.size
    },
  },
  actions: {
    async openArtistFeed(artist: ArtistRecord) {
      this.currentArtist = artist
      this.feedSessionKey += 1
      this.activeRequestId += 1
      this.batchCounter = 0
      this.items = []
      this.nextCursor = undefined
      this.hasMore = true
      this.loading = false
      this.pausedByCircuitBreaker = false
      this.skippedEmptyPages = 0
      this.error = null
      this.clearSelection()
      await this.loadNextPage(true)
    },

    async loadNextPage(force = false): Promise<FeedArtworkEntry[]> {
      const artist = this.activeArtist
      if (!artist || (!force && this.loading)) return []
      if (!isTauriRuntime()) {
        this.error = {
          code: 'INTERNAL',
          message: '当前环境不支持加载作品，请在客户端内打开。',
        }
        return []
      }

      const sessionKey = this.feedSessionKey
      const requestId = ++this.activeRequestId
      this.loading = true
      this.error = null
      this.pausedByCircuitBreaker = false

      try {
        const batch =
          artist.platform === 'bilibili'
            ? await fetchBilibiliFeed({
                hostMid: artist.platformId,
                cursor: this.nextCursor,
                targetImageCount: 20,
              })
            : await fetchXFeed({
                userId: artist.platformId,
                cursor: this.nextCursor,
                thumbSize: 'small',
              })

        // Ignore stale responses if the user switched artists or triggered a newer refresh
        if (this.feedSessionKey !== sessionKey || this.activeRequestId !== requestId) {
          return []
        }

        const existing = new Set(this.items.map((i) => i.mediaId))
        const nextBatchKey = ++this.batchCounter
        const fresh: FeedArtworkEntry[] = batch.items
          .filter((item) => !existing.has(item.mediaId))
          .map((item) => ({ ...item, batchKey: nextBatchKey }))

        if (fresh.length > 0) {
          this.items.push(...fresh)

          const freshIds = fresh.map((i) => i.mediaId)
          const downloads = useDownloadsStore()
          const filterStore = useFilterStore()
          await Promise.all([
            downloads.syncDownloadedFlags(artist.platform, freshIds),
            filterStore.syncIgnoredFlags(artist.platform, freshIds),
          ])

          if (this.feedSessionKey !== sessionKey || this.activeRequestId !== requestId) {
            return []
          }
        }

        this.nextCursor = batch.nextCursor
        this.hasMore = batch.hasMore
        this.pausedByCircuitBreaker = batch.pausedByCircuitBreaker
        this.skippedEmptyPages += batch.skippedEmptyPages

        // Retry any previously failed avatars once the first page succeeds
        if (nextBatchKey === 1) {
          useAppStore().notifyAvatarsRefresh()
        }

        return fresh
      } catch (err) {
        if (this.feedSessionKey === sessionKey && this.activeRequestId === requestId) {
          this.error = normalizeAppError(err)
        }
        return []
      } finally {
        if (this.activeRequestId === requestId) {
          this.loading = false
        }
      }
    },

    setMobileColumns(cols: 2 | 3) {
      this.mobileColumns = cols
      try {
        localStorage.setItem('artglean:mobile-columns', String(cols))
      } catch {
        // Ignore storage write errors
      }
    },

    toggleSelect(mediaId: string) {
      if (this.selectedIds.has(mediaId)) {
        this.selectedIds.delete(mediaId)
        if (this.selectedIds.size === 0) {
          this.selectionMode = false
        }
      } else {
        this.selectedIds.add(mediaId)
        this.selectionMode = true
      }
    },

    selectAllUnsaved() {
      const downloads = useDownloadsStore()
      for (const item of this.displayItems) {
        if (!downloads.isDownloaded(item.platform, item.mediaId)) {
          this.selectedIds.add(item.mediaId)
        }
      }
      if (this.selectedIds.size > 0) {
        this.selectionMode = true
      }
    },

    clearSelection() {
      this.selectedIds.clear()
      this.selectionMode = false
    },
  },
})
