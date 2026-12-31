import type { Platform } from './media'

export const AUTH_LOGIN_CAPTURED_EVENT = 'artglean://auth-login-captured'

export interface AccountStatus {
  platform: Platform
  configured: boolean
  valid: boolean
  accountId?: string
  displayName?: string
  handle?: string
  avatarUrl?: string
  checkedAt?: number
  message: string
  presentKeys: string[]
}

export interface BilibiliQrSession {
  url: string
  qrcodeKey: string
}

export type BilibiliQrState = 'waiting' | 'scanned' | 'expired' | 'confirmed'

export interface BilibiliQrPollOutcome {
  status: BilibiliQrState
  message: string
  account?: AccountStatus
}
