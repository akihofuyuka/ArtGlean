import { defineStore } from 'pinia'
import {
  addArtist,
  deleteArtist,
  exportArtistsJson,
  importArtistsJson,
  listArtistGroups,
  listArtists,
  updateArtist,
  updateArtistFilterRules,
} from '@/api/artists'
import { isTauriRuntime } from '@/api/feed'
import type { ArtistRecord, ImportArtistsResult } from '@/types/artist'
import type { ArtistFilterOverride } from '@/types/filter'
import type { Platform } from '@/types/media'

export const useArtistsStore = defineStore('artists', {
  state: () => ({
    artists: [] as ArtistRecord[],
    groups: [] as string[],
    loading: false,
    loaded: false,
  }),
  getters: {
    displayLabel: () => (artist: ArtistRecord) =>
      artist.alias?.trim() || artist.displayName || artist.platformId,
  },
  actions: {
    async refresh() {
      if (!isTauriRuntime()) {
        this.loaded = true
        return
      }
      this.loading = true
      try {
        const [list, groups] = await Promise.all([listArtists(), listArtistGroups()])
        this.artists = list
        this.groups = groups
        this.loaded = true
      } finally {
        this.loading = false
      }
    },

    async add(params: {
      input: string
      platformHint?: Platform
      alias?: string
      groupName?: string
    }): Promise<ArtistRecord> {
      const created = await addArtist(params)
      await this.refresh()
      return created
    },

    async update(params: {
      id: number
      alias?: string
      groupName?: string
      displayName?: string
      excludeKeywords?: string[]
      includeKeywords?: string[]
    }): Promise<ArtistRecord> {
      const updated = await updateArtist(params)
      await this.refresh()
      return updated
    },

    async updateFilterRules(params: {
      id: number
      excludeKeywords: string[]
      includeKeywords: string[]
      filterOverride: ArtistFilterOverride | null
    }): Promise<ArtistRecord> {
      const updated = await updateArtistFilterRules(params)
      const idx = this.artists.findIndex((a) => a.id === updated.id)
      if (idx >= 0) {
        this.artists[idx] = updated
      }
      return updated
    },

    async remove(id: number): Promise<void> {
      await deleteArtist(id)
      this.artists = this.artists.filter((a) => a.id !== id)
      this.groups = await listArtistGroups()
    },

    async exportJson(): Promise<string> {
      return exportArtistsJson()
    },

    async importJson(rawJson: string): Promise<ImportArtistsResult> {
      const result = await importArtistsJson(rawJson)
      await this.refresh()
      return result
    },
  },
})
