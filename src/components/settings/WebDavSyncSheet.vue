<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  CheckCircle2,
  CloudDownload,
  CloudUpload,
  Eye,
  EyeOff,
  Loader2,
  RefreshCw,
  ShieldAlert,
} from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import { getAccountStatuses } from '@/api/auth'
import {
  saveWebDavConfig,
  testWebDavConnection,
  webdavPullSync,
  webdavPushSync,
  type WebDavConfig,
  type WebDavRemoteStatus,
} from '@/api/sync'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Input from '@/components/ui/Input.vue'
import Sheet from '@/components/ui/Sheet.vue'
import Switch from '@/components/ui/Switch.vue'
import { useAppStore } from '@/stores/app'
import { useArtistsStore } from '@/stores/artists'
import { useDownloadsStore } from '@/stores/downloads'
import { useFilterStore } from '@/stores/filter'
import { normalizeAppError } from '@/types/error'

const open = defineModel<boolean>('open', { default: false })

const props = defineProps<{
  side: 'bottom' | 'right'
  config: WebDavConfig
}>()

const emit = defineEmits<{
  (e: 'updated', config: WebDavConfig): void
}>()

const appStore = useAppStore()
const artistsStore = useArtistsStore()
const downloadsStore = useDownloadsStore()
const filterStore = useFilterStore()

const draft = ref<WebDavConfig>({ ...props.config })
const showPassword = ref(false)
const remoteStatus = ref<WebDavRemoteStatus | null>(null)
const busy = ref<'test' | 'push' | 'pull' | null>(null)

watch(
  () => props.config,
  (val) => {
    draft.value = { ...val }
  },
  { deep: true },
)

watch(open, (isOpen) => {
  if (isOpen) {
    draft.value = { ...props.config }
    showPassword.value = false
    if (isConfigured.value) {
      void probeRemote(true)
    }
  }
})

const isConfigured = computed(
  () => Boolean(draft.value.url.trim() && draft.value.username.trim() && draft.value.password),
)

function formatSize(bytes?: number): string {
  if (!bytes || bytes <= 0) return ''
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

function showError(err: unknown) {
  const payload = normalizeAppError(err)
  toast.error(payload.message, payload.detail ? { description: payload.detail } : undefined)
}

async function probeRemote(silent = false) {
  if (!isConfigured.value) return
  busy.value = 'test'
  try {
    const saved = await saveWebDavConfig(draft.value)
    draft.value = { ...saved }
    emit('updated', saved)
    if (!saved.includeDownloaded) {
      void downloadsStore.refreshHistory(true)
    }
    const status = await testWebDavConnection(saved)
    remoteStatus.value = status
    if (!silent) {
      toast.success(status.hasSnapshot ? '连接成功，云端已有同步快照' : '连接成功，目录已就绪')
    }
  } catch (err) {
    remoteStatus.value = null
    if (!silent) showError(err)
  } finally {
    busy.value = null
  }
}

async function handlePush() {
  if (!isConfigured.value) {
    toast.error('请先填写完整的 WebDAV 地址、用户名与密码')
    return
  }
  busy.value = 'push'
  try {
    const report = await webdavPushSync(draft.value)
    emit('updated', { ...draft.value })
    const parts = [
      `${report.artistsCount} 位画师`,
      `${report.ignoredCount} 条忽略`,
    ]
    if (report.downloadedCount > 0) {
      parts.push(`${report.downloadedCount} 条已存`)
    }
    if (report.accountsCount > 0) {
      parts.push(`${report.accountsCount} 个账号凭据`)
    }
    toast.success(`已上传到 WebDAV（${parts.join(' · ')}）`)
    await probeRemote(true)
  } catch (err) {
    showError(err)
  } finally {
    busy.value = null
  }
}

async function handlePull() {
  if (!isConfigured.value) {
    toast.error('请先填写完整的 WebDAV 地址、用户名与密码')
    return
  }
  busy.value = 'pull'
  try {
    const report = await webdavPullSync(draft.value)
    emit('updated', { ...draft.value })

    // Refresh local stores immediately so pulled data takes effect right away
    await Promise.all([
      artistsStore.refresh(),
      downloadsStore.refreshHistory(true),
      filterStore.init(),
    ])
    if (report.accountsCount > 0) {
      const statuses = await getAccountStatuses()
      for (const st of statuses) {
        appStore.updateAccountStatus(st)
      }
    }

    const parts = [
      `${report.artistsCount} 位画师`,
      `${report.ignoredCount} 条忽略`,
    ]
    if (report.downloadedCount > 0) {
      parts.push(`${report.downloadedCount} 条已存`)
    }
    if (report.accountsCount > 0) {
      parts.push(`${report.accountsCount} 个账号`)
    }
    toast.success(`已从 WebDAV 合并（${parts.join(' · ')}）`)
  } catch (err) {
    showError(err)
  } finally {
    busy.value = null
  }
}
</script>

<template>
  <Sheet v-model:open="open" title="WebDAV 同步" :side="side">
    <div class="space-y-4">
      <!-- Sync Actions (shown prominently when configured) -->
      <div
        v-if="isConfigured"
        class="space-y-3 rounded-2xl border border-[#DCE4F2] bg-[#F6F8FC] p-3.5"
      >
        <div class="flex items-center justify-between gap-2 text-xs">
          <div class="flex items-center gap-1.5 font-medium text-[#1B1E28]">
            <CheckCircle2 v-if="remoteStatus?.connected" class="h-4 w-4 text-[#1F8A5B]" />
            <span>
              {{
                remoteStatus?.hasSnapshot
                  ? `云端已有快照${remoteStatus.remoteSize ? ` · ${formatSize(remoteStatus.remoteSize)}` : ''}`
                  : remoteStatus?.connected
                    ? '已连接，云端暂无快照'
                    : '多端数据同步'
              }}
            </span>
          </div>
          <Button
            variant="ghost"
            size="icon"
            class="h-7 w-7"
            aria-label="刷新云端状态"
            :disabled="busy !== null"
            @click="probeRemote(false)"
          >
            <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': busy === 'test' }" />
          </Button>
        </div>

        <div class="grid grid-cols-2 gap-2">
          <Button :disabled="busy !== null" @click="handlePush">
            <Loader2 v-if="busy === 'push'" class="h-4 w-4 animate-spin" />
            <CloudUpload v-else class="h-4 w-4" />
            <span>{{ busy === 'push' ? '上传中...' : '上传到云端' }}</span>
          </Button>
          <Button variant="tonal" :disabled="busy !== null" @click="handlePull">
            <Loader2 v-if="busy === 'pull'" class="h-4 w-4 animate-spin" />
            <CloudDownload v-else class="h-4 w-4" />
            <span>{{ busy === 'pull' ? '拉取中...' : '从云端拉取' }}</span>
          </Button>
        </div>

        <p class="text-[11px] text-[#555F73]">
          默认同步画师订阅、筛选规则与忽略记录（不同步原图，已存记录可按需开启）
        </p>
      </div>

      <!-- Server Credentials Form -->
      <div class="space-y-3">
        <div class="space-y-1.5">
          <label class="block text-xs font-medium text-[#555F73]">服务器目录地址</label>
          <Input
            v-model="draft.url"
            type="url"
            placeholder="https://dav.example.com/dav/ArtGlean"
            class="font-mono text-xs"
          />
        </div>

        <div class="space-y-1.5">
          <label class="block text-xs font-medium text-[#555F73]">用户名</label>
          <Input v-model="draft.username" placeholder="WebDAV 账号" class="text-xs" />
        </div>

        <div class="space-y-1.5">
          <label class="block text-xs font-medium text-[#555F73]">密码 / 应用密码</label>
          <div class="relative flex items-center">
            <Input
              v-model="draft.password"
              :type="showPassword ? 'text' : 'password'"
              placeholder="输入密码或应用专用密码"
              class="pr-10 font-mono text-xs"
            />
            <button
              type="button"
              class="absolute right-2.5 flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-[#555F73] hover:bg-[#EEF2FA]"
              :aria-label="showPassword ? '隐藏密码' : '显示密码'"
              @click="showPassword = !showPassword"
            >
              <EyeOff v-if="showPassword" class="h-3.5 w-3.5" />
              <Eye v-else class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <!-- Optional Downloaded Dedup Sync Toggle (OFF by default) -->
        <div class="space-y-1.5 rounded-2xl bg-[#F6F8FC] p-3">
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <span class="text-xs font-medium text-[#1B1E28]">同时同步已存记录</span>
              <Badge v-if="!draft.includeDownloaded" variant="secondary">默认关闭</Badge>
              <Badge v-else variant="default">已开启</Badge>
            </div>
            <Switch v-model="draft.includeDownloaded" />
          </div>
          <p class="text-[11px] leading-relaxed text-[#555F73]">
            仅同步跨设备“已存”去重标记（不同步原图文件）。关闭时各设备独立记录本地已存文件。
          </p>
        </div>

        <!-- Optional Cookie Sync Toggle (OFF by default + explicit risk warning) -->
        <div class="space-y-2 rounded-2xl bg-[#F6F8FC] p-3">
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <span class="text-xs font-medium text-[#1B1E28]">同时同步账号 Cookie</span>
              <Badge v-if="!draft.includeCookies" variant="secondary">默认关闭</Badge>
              <Badge v-else variant="warning">高敏感</Badge>
            </div>
            <Switch v-model="draft.includeCookies" />
          </div>

          <div
            v-if="draft.includeCookies"
            class="flex items-start gap-2 rounded-xl bg-[#FDF5E6] px-3 py-2 text-[11px] leading-relaxed text-[#734A08]"
          >
            <ShieldAlert class="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#B4720C]" />
            <span>
              开启后会将 B 站 / X 登录凭据同步至你的 WebDAV 网盘，存在账号泄露风险，仅建议在信任的私有网盘开启。
            </span>
          </div>
        </div>

        <div class="flex justify-end pt-1">
          <Button
            variant="outline"
            :disabled="busy !== null || !isConfigured"
            @click="probeRemote(false)"
          >
            <Loader2 v-if="busy === 'test'" class="h-3.5 w-3.5 animate-spin" />
            <span>{{ busy === 'test' ? '测试中...' : '测试并保存' }}</span>
          </Button>
        </div>
      </div>
    </div>
  </Sheet>
</template>
