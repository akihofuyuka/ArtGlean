<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import {
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Cloud,
  CloudDownload,
  Copy,
  FolderOpen,
  Globe,
  Info,
  RefreshCw,
  RotateCcw,
  Save,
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
import WebDavSyncSheet from '@/components/settings/WebDavSyncSheet.vue'
import AvatarImage from '@/components/ui/AvatarImage.vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Input from '@/components/ui/Input.vue'
import Sheet from '@/components/ui/Sheet.vue'
import { copyTextToClipboard } from '@/composables/useAndroidBack'
import { useAppStore } from '@/stores/app'
import { normalizeAppError } from '@/types/error'
import type { Platform, ProxyConfig } from '@/types/media'
import AboutView from '@/views/AboutView.vue'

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
onDeactivated(() => {
  showingAbout.value = false
})

const sheetSide = computed<'bottom' | 'right'>(() => (isMobileViewport.value ? 'bottom' : 'right'))

// Active secondary sheets
const accountSheetOpen = ref(false)
const activeAccountPlatform = ref<Platform>('bilibili')
const webdavSheetOpen = ref(false)
const proxySheetOpen = ref(false)
const xConfigSheetOpen = ref(false)
const showingAbout = ref(false)
const appVersion = __APP_VERSION__

const webdavConfig = ref<WebDavConfig>({
  url: '',
  username: '',
  password: '',
  includeDownloaded: false,
  includeCookies: false,
})

const webdavConfigured = computed(() =>
  Boolean(webdavConfig.value.url.trim() && webdavConfig.value.username.trim() && webdavConfig.value.password),
)

const webdavHostSummary = computed(() => {
  if (!webdavConfigured.value) return '多端同步画师、规则与忽略记录'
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
const showXAdvanced = ref(false)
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
    if (!xConfigSheetOpen.value) {
      remoteConfigUrl.value = val ?? ''
    }
  },
)

watch(xConfigSheetOpen, (open) => {
  if (open) {
    remoteConfigUrl.value = store.xConfig?.remoteUrl ?? ''
  }
})

function openAccountSheet(platform: Platform) {
  activeAccountPlatform.value = platform
  accountSheetOpen.value = true
}

async function handleOpenAbout() {
  if (store.inTauri && !store.isMobile) {
    try {
      const openedWindow = await invoke<boolean>('open_about_window')
      if (openedWindow) return
    } catch {
      // Fallback to in-app standalone About page if native window fails
    }
  }
  showingAbout.value = true
  window.scrollTo({ top: 0, behavior: 'auto' })
}

function accountSubtitle(platform: Platform): string {
  const st = store.accounts[platform]
  if (platform === 'x') {
    const handle = st.handle?.trim()
    const uid = st.accountId?.trim()
    if (handle) {
      return uid ? `@${handle} · UID ${uid}` : `@${handle}`
    }
    if (uid) {
      return `UID ${uid}`
    }
    if (st.displayName && !st.displayName.startsWith('X #')) {
      return st.displayName
    }
    return '建议使用小号登录'
  }

  if (st.displayName) {
    if (st.handle) return `${st.displayName} · @${st.handle}`
    if (st.accountId) return `${st.displayName} · UID ${st.accountId}`
    return st.displayName
  }
  if (st.handle) return `@${st.handle}`
  if (st.accountId) return `UID ${st.accountId}`
  return store.isMobile ? '支持 B 站 App 一键授权' : '支持扫码登录'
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
    store.notifyAvatarsRefresh()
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
    const prevVersion = store.xConfig?.remoteVersion ?? store.xConfig?.config.version
    const snapshot = await refreshXGraphqlConfig(remoteConfigUrl.value.trim())
    store.xConfig = snapshot
    remoteConfigUrl.value = snapshot.remoteUrl ?? ''
    const fetchedVersion = snapshot.remoteVersion ?? snapshot.config.version
    if (snapshot.source === 'manualOverride') {
      toast.info(`远端配置已拉取（${fetchedVersion}），当前仍使用手动覆盖`)
    } else if (prevVersion && prevVersion === fetchedVersion) {
      toast.success(`已是最新版本（${fetchedVersion}）`)
    } else {
      toast.success(`已更新至 ${fetchedVersion}`)
    }
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    busyConfig.value = false
  }
}

function toggleOverrideEditor() {
  showOverrideEditor.value = !showOverrideEditor.value
  if (showOverrideEditor.value && !overrideJson.value.trim() && store.xConfig?.config) {
    overrideJson.value = JSON.stringify(store.xConfig.config, null, 2)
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
  <div class="min-w-0 w-full">
    <Transition name="subpage" mode="out-in">
      <AboutView v-if="showingAbout" key="about" @back="showingAbout = false" />

      <div v-else key="settings" class="mx-auto w-full min-w-0 max-w-2xl space-y-5 overflow-x-hidden">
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
              <AvatarImage
                :src="store.accounts[platform].avatarUrl"
                :alt="platform === 'bilibili' ? 'B 站' : 'X'"
                icon-class="h-5 w-5"
              />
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
        <div class="flex w-full min-w-0 items-center justify-between gap-2 px-4 py-3.5 transition hover:bg-[#F8FAFE]">
          <button
            type="button"
            class="flex min-w-0 flex-1 cursor-pointer items-center gap-3 text-left"
            :disabled="pickingFolder"
            @click="handlePickFolder"
          >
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
          </button>

          <div class="flex shrink-0 items-center gap-1">
            <button
              v-if="store.downloadRootDir"
              type="button"
              class="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-[#555F73] transition hover:bg-[#EEF2FA] hover:text-[#1B1E28]"
              title="复制路径"
              aria-label="复制路径"
              @click="handleCopyPath(store.downloadRootDir)"
            >
              <Copy class="h-3.5 w-3.5" />
            </button>
            <button
              v-if="store.downloadLocation && !store.downloadLocation.isDefault"
              type="button"
              class="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-[#555F73] transition hover:bg-[#EEF2FA] hover:text-[#1B1E28]"
              title="恢复默认保存位置"
              aria-label="恢复默认保存位置"
              @click="handleResetFolder"
            >
              <RotateCcw class="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              class="inline-flex h-8 cursor-pointer items-center gap-0.5 rounded-full pl-2 pr-1 text-xs font-medium text-[#3B67C7] transition hover:bg-[#EEF2FA]"
              :disabled="pickingFolder"
              @click="handlePickFolder"
            >
              <span>{{ pickingFolder ? '选择中...' : '更改' }}</span>
              <ChevronRight class="h-4 w-4 text-[#8A96AB]" />
            </button>
          </div>
        </div>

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
      </div>
      <p
        v-if="!store.isMobile && store.dataRootDir"
        class="truncate px-2 font-mono text-[11px] text-[#7B8499]"
        :title="store.dataRootDir"
      >
        数据目录：{{ store.dataRootDir }}
      </p>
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
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3.5 text-left transition-all duration-150 hover:bg-[#F8FAFE] active:scale-[0.99] active:bg-[#EEF2FA]"
          @click="handleOpenAbout"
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
            class="cursor-pointer rounded-full px-4 py-2 text-xs font-medium transition-all duration-200 ease-out active:scale-95"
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
          class="space-y-2 rounded-2xl bg-[#F4F7FC] p-3.5 text-xs"
        >
          <div class="flex items-center justify-between">
            <span class="text-[#555F73]">当前版本</span>
            <Badge variant="secondary">
              {{ store.xConfig.config.version }} · {{ configSourceLabel }}
            </Badge>
          </div>
          <p class="leading-relaxed text-[#555F73]">
            正常使用时无需修改，仅在 X 突然刷不出图时点下方按钮更新即可。
          </p>
          <p v-if="remoteConfigUrl.trim()" class="truncate text-[11px] text-[#3B67C7]">
            当前使用自定义订阅源（可在下方高级选项恢复官方地址）
          </p>
        </div>

        <div class="flex flex-wrap items-center gap-2">
          <Button
            class="flex-1"
            :disabled="busyConfig"
            @click="handleRefreshRemoteXConfig"
          >
            <RefreshCw class="h-4 w-4" :class="{ 'animate-spin': busyConfig }" />
            <span>{{ busyConfig ? '检查更新中...' : '检查更新' }}</span>
          </Button>
          <Button
            v-if="store.xConfig?.source === 'manualOverride'"
            variant="outline"
            :disabled="busyConfig"
            @click="handleClearOverride"
          >
            <RotateCcw class="h-3.5 w-3.5" />
            <span>恢复默认</span>
          </Button>
        </div>

        <!-- Collapsible Advanced Options -->
        <div class="overflow-hidden rounded-2xl bg-[#F4F7FC]">
          <button
            type="button"
            class="flex w-full cursor-pointer items-center justify-between px-3.5 py-2.5 text-left text-xs font-medium text-[#555F73] transition hover:text-[#1B1E28]"
            @click="showXAdvanced = !showXAdvanced"
          >
            <span>高级选项（自定义源 / 手动编辑）</span>
            <ChevronUp v-if="showXAdvanced" class="h-4 w-4" />
            <ChevronDown v-else class="h-4 w-4" />
          </button>

          <div v-if="showXAdvanced" class="space-y-3 border-t border-[#E7EDF7] p-3.5">
            <div class="space-y-1.5">
              <div class="flex items-center justify-between">
                <label class="block text-xs font-medium text-[#555F73]">自定义订阅地址</label>
                <button
                  v-if="remoteConfigUrl.trim()"
                  type="button"
                  class="cursor-pointer text-[11px] font-medium text-[#3B67C7] hover:underline"
                  @click="remoteConfigUrl = ''"
                >
                  恢复官方地址
                </button>
              </div>
              <Input
                v-model="remoteConfigUrl"
                type="url"
                placeholder="留空则使用官方默认地址"
                class="bg-white font-mono text-xs"
              />
            </div>

            <div class="space-y-2 border-t border-[#E7EDF7] pt-3">
              <Button variant="outline" size="sm" class="bg-white" @click="toggleOverrideEditor">
                {{ showOverrideEditor ? '收起 JSON 编辑器' : '手动编辑配置 JSON' }}
              </Button>

              <div v-if="showOverrideEditor" class="space-y-2">
                <textarea
                  v-model="overrideJson"
                  rows="8"
                  placeholder="粘贴或编辑 JSON 配置内容"
                  class="box-border w-full min-w-0 max-w-full rounded-2xl border border-[#D6DEEC] bg-white p-2.5 font-mono text-[11px] leading-relaxed outline-none focus:border-[#3B67C7]"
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
          </div>
        </div>
      </div>
    </Sheet>
      </div>
    </Transition>
  </div>
</template>
