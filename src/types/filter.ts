import type { Platform } from './media'

export interface FilterRulesConfig {
  enabled: boolean
  filterAspectRatio: boolean
  maxAspectRatio: number
  filterSmallImage: boolean
  minLongEdgePx: number
  globalExcludeKeywords: string[]
}

export interface ArtistFilterOverride {
  disableRuleFilter: boolean
  overrideSizeRules: boolean
  filterAspectRatio?: boolean
  maxAspectRatio?: number
  filterSmallImage?: boolean
  minLongEdgePx?: number
  ignoreGlobalKeywords: boolean
}

export interface IgnoredMediaRecord {
  platform: Platform
  mediaId: string
  artistId: string
  ignoredAt: number
}

export interface IgnoreMediaInput {
  platform: Platform
  mediaId: string
  artistId: string
}

export type SoftFilterReasonKind =
  | 'ignored'
  | 'aspectRatio'
  | 'smallImage'
  | 'keyword'
  | 'notIncluded'

export interface SoftFilterResult {
  filtered: boolean
  kind?: SoftFilterReasonKind
  label?: string
}
