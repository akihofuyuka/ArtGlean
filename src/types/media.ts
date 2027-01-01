export type Platform = 'bilibili' | 'x'

export interface ArtworkItem {
  mediaId: string
  postId: string
  platform: Platform
  artistId: string
  artistName?: string
  thumbUrl: string
  originalUrl: string
  width?: number
  height?: number
  caption: string
  publishedAt?: number
  sourceUrl: string
  pageIndex: number
  pageTotal: number
  requiresReferer: boolean
}

export interface FeedBatch {
  platform: Platform
  artistId: string
  items: ArtworkItem[]
  nextCursor?: string
  hasMore: boolean
  pausedByCircuitBreaker: boolean
  skippedEmptyPages: number
  fetchedPages: number
}

export interface ParsedArtistInput {
  platform: Platform
  identifier:
    | { kind: 'bilibiliUid'; value: string }
    | { kind: 'xScreenName'; value: string }
    | { kind: 'xRestId'; value: string }
}

export type ProxyConfig =
  | { mode: 'system' }
  | { mode: 'manual'; url: string }
  | { mode: 'disabled' }

export interface XConfigSnapshot {
  source: 'manualOverride' | 'remoteCache' | 'embeddedFallback'
  remoteUrl?: string
  remoteVersion?: string
  config: {
    version: string
    updated_at?: string
    api_base_url: string
    endpoints: {
      user_media: { query_id: string; operation_name: string }
      user_by_screen_name: { query_id: string; operation_name: string }
    }
  }
}
