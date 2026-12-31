<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import {
  ChevronRight,
  Cloud,
  CloudDownload,
  Copy,
  FolderOpen,
  Globe,
  Info,
  RotateCcw,
  Save,
  UserCircle2,
} from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import { pickDownloadFolder, resetDownloadRootDir } from '@/api/download'
import {
  clearXGraphqlOverride,
  refreshXGraphqlConfig,
  setProxyConfig,
  setXGraphqlOverride,
} from '@/api/feed'
import { getWebDavConfig, type WebDavConfig } from '@/api/sync'
import AccountSheet from '@/components/auth/AccountSheet.vue'
import AboutSheet from '@/components/settings/AboutSheet.vue'
import WebDavSyncSheet from '@/components/settings/WebDavSyncSheet.vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Input from '@/components/ui/Input.vue'
import Sheet from '@/components/ui/Sheet.vue'
import { copyTextToClipboard } from '@/composables/useAndroidBack'
import { useAppStore } from '@/stores/app'
import { normalizeAppError } from '@/types/error'
import type { Platform, ProxyConfig } from '@/types/media'

const store = useAppStore()

const isMobileViewport = ref(false)
function updateViewport() {
  isMobileViewport.value = window.innerWidth < 768
}
onMounted(() => {
  updateViewport()
  window.addEventListener('resize', updateViewport)
  if (store.inTauri) {
    void getWebDavConfig()
      .then((cfg) => {
        webdavConfig.value = cfg
      })
      .catch(() => {})
  }
})
onBeforeUnmount(() => {
  window.removeEventListener('resize', updateViewport)
})

const sheetSide = computed<'bottom' | 'right'>(() => (isMobileViewport.value ? 'bottom' : 'right'))

// Active secondary sheets
const accountSheetOpen = ref(false)
const activeAccountPlatform = ref<Platform>('bilibili')
const webdavSheetOpen = ref(false)
const proxySheetOpen = ref(false)
const xConfigSheetOpen = ref(false)
const aboutSheetOpen = ref(false)
const appVersion = __APP_VERSION__

const webdavConfig = ref<WebDavConfig>({
  url: '',
  username: '',
  password: '',
  includeCookies: false,
})

const webdavConfigured = computed(() =>
  Boolean(webdavConfig.value.url.trim() && webdavConfig.value.username.trim() && webdavConfig.value.password),
)

const webdavHostSummary = computed(() => {
  if (!webdavConfigured.value) return '多端同步画师、规则与已存记录'
  try {
    const u = new URL(webdavConfig.value.url.trim())
    const path = u.pathname.replace(/\/+$/, '')
    return `${u.host}${path}`
  } catch {
    return webdavConfig.value.url.trim()
  }
})

// Folder picker state
const pickingFolder = ref(false)

// Proxy sheet state
const proxyMode = ref<'system' | 'manual' | 'disabled'>(store.proxyConfig.mode)
const manualProxyUrl = ref(store.proxyConfig.mode === 'manual' ? store.proxyConfig.url : '')
const savingProxy = ref(false)

// X config sheet state
const remoteConfigUrl = ref(store.xConfig?.remoteUrl ?? '')
const overrideJson = ref('')
const showOverrideEditor = ref(false)
const busyConfig = ref(false)

const proxySummary = computed(() => {
  switch (store.proxyConfig.mode) {
    case 'manual':
      return store.proxyConfig.url || '手动代理'
    case 'disabled':
      return '直连'
    default:
      return '跟随系统'
  }
})

const configSourceLabel = computed(() => {
  switch (store.xConfig?.source) {
    case 'manualOverride':
      return '自定义'
    case 'remoteCache':
      return '已更新'
    default:
      return '默认'
  }
})

watch(
  () => store.proxyConfig,
  (val) => {
    proxyMode.value = val.mode
    if (val.mode === 'manual') manualProxyUrl.value = val.url
  },
  { deep: true },
)

watch(
  () => store.xConfig?.remoteUrl,
  (val) => {
    if (val && !remoteConfigUrl.value) remoteConfigUrl.value = val
  },
)

function openAccountSheet(platform: Platform) {
  activeAccountPlatform.value = platform
  accountSheetOpen.value = true
}

function accountSubtitle(platform: Platform): string {
  const st = store.accounts[platform]
  if (st.displayName) {
    if (st.handle) return `${st.displayName} · @${st.handle}`
    if (st.accountId) return `${st.displayName} · UID ${st.accountId}`
    return st.displayName
  }
  if (st.handle) return `@${st.handle}`
  if (st.accountId) return `UID ${st.accountId}`
  if (platform === 'bilibili') {
    return store.isMobile ? '支持 B 站 App 一键授权' : '支持扫码登录'
  }
  return '建议使用小号登录'
}

async function handlePickFolder() {
  if (pickingFolder.value) return
  pickingFolder.value = true
  try {
    const updated = await pickDownloadFolder()
    if (updated) {
      store.setDownloadLocation(updated)
      toast.success('保存位置已更新')
    }
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    pickingFolder.value = false
  }
}

async function handleResetFolder() {
  try {
    const updated = await resetDownloadRootDir()
    store.setDownloadLocation(updated)
    toast.info('已恢复默认保存位置')
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

async function handleCopyPath(path: string) {
  const ok = await copyTextToClipboard(path)
  if (ok) toast.success('已复制路径')
}

async function handleSaveProxy() {
  const payload: ProxyConfig =
    proxyMode.value === 'manual'
      ? { mode: 'manual', url: manualProxyUrl.value.trim() }
      : { mode: proxyMode.value }

  savingProxy.value = true
  try {
    store.proxyConfig = await setProxyConfig(payload)
    toast.success('代理设置已保存')
    proxySheetOpen.value = false
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    savingProxy.value = false
  }
}

async function handleRefreshRemoteXConfig() {
  busyConfig.value = true
  try {
    const snapshot = await refreshXGraphqlConfig(remoteConfigUrl.value.trim())
    store.xConfig = snapshot
    toast.success(`已更新至 ${snapshot.config.version}`)
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    busyConfig.value = false
  }
}

async function handleApplyManualOverride() {
  busyConfig.value = true
  try {
    const snapshot = await setXGraphqlOverride(overrideJson.value)
    store.xConfig = snapshot
    showOverrideEditor.value = false
    overrideJson.value = ''
    toast.success('已应用自定义配置')
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    busyConfig.value = false
  }
}

async function handleClearOverride() {
  busyConfig.value = true
  try {
    const snapshot = await clearXGraphqlOverride()
    store.xConfig = snapshot
    toast.info('已恢复默认配置')
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    busyConfig.value = false
  }
}
</script>

<template>
  <div class="mx-auto w-full min-w-0 max-w-2xl space-y-5 overflow-x-hidden">
    <h2 class="px-1 text-base font-semibold tracking-tight text-[#1B1E28]">设置</h2>

    <!-- Group 1: Accounts -->
    <section class="space-y-1.5">
      <h3 class="px-2 text-xs font-medium text-[#555F73]">账号</h3>
      <div class="divide-y divide-[#EEF2FA] overflow-hidden rounded-3xl border border-[#DCE4F2] bg-white shadow-2xs">
        <button
          v-for="platform in (['bilibili', 'x'] as const)"
          :key="platform"
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3.5 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          @click="openAccountSheet(platform)"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-2xl bg-[#EEF2FA] text-[#3B67C7]"
            >
              <img
                v-if="store.accounts[platform].avatarUrl"
                :src="store.proxiedAvatar(store.accounts[platform].avatarUrl)"
                :alt="platform === 'bilibili' ? 'B 站' : 'X'"
                class="h-full w-full object-cover"
              />
              <UserCircle2 v-else class="h-5 w-5" />
            </div>
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-2">
                <span class="text-sm font-medium text-[#1B1E28]">
                  {{ platform === 'bilibili' ? 'B 站' : 'X' }}
                </span>
                <Badge
                  :variant="
                    store.accounts[platform].valid
                      ? 'success'
                      : store.accounts[platform].configured
                        ? 'warning'
                        : 'secondary'
                  "
                >
                  {{
                    store.accounts[platform].valid
                      ? '已登录'
                      : store.accounts[platform].configured
                        ? '已失效'
                        : '未登录'
                  }}
                </Badge>
              </div>
              <p class="mt-0.5 truncate text-xs text-[#555F73]">
                {{ accountSubtitle(platform) }}
              </p>
            </div>
          </div>
          <ChevronRight class="h-4 w-4 shrink-0 text-[#8A96AB]" />
        </button>
      </div>
    </section>

    <!-- Group 2: Storage -->
    <section class="space-y-1.5">
      <h3 class="px-2 text-xs font-medium text-[#555F73]">存储</h3>
      <div class="divide-y divide-[#EEF2FA] overflow-hidden rounded-3xl border border-[#DCE4F2] bg-white shadow-2xs">
        <button
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3.5 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          :disabled="pickingFolder"
          @click="handlePickFolder"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-[#EEF2FA] text-[#3B67C7]"
            >
              <FolderOpen class="h-4 w-4" />
            </div>
            <div class="min-w-0 flex-1">
              <span class="block text-sm font-medium text-[#1B1E28]">保存位置</span>
              <p class="mt-0.5 truncate font-mono text-[11px] text-[#555F73]">
                {{ store.downloadRootDir || '系统相册 · Pictures/ArtGlean' }}
              </p>
            </div>
          </div>
          <div class="flex shrink-0 items-center gap-1 text-xs font-medium text-[#3B67C7]">
            <span>{{ pickingFolder ? '选择中...' : '更改' }}</span>
            <ChevronRight class="h-4 w-4 text-[#8A96AB]" />
          </div>
        </button>

        <button
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3.5 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          @click="webdavSheetOpen = true"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-[#EEF2FA] text-[#3B67C7]"
            >
              <Cloud class="h-4 w-4" />
            </div>
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-2">
                <span class="text-sm font-medium text-[#1B1E28]">WebDAV 同步</span>
                <Badge v-if="webdavConfigured" variant="success">已配置</Badge>
              </div>
              <p class="mt-0.5 truncate text-xs text-[#555F73]">
                {{ webdavHostSummary }}
              </p>
            </div>
          </div>
          <ChevronRight class="h-4 w-4 shrink-0 text-[#8A96AB]" />
        </button>

        <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 text-xs">
          <div class="flex items-center gap-1.5">
            <Button
              variant="ghost"
              size="sm"
              class="h-7 px-2.5 text-xs text-[#555F73]"
              @click="handleCopyPath(store.downloadRootDir)"
            >
              <Copy class="h-3.5 w-3.5" />
              <span>复制路径</span>
            </Button>
            <Button
              v-if="store.downloadLocation && !store.downloadLocation.isDefault"
              variant="ghost"
              size="sm"
              class="h-7 px-2.5 text-xs text-[#555F73]"
              @click="handleResetFolder"
            >
              <RotateCcw class="h-3.5 w-3.5" />
              <span>恢复默认</span>
            </Button>
          </div>
          <span
            v-if="!store.isMobile && store.dataRootDir"
            class="max-w-[220px] truncate font-mono text-[11px] text-[#7B8499]"
            :title="store.dataRootDir"
          >
            数据：{{ store.dataRootDir }}
          </span>
        </div>
      </div>
    </section>

    <!-- Group 3: Network & Advanced -->
    <section class="space-y-1.5">
      <h3 class="px-2 text-xs font-medium text-[#555F73]">网络与高级</h3>
      <div class="divide-y divide-[#EEF2FA] overflow-hidden rounded-3xl border border-[#DCE4F2] bg-white shadow-2xs">
        <button
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3.5 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          @click="proxySheetOpen = true"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-[#EEF2FA] text-[#3B67C7]"
            >
              <Globe class="h-4 w-4" />
            </div>
            <span class="text-sm font-medium text-[#1B1E28]">网络代理</span>
          </div>
          <div class="flex min-w-0 max-w-[52%] items-center gap-1.5 text-xs text-[#555F73]">
            <span class="truncate">{{ proxySummary }}</span>
            <ChevronRight class="h-4 w-4 shrink-0 text-[#8A96AB]" />
          </div>
        </button>

        <button
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3.5 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          @click="xConfigSheetOpen = true"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-[#EEF2FA] text-[#3B67C7]"
            >
              <CloudDownload class="h-4 w-4" />
            </div>
            <span class="text-sm font-medium text-[#1B1E28]">X 接口配置</span>
          </div>
          <div class="flex shrink-0 items-center gap-1.5 text-xs text-[#555F73]">
            <span v-if="store.xConfig">
              {{ store.xConfig.config.version }} · {{ configSourceLabel }}
            </span>
            <ChevronRight class="h-4 w-4 text-[#8A96AB]" />
          </div>
        </button>
      </div>
    </section>

    <!-- Group 4: About -->
    <section class="space-y-1.5">
      <h3 class="px-2 text-xs font-medium text-[#555F73]">其他</h3>
      <div class="overflow-hidden rounded-3xl border border-[#DCE4F2] bg-white shadow-2xs">
        <button
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3.5 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          @click="aboutSheetOpen = true"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <div
              class="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-[#EEF2FA] text-[#3B67C7]"
            >
              <Info class="h-4 w-4" />
            </div>
            <span class="text-sm font-medium text-[#1B1E28]">关于 ArtGlean</span>
          </div>
          <div class="flex shrink-0 items-center gap-1.5 text-xs text-[#555F73]">
            <span>v{{ appVersion }}</span>
            <ChevronRight class="h-4 w-4 text-[#8A96AB]" />
          </div>
        </button>
      </div>
    </section>

    <!-- Secondary Account Sheet -->
    <AccountSheet
      v-model:open="accountSheetOpen"
      :platform="activeAccountPlatform"
      :side="sheetSide"
    />

    <!-- Secondary WebDAV Sync Sheet -->
    <WebDavSyncSheet
      v-model:open="webdavSheetOpen"
      :side="sheetSide"
      :config="webdavConfig"
      @updated="(cfg) => (webdavConfig = cfg)"
    />

    <!-- Secondary About Sheet -->
    <AboutSheet v-model:open="aboutSheetOpen" :side="sheetSide" />

    <!-- Secondary Proxy Sheet -->
    <Sheet v-model:open="proxySheetOpen" title="网络代理" :side="sheetSide">
      <div class="space-y-4">
        <div class="flex flex-wrap gap-2">
          <button
            v-for="opt in [
              { id: 'system', label: '跟随系统' },
              { id: 'manual', label: '手动代理' },
              { id: 'disabled', label: '直连' },
            ] as const"
            :key="opt.id"
            type="button"
            class="cursor-pointer rounded-full px-4 py-2 text-xs font-medium transition"
            :class="
              proxyMode === opt.id
                ? 'bg-[#DAE6FF] text-[#112D63]'
                : 'bg-[#F6F8FC] text-[#555F73] hover:bg-[#EEF2FA]'
            "
            @click="proxyMode = opt.id"
          >
            {{ opt.label }}
          </button>
        </div>

        <div v-if="proxyMode === 'manual'" class="space-y-1.5">
          <label class="block text-xs font-medium text-[#555F73]">代理地址</label>
          <Input
            v-model="manualProxyUrl"
            placeholder="http://127.0.0.1:8080 或 socks5://127.0.0.1:1080"
            class="font-mono text-xs"
          />
        </div>

        <div class="flex justify-end pt-2">
          <Button :disabled="savingProxy" @click="handleSaveProxy">
            <Save class="h-4 w-4" />
            <span>{{ savingProxy ? '保存中...' : '保存' }}</span>
          </Button>
        </div>
      </div>
    </Sheet>

    <!-- Secondary X Config Sheet -->
    <Sheet v-model:open="xConfigSheetOpen" title="X 接口配置" :side="sheetSide">
      <div class="space-y-4">
        <div
          v-if="store.xConfig"
          class="flex items-center justify-between rounded-2xl bg-[#F6F8FC] px-3.5 py-2.5 text-xs"
        >
          <span class="text-[#555F73]">当前版本</span>
          <Badge variant="secondary">
            {{ store.xConfig.config.version }} · {{ configSourceLabel }}
          </Badge>
        </div>

        <div class="space-y-1.5">
          <label class="block text-xs font-medium text-[#555F73]">远端配置订阅地址</label>
          <div class="flex min-w-0 gap-2">
            <Input
              v-model="remoteConfigUrl"
              type="url"
              placeholder="输入 JSON 配置 URL"
              class="min-w-0 flex-1 text-xs"
            />
            <Button
              size="sm"
              class="h-10 shrink-0"
              :disabled="busyConfig || !remoteConfigUrl.trim()"
              @click="handleRefreshRemoteXConfig"
            >
              更新
            </Button>
          </div>
        </div>

        <div class="flex flex-wrap gap-2 border-t border-[#EEF2FA] pt-3">
          <Button variant="outline" size="sm" @click="showOverrideEditor = !showOverrideEditor">
            {{ showOverrideEditor ? '收起 JSON' : '手动覆盖 JSON' }}
          </Button>
          <Button
            v-if="store.xConfig?.source === 'manualOverride'"
            variant="destructive"
            size="sm"
            :disabled="busyConfig"
            @click="handleClearOverride"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            <span>恢复默认</span>
          </Button>
        </div>

        <div v-if="showOverrideEditor" class="space-y-2.5">
          <textarea
            v-model="overrideJson"
            rows="6"
            placeholder="粘贴 JSON 配置内容"
            class="box-border w-full min-w-0 max-w-full rounded-2xl border border-[#D6DEEC] bg-[#F6F8FC] p-2.5 font-mono text-xs outline-none focus:border-[#3B67C7] focus:bg-white"
          />
          <div class="flex justify-end">
            <Button
              size="sm"
              :disabled="busyConfig || !overrideJson.trim()"
              @click="handleApplyManualOverride"
            >
              应用配置
            </Button>
          </div>
        </div>
      </div>
    </Sheet>
  </div>
</template>
