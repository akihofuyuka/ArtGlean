<script setup lang="ts">
import { computed, onActivated, ref } from 'vue'
import {
  AlertCircle,
  Clock,
  Copy,
  FolderOpen,
  Images,
  LayoutGrid,
  List,
  Loader2,
  RefreshCw,
  RotateCcw,
  Trash2,
} from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import { copyTextToClipboard } from '@/composables/useAndroidBack'
import { usePhotoSwipeLightbox } from '@/composables/usePhotoSwipeLightbox'
import { useAppStore } from '@/stores/app'
import { useDownloadsStore } from '@/stores/downloads'
import type { DownloadedMediaRecord, DownloadTaskState } from '@/types/download'
import type { Platform } from '@/types/media'

const appStore = useAppStore()
const downloadsStore = useDownloadsStore()
const { openSavedLightbox } = usePhotoSwipeLightbox()

const platformFilter = ref<'all' | Platform>('all')
const viewMode = ref<'grid' | 'list'>('grid')
const brokenThumbKeys = ref<Set<string>>(new Set())

function thumbKey(item: DownloadedMediaRecord): string {
  return `${item.platform}:${item.mediaId}`
}

function markThumbBroken(item: DownloadedMediaRecord) {
  const next = new Set(brokenThumbKeys.value)
  next.add(thumbKey(item))
  brokenThumbKeys.value = next
}

const filteredHistory = computed(() =>
  downloadsStore.history.filter(
    (item) => platformFilter.value === 'all' || item.platform === platformFilter.value,
  ),
)

function badgeFor(
  state: DownloadTaskState,
): { label: string; variant: 'default' | 'secondary' | 'warning' | 'destructive' } {
  switch (state) {
    case 'queued':
      return { label: '排队中', variant: 'secondary' }
    case 'downloading':
      return { label: '下载中', variant: 'default' }
    case 'retrying':
      return { label: '重试中', variant: 'warning' }
    default:
      return { label: '失败', variant: 'destructive' }
  }
}

function formatTime(ts: number): string {
  return new Date(ts * 1000).toLocaleString('zh-CN', {
    hour12: false,
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
}

function historyThumbUrl(item: DownloadedMediaRecord): string | undefined {
  const local = appStore.savedMediaUrl(item.platform, item.mediaId, true)
  if (local) return local

  // Non-Tauri browser preview fallback only
  const raw = item.originalUrl?.trim()
  if (!raw) return undefined
  if (item.platform === 'bilibili') {
    const base = raw.split('@')[0]
    const suffix = viewMode.value === 'grid' ? '@480w.webp' : '@320w.webp'
    return appStore.proxiedImage(`${base}${suffix}`) ?? `${base}${suffix}`
  }
  try {
    const parsed = new URL(raw)
    parsed.searchParams.set('format', 'webp')
    parsed.searchParams.set('name', 'small')
    const small = parsed.toString()
    return appStore.proxiedImage(small) ?? small
  } catch {
    return appStore.proxiedImage(raw) ?? raw
  }
}

async function handleRetry() {
  const retried = await downloadsStore.retryFailed()
  toast.info(`已重新触发 ${retried.length} 个失败任务`)
}

async function handleClearFailed() {
  await downloadsStore.clearFinished()
  toast.info('已清空失败任务')
}

function isRemoteSyncedPath(path: string): boolean {
  return path.trim().startsWith('synced://')
}

function formatSavedPathDisplay(path: string): string {
  return isRemoteSyncedPath(path) ? '已在其他设备保存' : path
}

async function handleCopyPath(path: string) {
  if (isRemoteSyncedPath(path)) return
  const ok = await copyTextToClipboard(path)
  if (ok) {
    toast.success('已复制路径')
  } else {
    toast.error('复制失败，请手动长按复制')
  }
}

function handleOpenPreview(index: number) {
  openSavedLightbox(filteredHistory.value, index)
}

async function handleRefreshHistory(showFeedback = false) {
  brokenThumbKeys.value = new Set()
  const pruned = await downloadsStore.refreshHistory(true)
  if (showFeedback) {
    if (pruned > 0) {
      toast.info(`已清理 ${pruned} 条本地已删除或失效的记录`)
    } else {
      toast.success('已刷新')
    }
  }
}

async function handleRemoveRecord(item: DownloadedMediaRecord) {
  await downloadsStore.removeHistoryItem(item.platform, item.mediaId)
  toast.info('已移出已存记录')
}

onActivated(() => {
  window.scrollTo({ top: 0, behavior: 'auto' })
  void handleRefreshHistory(false)
})
</script>

<template>
  <div class="min-w-0 max-w-full space-y-4">
    <!-- Compact Header -->
    <header class="flex flex-wrap items-center justify-between gap-2.5">
      <div class="min-w-0">
        <h2 class="text-base font-semibold tracking-tight text-[#1B1E28]">
          已存
          <span v-if="downloadsStore.history.length > 0" class="text-xs font-normal text-[#555F73]">
            ({{ downloadsStore.history.length }})
          </span>
        </h2>
        <p
          v-if="appStore.downloadRootDir"
          class="mt-0.5 flex items-center gap-1.5 truncate text-xs text-[#555F73]"
        >
          <FolderOpen class="h-3.5 w-3.5 shrink-0" />
          <span class="truncate">{{ appStore.downloadRootDir }}</span>
        </p>
      </div>

      <div class="flex items-center gap-1.5">
        <div class="inline-flex items-center rounded-full border border-[#DCE4F2] bg-white p-0.5">
          <button
            type="button"
            aria-label="网格视图"
            class="flex h-7 w-8 cursor-pointer items-center justify-center rounded-full transition-all duration-200 ease-out active:scale-95"
            :class="viewMode === 'grid' ? 'bg-[#DAE6FF] text-[#112D63]' : 'text-[#555F73]'"
            @click="viewMode = 'grid'"
          >
            <LayoutGrid class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            aria-label="列表视图"
            class="flex h-7 w-8 cursor-pointer items-center justify-center rounded-full transition-all duration-200 ease-out active:scale-95"
            :class="viewMode === 'list' ? 'bg-[#DAE6FF] text-[#112D63]' : 'text-[#555F73]'"
            @click="viewMode = 'list'"
          >
            <List class="h-3.5 w-3.5" />
          </button>
        </div>

        <Button
          variant="outline"
          size="icon"
          class="h-8 w-8"
          aria-label="刷新并校对本地文件"
          title="刷新并清理已删除记录"
          @click="handleRefreshHistory(true)"
        >
          <RefreshCw class="h-3.5 w-3.5" />
        </Button>
      </div>
    </header>

    <!-- Active / Failed Downloads Strip (only rendered when tasks exist) -->
    <section
      v-if="downloadsStore.tasks.length > 0"
      class="space-y-2.5 rounded-3xl border border-[#C9DBFF] bg-white p-3.5 shadow-2xs"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 text-xs font-semibold text-[#112D63]">
          <Loader2 v-if="downloadsStore.activeCount > 0" class="h-3.5 w-3.5 animate-spin text-[#3B67C7]" />
          <AlertCircle v-else class="h-3.5 w-3.5 text-[#9A342E]" />
          <span>
            {{
              downloadsStore.activeCount > 0
                ? `正在下载 (${downloadsStore.activeCount})`
                : `下载失败 (${downloadsStore.failedCount})`
            }}
          </span>
        </div>

        <div class="flex items-center gap-1.5">
          <Button
            v-if="downloadsStore.failedCount > 0"
            variant="tonal"
            size="sm"
            class="h-7 px-2.5 text-xs"
            @click="handleRetry"
          >
            <RotateCcw class="h-3 w-3" />
            <span>重试</span>
          </Button>
          <Button
            v-if="downloadsStore.failedCount > 0"
            variant="ghost"
            size="sm"
            class="h-7 px-2.5 text-xs"
            @click="handleClearFailed"
          >
            <Trash2 class="h-3 w-3" />
            <span>清空失败</span>
          </Button>
        </div>
      </div>

      <div class="space-y-2">
        <article
          v-for="task in downloadsStore.tasks"
          :key="task.taskId"
          class="flex items-center gap-3 rounded-2xl bg-[#F6F8FC] p-2.5"
        >
          <img
            :src="appStore.proxiedImage(task.thumbUrl) ?? task.thumbUrl"
            :alt="task.mediaId"
            class="h-11 w-11 shrink-0 rounded-xl bg-[#EEF2FA] object-cover"
            loading="lazy"
          />
          <div class="min-w-0 flex-1">
            <div class="flex items-center justify-between gap-2">
              <span class="truncate text-xs font-semibold text-[#1B1E28]">
                {{ task.artistName }}
              </span>
              <Badge :variant="badgeFor(task.state).variant">
                <Loader2
                  v-if="task.state === 'downloading' || task.state === 'retrying'"
                  class="h-3 w-3 animate-spin"
                />
                <AlertCircle v-else-if="task.state === 'failed'" class="h-3 w-3" />
                <Clock v-else class="h-3 w-3" />
                <span>{{ badgeFor(task.state).label }}</span>
              </Badge>
            </div>
            <p v-if="task.error" class="mt-0.5 truncate text-[11px] text-[#7D2622]">
              {{ task.error }}
            </p>
            <p v-else class="mt-0.5 text-[11px] text-[#667085]">
              {{ task.platform === 'bilibili' ? 'B 站' : 'X' }} · #{{ task.postId }}
            </p>
          </div>
        </article>
      </div>
    </section>

    <!-- Platform Filter Pills -->
    <div
      v-if="downloadsStore.history.length > 0"
      class="inline-flex items-center gap-1 rounded-full bg-[#EEF2FA] p-1"
    >
      <button
        v-for="tab in [
          { id: 'all', label: '全部' },
          { id: 'bilibili', label: 'B 站' },
          { id: 'x', label: 'X' },
        ] as const"
        :key="tab.id"
        type="button"
        class="cursor-pointer rounded-full px-3.5 py-1 text-xs font-medium transition-all duration-200 ease-out active:scale-95"
        :class="
          platformFilter === tab.id
            ? 'bg-white text-[#112D63] shadow-2xs'
            : 'text-[#555F73] hover:text-[#1B1E28]'
        "
        @click="platformFilter = tab.id"
      >
        {{ tab.label }}
      </button>
    </div>

    <!-- Empty Saved State -->
    <div
      v-if="filteredHistory.length === 0"
      class="flex flex-col items-center justify-center rounded-3xl border border-dashed border-[#CBD5E6] bg-white/75 px-6 py-14 text-center"
    >
      <div class="flex h-12 w-12 items-center justify-center rounded-2xl bg-[#EEF2FA] text-[#555F73]">
        <Images class="h-5 w-5" />
      </div>
      <p class="mt-3 text-xs text-[#555F73]">暂无已保存原图</p>
    </div>

    <!-- Gallery Grid View -->
    <section
      v-else-if="viewMode === 'grid'"
      class="grid grid-cols-2 gap-2.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5"
    >
      <article
        v-for="(item, idx) in filteredHistory"
        :key="`${item.platform}:${item.mediaId}`"
        class="group relative aspect-[3/4] cursor-pointer overflow-hidden rounded-2xl border border-[#DCE4F2] bg-[#EEF2FA] shadow-2xs transition hover:border-[#B6C8EB]"
        @click="handleOpenPreview(idx)"
      >
        <img
          v-if="historyThumbUrl(item) && !brokenThumbKeys.has(thumbKey(item))"
          :src="historyThumbUrl(item)"
          :alt="item.mediaId"
          loading="lazy"
          decoding="async"
          class="h-full w-full object-cover transition duration-300 group-hover:scale-[1.02]"
          @error="markThumbBroken(item)"
        />
        <div v-else class="flex h-full w-full items-center justify-center text-[#8A96AB]">
          <Images class="h-6 w-6" />
        </div>

        <span
          class="pointer-events-none absolute left-2 top-2 rounded-full bg-[#1B1E28]/60 px-2 py-0.5 text-[10px] font-medium text-white backdrop-blur-xs"
        >
          {{ item.platform === 'bilibili' ? 'B 站' : 'X' }}
        </span>

        <div class="absolute bottom-2 right-2 flex items-center gap-1">
          <button
            type="button"
            aria-label="移出已存记录"
            title="移出已存记录"
            class="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/92 text-[#7D2622] shadow-xs backdrop-blur-xs transition hover:bg-[#FCE8E6]"
            @click.stop="handleRemoveRecord(item)"
          >
            <Trash2 class="h-3.5 w-3.5" />
          </button>
          <button
            v-if="!isRemoteSyncedPath(item.savedPath)"
            type="button"
            aria-label="复制路径"
            title="复制路径"
            class="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/92 text-[#112D63] shadow-xs backdrop-blur-xs transition hover:bg-[#DAE6FF]"
            @click.stop="handleCopyPath(item.savedPath)"
          >
            <Copy class="h-3.5 w-3.5" />
          </button>
        </div>
      </article>
    </section>

    <!-- Detailed List View -->
    <section v-else class="space-y-2.5">
      <article
        v-for="(item, idx) in filteredHistory"
        :key="`${item.platform}:${item.mediaId}`"
        class="flex items-center gap-3 rounded-2xl border border-[#DCE4F2] bg-white p-3 text-xs shadow-2xs"
      >
        <button
          type="button"
          class="flex h-14 w-14 shrink-0 cursor-pointer items-center justify-center overflow-hidden rounded-xl bg-[#EEF2FA] text-[#8A96AB]"
          @click="handleOpenPreview(idx)"
        >
          <img
            v-if="historyThumbUrl(item) && !brokenThumbKeys.has(thumbKey(item))"
            :src="historyThumbUrl(item)"
            :alt="item.mediaId"
            class="h-full w-full object-cover"
            loading="lazy"
            @error="markThumbBroken(item)"
          />
          <Images v-else class="h-5 w-5" />
        </button>
        <div class="min-w-0 flex-1">
          <div class="flex flex-wrap items-center gap-1.5">
            <Badge :variant="item.platform === 'bilibili' ? 'default' : 'secondary'">
              {{ item.platform === 'bilibili' ? 'B 站' : 'X' }}
            </Badge>
            <span class="truncate font-medium text-[#1B1E28]">{{ item.mediaId }}</span>
            <span class="text-[11px] text-[#667085]">{{ formatTime(item.downloadedAt) }}</span>
          </div>
          <p class="mt-1 select-text break-all font-mono text-[11px] text-[#555F73]">
            {{ formatSavedPathDisplay(item.savedPath) }}
          </p>
        </div>
        <div class="flex shrink-0 items-center gap-1">
          <Button
            variant="outline"
            size="icon"
            class="h-8 w-8 text-[#7D2622] hover:bg-[#FCE8E6]"
            aria-label="移出已存记录"
            title="移出已存记录"
            @click="handleRemoveRecord(item)"
          >
            <Trash2 class="h-3.5 w-3.5" />
          </Button>
          <Button
            v-if="!isRemoteSyncedPath(item.savedPath)"
            variant="outline"
            size="icon"
            class="h-8 w-8"
            aria-label="复制路径"
            title="复制路径"
            @click="handleCopyPath(item.savedPath)"
          >
            <Copy class="h-3.5 w-3.5" />
          </Button>
        </div>
      </article>
    </section>
  </div>
</template>
