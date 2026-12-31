import { defineStore } from 'pinia'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import {
  captureLoginWebview,
  formatProxiedImageUrl,
  getAccountStatuses,
  getImageProxyOrigin,
} from '@/api/auth'
import { getDataRootDir, getDownloadLocation } from '@/api/download'
import { getProxyConfig, getXGraphqlConfig, isTauriRuntime } from '@/api/feed'
import { AUTH_LOGIN_CAPTURED_EVENT, type AccountStatus } from '@/types/auth'
import type { DownloadLocationInfo } from '@/types/download'
import type { Platform, ProxyConfig, XConfigSnapshot } from '@/types/media'

function defaultAccountStatus(platform: Platform): AccountStatus {
  return {
    platform,
    configured: false,
    valid: false,
    message: '未登录',
    presentKeys: [],
  }
}

export const useAppStore = defineStore('app', {
  state: () => ({
    initialized: false,
    inTauri: isTauriRuntime(),
    imageProxyOrigin: '',
    dataRootDir: '',
    downloadRootDir: '',
    downloadLocation: null as DownloadLocationInfo | null,
    proxyConfig: { mode: 'system' } as ProxyConfig,
    xConfig: null as XConfigSnapshot | null,
    accounts: {
      bilibili: defaultAccountStatus('bilibili'),
      x: defaultAccountStatus('x'),
    } as Record<Platform, AccountStatus>,
    unlistenAuth: null as UnlistenFn | null,
    androidListenersBound: false,
  }),
  getters: {
    isMobile(state): boolean {
      if (state.downloadLocation) return state.downloadLocation.isMobile
      return typeof navigator !== 'undefined' && /android/i.test(navigator.userAgent)
    },
  },
  actions: {
    async bootstrap() {
      if (this.initialized || !this.inTauri) {
        this.initialized = true
        return
      }
      this.initialized = true

      try {
        const [statuses, proxy, xCfg, origin, dataDir, loc] = await Promise.all([
          getAccountStatuses(),
          getProxyConfig(),
          getXGraphqlConfig(),
          getImageProxyOrigin(),
          getDataRootDir(),
          getDownloadLocation(),
        ])

        for (const st of statuses) {
          this.accounts[st.platform] = st
        }
        this.proxyConfig = proxy
        this.xConfig = xCfg
        this.imageProxyOrigin = origin
        this.dataRootDir = dataDir
        this.setDownloadLocation(loc)
      } catch {
        // Leave graceful defaults on bootstrap error
      }

      if (!this.unlistenAuth) {
        this.unlistenAuth = await listen<AccountStatus>(AUTH_LOGIN_CAPTURED_EVENT, (event) => {
          const st = event.payload
          if (st?.platform) {
            this.accounts[st.platform] = st
            const label = st.platform === 'bilibili' ? 'B 站' : 'X'
            if (st.valid) {
              toast.success(`${label}已登录${st.displayName ? `：${st.displayName}` : ''}`)
            } else if (st.configured) {
              toast.warning(st.message || `${label}登录态已保存，请检查状态`)
            }
          }
        })
      }

      if (!this.androidListenersBound && typeof window !== 'undefined') {
        this.androidListenersBound = true
        const handleAndroidCapture = async (platform: Platform, silentOnMissing: boolean) => {
          try {
            const st = await captureLoginWebview(platform)
            this.updateAccountStatus(st)
            const label = platform === 'bilibili' ? 'B 站' : 'X'
            if (st.valid) {
              toast.success(`${label}已登录${st.displayName ? `：${st.displayName}` : ''}`)
            } else if (!silentOnMissing) {
              toast.error(st.message)
            }
          } catch {
            // Silent when user dismissed dialog without logging in
          }
        }

        window.addEventListener('artglean:android-login-ready', (ev) => {
          const platform = (ev as CustomEvent<{ platform?: Platform }>).detail?.platform
          if (platform === 'bilibili' || platform === 'x') {
            void handleAndroidCapture(platform, false)
          }
        })

        window.addEventListener('artglean:android-login-closed', (ev) => {
          const platform = (ev as CustomEvent<{ platform?: Platform }>).detail?.platform
          if (platform === 'bilibili' || platform === 'x') {
            void handleAndroidCapture(platform, true)
          }
        })
      }
    },

    setDownloadLocation(loc: DownloadLocationInfo) {
      this.downloadLocation = loc
      this.downloadRootDir = loc.displayPath
    },

    updateAccountStatus(status: AccountStatus) {
      this.accounts[status.platform] = status
    },

    proxiedImage(rawUrl: string | undefined): string | undefined {
      return formatProxiedImageUrl(rawUrl, this.imageProxyOrigin)
    },

    proxiedAvatar(rawUrl: string | undefined): string | undefined {
      if (!rawUrl) return undefined
      let target = rawUrl.trim()
      if (target.includes('hdslb.com') && !target.includes('@')) {
        target = `${target}@128w_128h.webp`
      }
      return formatProxiedImageUrl(target, this.imageProxyOrigin)
    },
  },
})
