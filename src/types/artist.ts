import type { ArtistFilterOverride } from './filter'
import type { Platform } from './media'

export interface ArtistRecord {
  id: number
  platform: Platform
  platformId: string
  handle?: string
  displayName: string
  alias?: string
  avatarUrl?: string
  groupName?: string
  excludeKeywords: string[]
  includeKeywords: string[]
  filterOverride?: ArtistFilterOverride
  createdAt: number
  updatedAt: number
}

export interface ImportArtistsResult {
  imported: number
  updated: number
  skipped: number
}
