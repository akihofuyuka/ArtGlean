import { defineStore } from 'pinia'
import { isTauriRuntime } from '@/api/feed'
import {
  filterIgnoredMediaIds,
  getFilterRules,
  ignoreMedia,
  ignoreMediaBatch,
  listIgnoredMedia,
  saveFilterRules,
  unignoreMedia,
} from '@/api/filter'
import type { FilterRulesConfig, IgnoreMediaInput } from '@/types/filter'
import type { Platform } from '@/types/media'

const DEFAULT_RULES: FilterRulesConfig = {
  enabled: true,
  filterAspectRatio: true,
  maxAspectRatio: 3.0,
  filterSmallImage: true,
  minLongEdgePx: 500,
  globalExcludeKeywords: ['抽奖', '转抽', '公告', '通知', '拼团', '晒单'],
}

function ignoreKey(platform: Platform, mediaId: string): string {
  return `${platform}:${mediaId}`
}

export const useFilterStore = defineStore('filter', {
  state: () => ({
    rules: { ...DEFAULT_RULES, globalExcludeKeywords: [...DEFAULT_RULES.globalExcludeKeywords] } as FilterRulesConfig,
    ignoredKeys: new Set<string>(),
    rulesVersion: 0,
    sheetOpen: false,
    loaded: false,
  }),
  getters: {
    isIgnored: (state) => (platform: Platform, mediaId: string) =>
      state.ignoredKeys.has(ignoreKey(platform, mediaId)),
  },
  actions: {
    async init() {
      if (this.loaded) return
      this.loaded = true
      if (!isTauriRuntime()) return
      try {
        const [rules, ignored] = await Promise.all([getFilterRules(), listIgnoredMedia()])
        this.rules = rules
        this.ignoredKeys = new Set(ignored.map((r) => ignoreKey(r.platform, r.mediaId)))
      } catch {
        // Keep safe defaults
      }
    },

    async updateRules(next: FilterRulesConfig) {
      this.rules = {
        ...next,
        globalExcludeKeywords: [...next.globalExcludeKeywords],
      }
      this.rulesVersion += 1
      if (!isTauriRuntime()) return
      const saved = await saveFilterRules(this.rules)
      this.rules = saved
    },

    async setEnabled(enabled: boolean) {
      await this.updateRules({ ...this.rules, enabled })
    },

    async syncIgnoredFlags(platform: Platform, mediaIds: string[]) {
      if (!isTauriRuntime() || mediaIds.length === 0) return
      const matched = await filterIgnoredMediaIds(platform, mediaIds)
      if (matched.length === 0) return
      const next = new Set(this.ignoredKeys)
      for (const id of matched) {
        next.add(ignoreKey(platform, id))
      }
      this.ignoredKeys = next
    },

    async ignoreOne(platform: Platform, mediaId: string, artistId: string) {
      const next = new Set(this.ignoredKeys)
      next.add(ignoreKey(platform, mediaId))
      this.ignoredKeys = next
      this.rulesVersion += 1
      if (isTauriRuntime()) {
        await ignoreMedia(platform, mediaId, artistId)
      }
    },

    async ignoreMany(items: IgnoreMediaInput[]) {
      if (items.length === 0) return
      const next = new Set(this.ignoredKeys)
      for (const item of items) {
        next.add(ignoreKey(item.platform, item.mediaId))
      }
      this.ignoredKeys = next
      this.rulesVersion += 1
      if (isTauriRuntime()) {
        await ignoreMediaBatch(items)
      }
    },

    async unignoreOne(platform: Platform, mediaId: string) {
      const next = new Set(this.ignoredKeys)
      next.delete(ignoreKey(platform, mediaId))
      this.ignoredKeys = next
      this.rulesVersion += 1
      if (isTauriRuntime()) {
        await unignoreMedia(platform, mediaId)
      }
    },
  },
})
