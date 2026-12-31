import type { Platform } from './media'

export type ErrorCode =
  | 'BILIBILI_RISK_CONTROL'
  | 'X_RATE_LIMITED'
  | 'COOKIE_EXPIRED'
  | 'X_CONFIG_OUTDATED'
  | 'NETWORK_PROXY'
  | 'ARTIST_NOT_FOUND'
  | 'INVALID_INPUT'
  | 'PARSE_ERROR'
  | 'IO_ERROR'
  | 'INTERNAL'

export interface AppErrorPayload {
  code: ErrorCode
  message: string
  detail?: string
  platform?: Platform
  retryAfterEpoch?: number
}

export function normalizeAppError(err: unknown): AppErrorPayload {
  if (err && typeof err === 'object' && 'code' in err && 'message' in err) {
    return err as AppErrorPayload
  }
  return {
    code: 'INTERNAL',
    message: typeof err === 'string' ? err : '操作失败，请稍后重试。',
  }
}
