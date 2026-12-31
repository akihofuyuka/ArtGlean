import { invoke } from '@tauri-apps/api/core'
import type {
  FilterRulesConfig,
  IgnoredMediaRecord,
  IgnoreMediaInput,
} from '@/types/filter'
import type { Platform } from '@/types/media'

export async function getFilterRules(): Promise<FilterRulesConfig> {
  return invoke<FilterRulesConfig>('get_filter_rules')
}

export async function saveFilterRules(rules: FilterRulesConfig): Promise<FilterRulesConfig> {
  return invoke<FilterRulesConfig>('save_filter_rules', { rules })
}

export async function ignoreMedia(
  platform: Platform,
  mediaId: string,
  artistId: string,
): Promise<void> {
  return invoke<void>('ignore_media', { platform, mediaId, artistId })
}

export async function ignoreMediaBatch(items: IgnoreMediaInput[]): Promise<number> {
  return invoke<number>('ignore_media_batch', { items })
}

export async function unignoreMedia(platform: Platform, mediaId: string): Promise<void> {
  return invoke<void>('unignore_media', { platform, mediaId })
}

export async function filterIgnoredMediaIds(
  platform: Platform,
  mediaIds: string[],
): Promise<string[]> {
  return invoke<string[]>('filter_ignored_media_ids', { platform, mediaIds })
}

export async function listIgnoredMedia(platform?: Platform): Promise<IgnoredMediaRecord[]> {
  return invoke<IgnoredMediaRecord[]>('list_ignored_media', {
    platform: platform ?? null,
  })
}
