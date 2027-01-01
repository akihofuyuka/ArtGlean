import { invoke } from '@tauri-apps/api/core'
import type { AccountStatus, BilibiliQrPollOutcome, BilibiliQrSession } from '@/types/auth'
import type { Platform } from '@/types/media'

export async function getAccountStatuses(): Promise<AccountStatus[]> {
  return invoke<AccountStatus[]>('get_account_statuses')
}

export async function openLoginWebview(platform: Platform): Promise<void> {
  return invoke<void>('open_login_webview_cmd', { platform })
}

export async function captureLoginWebview(platform: Platform): Promise<AccountStatus> {
  return invoke<AccountStatus>('capture_login_webview_cmd', { platform })
}

export async function saveManualCookie(
  platform: Platform,
  rawCookie: string,
  verifyNow = true,
): Promise<AccountStatus> {
  return invoke<AccountStatus>('save_manual_cookie', {
    platform,
    rawCookie,
    verifyNow,
  })
}

export async function verifyAccount(platform: Platform): Promise<AccountStatus> {
  return invoke<AccountStatus>('verify_account', { platform })
}

export async function logoutAccount(platform: Platform): Promise<AccountStatus> {
  return invoke<AccountStatus>('logout_account', { platform })
}

export async function getImageProxyOrigin(): Promise<string> {
  return invoke<string>('get_image_proxy_origin')
}

export async function generateBilibiliQr(): Promise<BilibiliQrSession> {
  return invoke<BilibiliQrSession>('generate_bilibili_qr_cmd')
}

export async function pollBilibiliQr(qrcodeKey: string): Promise<BilibiliQrPollOutcome> {
  return invoke<BilibiliQrPollOutcome>('poll_bilibili_qr_cmd', { qrcodeKey })
}

export async function openBilibiliAppAuth(url: string): Promise<boolean> {
  return invoke<boolean>('open_bilibili_app_auth_cmd', { url })
}

/**
 * Formats an allowlisted Bilibili (`*.hdslb.com` / `*.biliimg.com`) or X (`pbs.twimg.com` / `abs.twimg.com`)
 * URL through the local `artglean-img` anti-hotlink & proxy channel.
 */
export function formatProxiedImageUrl(rawUrl: string | undefined, origin: string): string | undefined {
  if (!rawUrl || !origin) return rawUrl
  try {
    const parsed = new URL(rawUrl)
    const host = parsed.hostname.toLowerCase()
    const allowed =
      host === 'hdslb.com' ||
      host.endsWith('.hdslb.com') ||
      host === 'biliimg.com' ||
      host.endsWith('.biliimg.com') ||
      host === 'pbs.twimg.com' ||
      host === 'abs.twimg.com'
    if (!allowed) return rawUrl
    return `${origin}/proxy?url=${encodeURIComponent(rawUrl)}`
  } catch {
    return rawUrl
  }
}

/**
 * Formats a local-first saved-media URL through `artglean-img/saved`.
 * Reads directly from local disk / Android MediaStore / SAF without hitting the network.
 */
export function formatSavedMediaUrl(
  platform: Platform,
  mediaId: string,
  origin: string,
  thumb = false,
): string | undefined {
  if (!origin || !mediaId) return undefined
  const q = `platform=${encodeURIComponent(platform)}&media_id=${encodeURIComponent(mediaId)}${thumb ? '&thumb=1' : ''}`
  return `${origin}/saved?${q}`
}
