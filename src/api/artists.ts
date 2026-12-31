import { invoke } from '@tauri-apps/api/core'
import type { ArtistRecord, ImportArtistsResult } from '@/types/artist'
import type { ArtistFilterOverride } from '@/types/filter'
import type { Platform } from '@/types/media'

export async function listArtists(
  platform?: Platform,
  groupName?: string,
): Promise<ArtistRecord[]> {
  return invoke<ArtistRecord[]>('list_artists', {
    platform: platform ?? null,
    groupName: groupName ?? null,
  })
}

export async function listArtistGroups(): Promise<string[]> {
  return invoke<string[]>('list_artist_groups')
}

export async function addArtist(params: {
  input: string
  platformHint?: Platform
  alias?: string
  groupName?: string
}): Promise<ArtistRecord> {
  return invoke<ArtistRecord>('add_artist', {
    input: params.input,
    platformHint: params.platformHint ?? null,
    alias: params.alias?.trim() || null,
    groupName: params.groupName?.trim() || null,
  })
}

export async function updateArtist(params: {
  id: number
  alias?: string
  groupName?: string
  displayName?: string
  excludeKeywords?: string[]
  includeKeywords?: string[]
}): Promise<ArtistRecord> {
  return invoke<ArtistRecord>('update_artist', {
    id: params.id,
    alias: params.alias?.trim() || null,
    groupName: params.groupName?.trim() || null,
    displayName: params.displayName?.trim() || null,
    excludeKeywords: params.excludeKeywords ?? null,
    includeKeywords: params.includeKeywords ?? null,
  })
}

export async function updateArtistFilterRules(params: {
  id: number
  excludeKeywords: string[]
  includeKeywords: string[]
  filterOverride: ArtistFilterOverride | null
}): Promise<ArtistRecord> {
  return invoke<ArtistRecord>('update_artist_filter_rules', {
    id: params.id,
    excludeKeywords: params.excludeKeywords,
    includeKeywords: params.includeKeywords,
    filterOverride: params.filterOverride,
  })
}

export async function deleteArtist(id: number): Promise<void> {
  return invoke<void>('delete_artist', { id })
}

export async function exportArtistsJson(): Promise<string> {
  return invoke<string>('export_artists_json')
}

export async function importArtistsJson(rawJson: string): Promise<ImportArtistsResult> {
  return invoke<ImportArtistsResult>('import_artists_json', { rawJson })
}
