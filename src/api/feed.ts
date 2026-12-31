import { invoke } from '@tauri-apps/api/core'
import type { FeedBatch, ProxyConfig, XConfigSnapshot } from '@/types/media'

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export async function fetchBilibiliFeed(params: {
  hostMid: string
  cursor?: string
  targetImageCount?: number
}): Promise<FeedBatch> {
  return invoke<FeedBatch>('fetch_bilibili_feed', {
    hostMid: params.hostMid,
    cursor: params.cursor ?? null,
    credentials: null,
    options: params.targetImageCount
      ? {
          targetImageCount: params.targetImageCount,
          maxConsecutiveEmptyPages: 5,
          minDelayMs: 400,
          maxDelayMs: 800,
        }
      : null,
  })
}

export async function fetchXFeed(params: {
  userId: string
  cursor?: string
  thumbSize?: 'small' | 'medium'
}): Promise<FeedBatch> {
  return invoke<FeedBatch>('fetch_x_feed', {
    userId: params.userId,
    cursor: params.cursor ?? null,
    credentials: null,
    options: {
      countPerPage: 40,
      thumbSize: params.thumbSize ?? 'small',
    },
  })
}

export async function getXGraphqlConfig(): Promise<XConfigSnapshot> {
  return invoke<XConfigSnapshot>('get_x_graphql_config')
}

export async function refreshXGraphqlConfig(remoteUrl: string): Promise<XConfigSnapshot> {
  return invoke<XConfigSnapshot>('refresh_x_graphql_config', { remoteUrl })
}

export async function setXGraphqlOverride(rawJson: string): Promise<XConfigSnapshot> {
  return invoke<XConfigSnapshot>('set_x_graphql_override', { rawJson })
}

export async function clearXGraphqlOverride(): Promise<XConfigSnapshot> {
  return invoke<XConfigSnapshot>('clear_x_graphql_override')
}

export async function getProxyConfig(): Promise<ProxyConfig> {
  return invoke<ProxyConfig>('get_proxy_config')
}

export async function setProxyConfig(proxy: ProxyConfig): Promise<ProxyConfig> {
  return invoke<ProxyConfig>('set_proxy_config', { proxy })
}
