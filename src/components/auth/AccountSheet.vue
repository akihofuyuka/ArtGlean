<script setup lang="ts">
import QRCode from 'qrcode'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import {
  ChevronDown,
  ChevronUp,
  ExternalLink,
  KeyRound,
  LogOut,
  QrCode,
  RefreshCw,
  ShieldAlert,
  Smartphone,
  UserCircle2,
} from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import {
  captureLoginWebview,
  generateBilibiliQr,
  logoutAccount,
  openBilibiliAppAuth,
  openLoginWebview,
  pollBilibiliQr,
  saveManualCookie,
  verifyAccount,
} from '@/api/auth'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Sheet from '@/components/ui/Sheet.vue'
import { useAppStore } from '@/stores/app'
import type { BilibiliQrState } from '@/types/auth'
import { normalizeAppError } from '@/types/error'
import type { Platform } from '@/types/media'

const open = defineModel<boolean>('open', { default: false })

const props = defineProps<{
  platform: Platform
  side: 'bottom' | 'right'
}>()

const store = useAppStore()

const status = computed(() => store.accounts[props.platform])
const title = computed(() => (props.platform === 'bilibili' ? 'B 站账号' : 'X 账号'))
const avatarSrc = computed(() => store.proxiedAvatar(status.value.avatarUrl))
const cookiePlaceholder = computed(() =>
  props.platform === 'bilibili'
    ? '粘贴包含 SESSDATA 的 Cookie'
    : '粘贴包含 auth_token 和 ct0 的 Cookie',
)

const busyAction = ref<'qr' | 'open' | 'capture' | 'verify' | 'save' | 'logout' | null>(null)
const webviewOpened = ref(false)
const showManual = ref(false)
const manualCookieInput = ref('')

// Bilibili QR / App deep-link state
const qrKey = ref('')
const qrUrl = ref('')
const qrImageDataUrl = ref('')
const qrState = ref<BilibiliQrState | null>(null)
const qrStatusText = ref('')
let qrPollTimer: ReturnType<typeof setInterval> | null = null
let pollingInFlight = false

function handleVisibilityResume() {
  if (document.visibilityState === 'visible' && open.value && qrKey.value) {
    void pollOnce(qrKey.value)
  }
}

function stopQrPolling() {
  if (qrPollTimer) {
    clearInterval(qrPollTimer)
    qrPollTimer = null
  }
  document.removeEventListener('visibilitychange', handleVisibilityResume)
  pollingInFlight = false
}

function resetQrSession() {
  stopQrPolling()
  qrKey.value = ''
  qrUrl.value = ''
  qrImageDataUrl.value = ''
  qrState.value = null
  qrStatusText.value = ''
}

watch(
  [open, () => props.platform],
  ([isOpen]) => {
    if (!isOpen) {
      resetQrSession()
      showManual.value = false
      webviewOpened.value = false
    } else {
      resetQrSession()
    }
  },
)

onBeforeUnmount(stopQrPolling)

function showError(err: unknown) {
  const payload = normalizeAppError(err)
  toast.error(payload.message, payload.detail ? { description: payload.detail } : undefined)
}

async function pollOnce(key: string) {
  if (pollingInFlight || !open.value || qrKey.value !== key) return
  pollingInFlight = true
  try {
    const outcome = await pollBilibiliQr(key)
    qrState.value = outcome.status
    qrStatusText.value = outcome.message
    if (outcome.status === 'confirmed' && outcome.account) {
      stopQrPolling()
      store.updateAccountStatus(outcome.account)
      toast.success(`已登录：${outcome.account.displayName ?? 'B 站'}`)
      open.value = false
    } else if (outcome.status === 'expired') {
      stopQrPolling()
    }
  } catch {
    // Keep polling through brief background/network switches
  } finally {
    pollingInFlight = false
  }
}

function startQrPolling(key: string) {
  stopQrPolling()
  document.addEventListener('visibilitychange', handleVisibilityResume)
  qrPollTimer = setInterval(() => {
    void pollOnce(key)
  }, 1800)
}

async function handleBilibiliQrOrAppAuth(launchAppFirst: boolean) {
  busyAction.value = 'qr'
  try {
    const session = await generateBilibiliQr()
    qrKey.value = session.qrcodeKey
    qrUrl.value = session.url
    qrState.value = 'waiting'
    qrImageDataUrl.value = await QRCode.toDataURL(session.url, {
      width: 220,
      margin: 2,
      color: { dark: '#1B1E28', light: '#FFFFFF' },
    })

    startQrPolling(session.qrcodeKey)

    if (launchAppFirst && store.isMobile) {
      const launched = await openBilibiliAppAuth(session.url)
      if (launched) {
        qrStatusText.value = '已在 B 站 App 打开授权页，确认后返回即可'
        toast.info('请在 B 站 App 中确认登录')
      } else {
        qrStatusText.value = '未检测到 B 站 App，可截图扫码或改用网页登录'
        toast.info('未检测到 B 站 App，已生成二维码')
      }
    } else {
      qrStatusText.value = '请使用手机 B 站扫码确认'
    }
  } catch (err) {
    showError(err)
  } finally {
    busyAction.value = null
  }
}

async function handleOpenWebview() {
  busyAction.value = 'open'
  try {
    await openLoginWebview(props.platform)
    webviewOpened.value = true
    toast.info('登录完成后会自动保存')
  } catch (err) {
    showError(err)
  } finally {
    busyAction.value = null
  }
}

async function handleCaptureWebview() {
  busyAction.value = 'capture'
  try {
    const updated = await captureLoginWebview(props.platform)
    store.updateAccountStatus(updated)
    if (updated.valid) {
      webviewOpened.value = false
      toast.success(`已登录：${updated.displayName ?? title.value}`)
      open.value = false
    } else {
      toast.error(updated.message)
    }
  } catch (err) {
    showError(err)
  } finally {
    busyAction.value = null
  }
}

async function handleVerify() {
  busyAction.value = 'verify'
  try {
    const updated = await verifyAccount(props.platform)
    store.updateAccountStatus(updated)
    if (updated.valid) {
      toast.success('登录有效')
    } else {
      toast.error(updated.message || '登录已失效，请重新登录')
    }
  } catch (err) {
    showError(err)
  } finally {
    busyAction.value = null
  }
}

async function handleSaveManual() {
  if (!manualCookieInput.value.trim()) {
    toast.error('请先粘贴 Cookie')
    return
  }
  busyAction.value = 'save'
  try {
    const updated = await saveManualCookie(props.platform, manualCookieInput.value, true)
    store.updateAccountStatus(updated)
    manualCookieInput.value = ''
    showManual.value = false
    if (updated.valid) {
      toast.success(`已登录：${updated.displayName ?? title.value}`)
      open.value = false
    } else {
      toast.error(updated.message)
    }
  } catch (err) {
    showError(err)
  } finally {
    busyAction.value = null
  }
}

async function handleLogout() {
  busyAction.value = 'logout'
  try {
    const cleared = await logoutAccount(props.platform)
    store.updateAccountStatus(cleared)
    resetQrSession()
    webviewOpened.value = false
    toast.info('已退出登录')
  } catch (err) {
    showError(err)
  } finally {
    busyAction.value = null
  }
}
</script>

<template>
  <Sheet v-model:open="open" :title="title" :side="side">
    <div class="space-y-4">
      <!-- Account Summary Card -->
      <div class="flex items-center justify-between gap-3 rounded-2xl bg-[#F6F8FC] p-3.5">
        <div class="flex min-w-0 items-center gap-3">
          <div
            class="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-2xl bg-white text-[#3B67C7] shadow-2xs"
          >
            <img
              v-if="avatarSrc"
              :src="avatarSrc"
              :alt="status.displayName ?? title"
              class="h-full w-full object-cover"
            />
            <UserCircle2 v-else class="h-5 w-5" />
          </div>
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <span class="truncate text-sm font-semibold text-[#1B1E28]">
                {{ status.displayName || (status.configured ? '已保存账号' : '未登录') }}
              </span>
              <Badge
                :variant="status.valid ? 'success' : status.configured ? 'warning' : 'secondary'"
              >
                {{ status.valid ? '已登录' : status.configured ? '已失效' : '未登录' }}
              </Badge>
            </div>
            <p v-if="status.handle || status.accountId" class="mt-0.5 truncate text-xs text-[#555F73]">
              <template v-if="status.handle">@{{ status.handle }}</template>
              <template v-else-if="status.accountId">UID {{ status.accountId }}</template>
            </p>
          </div>
        </div>

        <Button
          v-if="status.configured"
          variant="ghost"
          size="icon"
          class="shrink-0 text-[#9A342E] hover:bg-[#FCECEB] hover:text-[#7D2622]"
          aria-label="退出登录"
          :disabled="busyAction !== null"
          @click="handleLogout"
        >
          <LogOut class="h-4 w-4" />
        </Button>
      </div>

      <!-- X Alt Account Notice -->
      <div
        v-if="platform === 'x'"
        class="flex items-center gap-2 rounded-2xl bg-[#FDF5E6] px-3.5 py-2.5 text-xs text-[#734A08]"
      >
        <ShieldAlert class="h-4 w-4 shrink-0 text-[#B4720C]" />
        <span>建议使用小号登录</span>
      </div>

      <!-- Bilibili Auth Actions -->
      <template v-if="platform === 'bilibili'">
        <div class="flex flex-wrap gap-2">
          <Button
            v-if="store.isMobile"
            class="flex-1"
            :disabled="busyAction !== null"
            @click="handleBilibiliQrOrAppAuth(true)"
          >
            <Smartphone class="h-4 w-4" />
            <span>{{ busyAction === 'qr' ? '拉起中...' : 'B 站 App 一键授权' }}</span>
          </Button>
          <Button
            v-else
            class="flex-1"
            :disabled="busyAction !== null"
            @click="handleBilibiliQrOrAppAuth(false)"
          >
            <QrCode class="h-4 w-4" />
            <span>{{ busyAction === 'qr' ? '生成中...' : '扫码登录' }}</span>
          </Button>

          <Button variant="outline" :disabled="busyAction !== null" @click="handleOpenWebview">
            <ExternalLink class="h-4 w-4" />
            <span>网页登录</span>
          </Button>
        </div>

        <!-- QR Code & Status Box -->
        <div
          v-if="qrImageDataUrl"
          class="flex flex-col items-center gap-3 rounded-2xl border border-[#DCE4F2] bg-[#F6F8FC] p-4 text-center"
        >
          <img
            :src="qrImageDataUrl"
            alt="B 站登录二维码"
            class="h-44 w-44 rounded-2xl bg-white p-2 shadow-2xs"
            :class="{ 'opacity-40': qrState === 'expired' }"
          />
          <p class="text-xs font-medium text-[#1B1E28]">{{ qrStatusText }}</p>
          <div class="flex flex-wrap justify-center gap-2">
            <Button
              v-if="store.isMobile && qrUrl && qrState !== 'expired'"
              variant="tonal"
              size="sm"
              @click="openBilibiliAppAuth(qrUrl)"
            >
              <Smartphone class="h-3.5 w-3.5" />
              <span>再次唤起 B 站</span>
            </Button>
            <Button
              v-if="qrState === 'expired'"
              size="sm"
              @click="handleBilibiliQrOrAppAuth(store.isMobile)"
            >
              <RefreshCw class="h-3.5 w-3.5" />
              <span>刷新二维码</span>
            </Button>
          </div>
        </div>
      </template>

      <!-- X Auth Actions -->
      <template v-else>
        <div class="flex flex-wrap gap-2">
          <Button class="flex-1" :disabled="busyAction !== null" @click="handleOpenWebview">
            <ExternalLink class="h-4 w-4" />
            <span>{{ busyAction === 'open' ? '打开中...' : '内置登录' }}</span>
          </Button>

          <Button
            v-if="webviewOpened"
            variant="tonal"
            :disabled="busyAction !== null"
            @click="handleCaptureWebview"
          >
            <KeyRound class="h-4 w-4" />
            <span>{{ busyAction === 'capture' ? '获取中...' : '提取登录态' }}</span>
          </Button>
        </div>
      </template>

      <!-- Secondary Actions -->
      <div class="flex flex-wrap items-center gap-2 border-t border-[#EEF2FA] pt-3">
        <Button
          v-if="status.configured"
          variant="outline"
          size="sm"
          :disabled="busyAction !== null"
          @click="handleVerify"
        >
          <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': busyAction === 'verify' }" />
          <span>检查状态</span>
        </Button>

        <Button
          v-if="webviewOpened && platform === 'bilibili'"
          variant="tonal"
          size="sm"
          :disabled="busyAction !== null"
          @click="handleCaptureWebview"
        >
          <KeyRound class="h-3.5 w-3.5" />
          <span>提取登录态</span>
        </Button>

        <Button variant="ghost" size="sm" @click="showManual = !showManual">
          <span>粘贴 Cookie</span>
          <ChevronUp v-if="showManual" class="h-3.5 w-3.5" />
          <ChevronDown v-else class="h-3.5 w-3.5" />
        </Button>
      </div>

      <div v-if="showManual" class="space-y-2.5 rounded-2xl bg-[#F6F8FC] p-3">
        <textarea
          v-model="manualCookieInput"
          rows="3"
          :placeholder="cookiePlaceholder"
          class="box-border w-full min-w-0 max-w-full rounded-2xl border border-[#D6DEEC] bg-white p-2.5 font-mono text-xs text-[#1B1E28] outline-none transition focus:border-[#3B67C7]"
        />
        <div class="flex justify-end gap-2">
          <Button variant="ghost" size="sm" @click="showManual = false">取消</Button>
          <Button size="sm" :disabled="busyAction !== null" @click="handleSaveManual">
            {{ busyAction === 'save' ? '保存中...' : '保存' }}
          </Button>
        </div>
      </div>
    </div>
  </Sheet>
</template>
