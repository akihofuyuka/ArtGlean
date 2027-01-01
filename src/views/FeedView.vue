<script setup lang="ts">
import { MasonryInfiniteGrid } from '@egjs/vue3-infinitegrid'
import {
  computed,
  nextTick,
  onActivated,
  onBeforeUnmount,
  onDeactivated,
  onMounted,
  ref,
  watch,
} from 'vue'
import {
  AlertCircle,
  ArrowUp,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  Download,
  EyeOff,
  Images,
  Layers,
  ListChecks,
  Loader2,
  PanelLeftClose,
  PanelLeftOpen,
  PauseCircle,
  Plus,
  RefreshCw,
  SlidersHorizontal,
  Users,
  X,
} from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import ArtistPickerPanel from '@/components/feed/ArtistPickerPanel.vue'
import ArtworkCard from '@/components/feed/ArtworkCard.vue'
import FilterRulesSheet from '@/components/feed/FilterRulesSheet.vue'
import AvatarImage from '@/components/ui/AvatarImage.vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Sheet from '@/components/ui/Sheet.vue'
import Switch from '@/components/ui/Switch.vue'
import { usePhotoSwipeLightbox } from '@/composables/usePhotoSwipeLightbox'
import { useArtistsStore } from '@/stores/artists'
import { useDownloadsStore } from '@/stores/downloads'
import { useFeedStore } from '@/stores/feed'
import { useFilterStore } from '@/stores/filter'
import type { ArtistRecord } from '@/types/artist'
import { normalizeAppError } from '@/types/error'
import type { ArtworkItem } from '@/types/media'

const emit = defineEmits<{
  (e: 'go-artists'): void
  (e: 'go-settings'): void
}>()

const artistsStore = useArtistsStore()
const feedStore = useFeedStore()
const downloadsStore = useDownloadsStore()
const filterStore = useFilterStore()
const { openLightbox } = usePhotoSwipeLightbox()

const headerRef = ref<HTMLElement | null>(null)
const headerHeight = ref(52)
const mainTopPadding = ref(typeof window !== 'undefined' && window.innerWidth >= 768 ? 16 : 12)
const gridWrapRef = ref<HTMLElement | null>(null)
const gridRef = ref<InstanceType<typeof MasonryInfiniteGrid> | null>(null)
const sentinelRef = ref<HTMLElement | null>(null)
const downloadingBatch = ref(false)
const sidebarCollapsed = ref(false)
const mobilePickerOpen = ref(false)
const headerHidden = ref(false)
const showBackToTop = ref(false)
const errorDetailExpanded = ref(false)
const GRID_GAP = 10

function computeColumns(containerWidth: number): number {
  if (containerWidth <= 0) return feedStore.mobileColumns
  if (containerWidth < 600) return feedStore.mobileColumns
  const ideal = Math.floor((containerWidth + GRID_GAP) / (230 + GRID_GAP))
  return Math.max(2, Math.min(5, ideal))
}

function estimateInitialColumns(): number {
  if (typeof window === 'undefined') return feedStore.mobileColumns
  if (window.innerWidth < 640) return feedStore.mobileColumns
  const railWidth = window.innerWidth >= 768 ? 72 + 32 : 24
  const artistSidebar = window.innerWidth >= 1024 && !sidebarCollapsed.value ? 220 : 0
  return computeColumns(Math.max(320, window.innerWidth - railWidth - artistSidebar))
}

const columnCount = ref(estimateInitialColumns())
const savedScrollY = ref(0)
let lastScrollY = 0

let sentinelObserver: IntersectionObserver | null = null
let gridResizeObserver: ResizeObserver | null = null
let headerResizeObserver: ResizeObserver | null = null
let scrollCheckRaf: number | null = null
let autoChainCount = 0
let isViewActive = true
const PRELOAD_THRESHOLD_PX = 900
const MAX_AUTO_CHAIN_WITHOUT_SCROLL = 2

const currentArtistName = computed(() => {
  const a = feedStore.activeArtist
  if (!a) return ''
  return a.alias?.trim() || a.displayName
})

const hasActiveFilterHints = computed(
  () =>
    feedStore.hideDownloaded ||
    feedStore.collapseMultiImagePosts ||
    (filterStore.rules.enabled && feedStore.filteredOutCount > 0),
)

const gridLayoutKey = computed(() => {
  const artist = feedStore.activeArtist
  const artistRulesSig = artist
    ? `${artist.excludeKeywords.join(',')}|${artist.includeKeywords.join(',')}|${JSON.stringify(artist.filterOverride ?? null)}`
    : ''
  return [
    feedStore.feedSessionKey,
    feedStore.hideDownloaded ? 'u' : 'a',
    feedStore.collapseMultiImagePosts ? 'c1' : 'c0',
    filterStore.rules.enabled ? 'f1' : 'f0',
    filterStore.rulesVersion,
    feedStore.mobileColumns,
    artistRulesSig,
  ].join(':')
})

const filterEnabledModel = computed({
  get: () => filterStore.rules.enabled,
  set: (val: boolean) => {
    void filterStore.setEnabled(val).catch((err) => {
      toast.error(normalizeAppError(err).message)
    })
  },
})

const itemWidthStyle = computed(() => {
  const cols = columnCount.value
  return `calc((100% - ${(cols - 1) * GRID_GAP}px) / ${cols})`
})

function updateGridColumns() {
  const width = gridWrapRef.value?.clientWidth
  if (!width) return
  const nextCols = computeColumns(width)
  if (nextCols !== columnCount.value) {
    columnCount.value = nextCols
    void nextTick(() => {
      gridRef.value?.renderItems({ useResize: true })
    })
  }
}

function canAutoLoad(): boolean {
  return Boolean(
    isViewActive &&
      feedStore.activeArtist &&
      feedStore.hasMore &&
      !feedStore.loading &&
      !feedStore.pausedByCircuitBreaker &&
      !feedStore.error,
  )
}

function isSentinelNearViewport(): boolean {
  const el = sentinelRef.value
  if (!el || typeof window === 'undefined') return false
  const rect = el.getBoundingClientRect()
  // Ignore when detached/hidden inside KeepAlive (rect all zeros)
  if (rect.width === 0 && rect.height === 0 && rect.top === 0) return false
  return rect.bottom >= 0 && rect.top <= window.innerHeight + PRELOAD_THRESHOLD_PX
}

function maybeTriggerAutoLoad(fromUserScroll: boolean) {
  if (!canAutoLoad()) return
  if (!isSentinelNearViewport()) return
  if (!fromUserScroll) {
    if (autoChainCount >= MAX_AUTO_CHAIN_WITHOUT_SCROLL) return
    autoChainCount += 1
  } else {
    autoChainCount = 0
  }
  void feedStore.loadNextPage()
}

function scheduleScrollAutoLoadCheck() {
  if (scrollCheckRaf !== null) return
  scrollCheckRaf = window.requestAnimationFrame(() => {
    scrollCheckRaf = null
    maybeTriggerAutoLoad(true)
  })
}

function handleWindowScroll() {
  if (!isViewActive) return
  const y = window.scrollY
  showBackToTop.value = y > 700
  autoChainCount = 0

  if (window.innerWidth < 768 && !feedStore.selectionMode) {
    const delta = y - lastScrollY
    if (y <= 48) {
      headerHidden.value = false
    } else if (delta > 12 && y > 80) {
      headerHidden.value = true
    } else if (delta < -10) {
      headerHidden.value = false
    }
  } else {
    headerHidden.value = false
  }
  lastScrollY = y
  scheduleScrollAutoLoadCheck()
}

function scrollToTop() {
  window.scrollTo({ top: 0, behavior: 'smooth' })
  headerHidden.value = false
}

async function selectArtist(artist: ArtistRecord) {
  mobilePickerOpen.value = false
  headerHidden.value = false
  window.scrollTo({ top: 0, behavior: 'auto' })
  await feedStore.openArtistFeed(artist)
}

async function handleRefreshFeed() {
  if (!feedStore.activeArtist) return
  headerHidden.value = false
  window.scrollTo({ top: 0, behavior: 'auto' })
  await feedStore.openArtistFeed(feedStore.activeArtist)
}

function getCollapsedPostCount(item: ArtworkItem): number | undefined {
  if (!feedStore.collapseMultiImagePosts) return undefined
  const group = feedStore.postVisibleItems(item.platform, item.postId)
  return group.length > 1 ? group.length : undefined
}

function handleOpenLightbox(item: ArtworkItem, displayIndex: number) {
  if (feedStore.collapseMultiImagePosts) {
    const postItems = feedStore.postVisibleItems(item.platform, item.postId)
    if (postItems.length > 1) {
      openLightbox(postItems, 0, { artistDisplayName: currentArtistName.value })
      return
    }
  }

  openLightbox(feedStore.displayItems, displayIndex, {
    artistDisplayName: currentArtistName.value,
    onNearEnd: async () => {
      if (!feedStore.hasMore || feedStore.loading || feedStore.pausedByCircuitBreaker) {
        return []
      }
      await feedStore.loadNextPage()
      return feedStore.displayItems
    },
  })
}

async function handleQuickSave(item: ArtworkItem) {
  const already = downloadsStore.isDownloaded(item.platform, item.mediaId)
  try {
    await downloadsStore.enqueueArtworks([item], currentArtistName.value, already)
    toast.success(already ? '已加入重新下载' : '已加入下载')
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

async function handleDownloadSelected() {
  const selected = feedStore.selectedArtworks
  if (selected.length === 0) return
  downloadingBatch.value = true
  try {
    await downloadsStore.enqueueArtworks(selected, currentArtistName.value, false)
    toast.success(`已将 ${selected.length} 张原图加入下载`)
    feedStore.clearSelection()
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    downloadingBatch.value = false
  }
}

async function handleIgnoreSelected() {
  const selected = feedStore.selectedArtworks
  if (selected.length === 0) return
  try {
    await filterStore.ignoreMany(
      selected.map((item) => ({
        platform: item.platform,
        mediaId: item.mediaId,
        artistId: item.artistId,
      })),
    )
    toast.info(`已忽略 ${selected.length} 张图片`)
    feedStore.clearSelection()
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

async function handleToggleCardIgnore(item: ArtworkItem) {
  const already = filterStore.isIgnored(item.platform, item.mediaId)
  try {
    if (already) {
      await filterStore.unignoreOne(item.platform, item.mediaId)
      toast.info('已取消忽略')
    } else {
      await filterStore.ignoreOne(item.platform, item.mediaId, item.artistId)
      feedStore.selectedIds.delete(item.mediaId)
      toast.info('已忽略此图')
    }
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

function toggleSidebar() {
  sidebarCollapsed.value = !sidebarCollapsed.value
  void nextTick(() => {
    updateGridColumns()
    gridRef.value?.renderItems({ useResize: true })
  })
}

function handleManualLoadMore() {
  autoChainCount = 0
  void feedStore.loadNextPage()
}

function setupIntersectionObserver() {
  sentinelObserver?.disconnect()
  if (!sentinelRef.value) return
  sentinelObserver = new IntersectionObserver(
    (entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        maybeTriggerAutoLoad(false)
      } else {
        autoChainCount = 0
      }
    },
    { rootMargin: `${PRELOAD_THRESHOLD_PX}px 0px` },
  )
  sentinelObserver.observe(sentinelRef.value)
}

function setupGridResizeObserver() {
  gridResizeObserver?.disconnect()
  updateGridColumns()
  if (gridWrapRef.value && typeof ResizeObserver !== 'undefined') {
    gridResizeObserver = new ResizeObserver(() => updateGridColumns())
    gridResizeObserver.observe(gridWrapRef.value)
  }
}

function setupHeaderResizeObserver() {
  headerResizeObserver?.disconnect()
  const measure = () => {
    const h = headerRef.value?.offsetHeight
    if (h && h > 0) headerHeight.value = h
    if (typeof window !== 'undefined') {
      mainTopPadding.value = window.innerWidth >= 768 ? 16 : 12
    }
  }
  measure()
  if (headerRef.value && typeof ResizeObserver !== 'undefined') {
    headerResizeObserver = new ResizeObserver(measure)
    headerResizeObserver.observe(headerRef.value)
  }
}

watch(sentinelRef, () => setupIntersectionObserver())
watch(gridWrapRef, () => setupGridResizeObserver())
watch(headerRef, () => setupHeaderResizeObserver())
watch(
  () => feedStore.mobileColumns,
  () => {
    updateGridColumns()
  },
)
watch(
  () => [feedStore.error, feedStore.feedSessionKey],
  () => {
    errorDetailExpanded.value = false
    autoChainCount = 0
  },
)
watch(
  () => feedStore.loading,
  (loading, wasLoading) => {
    if (wasLoading && !loading) {
      void nextTick(() => {
        window.setTimeout(() => maybeTriggerAutoLoad(false), 120)
      })
    }
  },
)
watch(
  () => feedStore.displayItems.length,
  () => {
    void nextTick(() => {
      maybeTriggerAutoLoad(false)
    })
  },
)

onMounted(async () => {
  isViewActive = true
  window.addEventListener('scroll', handleWindowScroll, { passive: true })
  if (!artistsStore.loaded) {
    await artistsStore.refresh()
  }
  if (!feedStore.currentArtist && artistsStore.artists.length > 0) {
    await feedStore.openArtistFeed(artistsStore.artists[0])
  }
  setupGridResizeObserver()
  setupHeaderResizeObserver()
  setupIntersectionObserver()
})

onDeactivated(() => {
  isViewActive = false
  savedScrollY.value = window.scrollY
})

onActivated(async () => {
  isViewActive = true
  await nextTick()
  updateGridColumns()
  setupHeaderResizeObserver()
  if (savedScrollY.value > 0) {
    window.scrollTo({ top: savedScrollY.value, behavior: 'auto' })
  }
})

onBeforeUnmount(() => {
  window.removeEventListener('scroll', handleWindowScroll)
  if (scrollCheckRaf !== null) {
    window.cancelAnimationFrame(scrollCheckRaf)
    scrollCheckRaf = null
  }
  sentinelObserver?.disconnect()
  gridResizeObserver?.disconnect()
  headerResizeObserver?.disconnect()
})
</script>

<template>
  <div class="flex items-start gap-3">
    <!-- Desktop Collapsible Artist Sidebar (lg+, compact 208px) -->
    <aside
      v-if="!sidebarCollapsed && artistsStore.artists.length > 0"
      class="sticky top-4 hidden h-[calc(100vh-2rem)] w-52 shrink-0 flex-col rounded-2xl border border-[#DCE4F2] bg-white p-2.5 shadow-2xs lg:flex"
    >
      <div class="mb-2 flex items-center justify-between px-1">
        <span class="text-xs font-semibold text-[#1B1E28]">
          画师 ({{ artistsStore.artists.length }})
        </span>
        <Button
          variant="ghost"
          size="icon"
          class="h-7 w-7"
          aria-label="折叠画师栏"
          @click="toggleSidebar"
        >
          <PanelLeftClose class="h-3.5 w-3.5" />
        </Button>
      </div>
      <ArtistPickerPanel
        :active-artist-id="feedStore.activeArtist?.id"
        @select="selectArtist"
        @manage="emit('go-artists')"
      />
    </aside>

    <!-- Right / Main Feed Area -->
    <div class="min-w-0 flex-1 space-y-2.5">
      <!-- Single-Row Scroll-Aware Header: fixed flush to y=0 on mobile/tablet so cards never peek above it -->
      <header
        ref="headerRef"
        class="fixed inset-x-0 top-0 z-20 border-b border-[#DCE4F2]/80 bg-[#F6F8FC]/95 px-3 py-2 backdrop-blur-md transition-[transform,opacity] duration-200 md:left-[72px] md:px-4 lg:sticky lg:inset-x-auto lg:left-auto lg:top-0 lg:z-10 lg:rounded-2xl lg:border lg:bg-white/95 lg:px-3 lg:transition-none"
        :class="headerHidden ? '-translate-y-full opacity-0 pointer-events-none' : 'translate-y-0 opacity-100'"
      >
        <div class="flex items-center justify-between gap-2">
          <!-- Left: Sidebar Toggle (desktop when collapsed) + Current Artist Switcher Pill -->
          <div class="flex min-w-0 items-center gap-2">
            <Button
              v-if="sidebarCollapsed && artistsStore.artists.length > 0"
              variant="outline"
              size="icon"
              class="hidden h-8 w-8 lg:inline-flex"
              aria-label="展开画师栏"
              @click="toggleSidebar"
            >
              <PanelLeftOpen class="h-4 w-4" />
            </Button>

            <!-- Mobile / Collapsed-desktop Current Artist Switcher -->
            <button
              v-if="artistsStore.artists.length > 0"
              type="button"
              class="inline-flex min-w-0 max-w-[210px] cursor-pointer items-center gap-2 rounded-full border border-[#DCE4F2] bg-white py-1 pl-1.5 pr-2.5 text-xs font-medium text-[#1B1E28] shadow-2xs transition hover:bg-[#EEF2FA] sm:max-w-[260px]"
              :class="{ 'lg:hidden': !sidebarCollapsed }"
              @click="mobilePickerOpen = true"
            >
              <span
                class="flex h-6 w-6 shrink-0 items-center justify-center overflow-hidden rounded-full bg-[#EEF2FA] text-[#3B67C7]"
              >
                <AvatarImage
                  :src="feedStore.activeArtist?.avatarUrl"
                  :alt="currentArtistName"
                  icon-class="h-3.5 w-3.5"
                />
              </span>
              <span class="truncate">{{ currentArtistName || '选择画师' }}</span>
              <ChevronDown class="h-3.5 w-3.5 shrink-0 text-[#555F73]" />
            </button>

            <!-- Desktop Expanded Sidebar Current Artist Title -->
            <div
              v-if="feedStore.activeArtist && !sidebarCollapsed"
              class="hidden min-w-0 max-w-[220px] items-center gap-1.5 lg:flex"
            >
              <span class="truncate text-sm font-semibold text-[#1B1E28]">
                {{ currentArtistName }}
              </span>
              <Badge variant="secondary" class="shrink-0">
                {{ feedStore.activeArtist.platform === 'bilibili' ? 'B 站' : 'X' }}
              </Badge>
            </div>
          </div>

          <!-- Right: Compact Controls (mobile: Filter + Refresh only; desktop: inline switches) -->
          <div class="flex shrink-0 items-center gap-1.5">
            <!-- Desktop inline switches -->
            <label
              v-if="feedStore.activeArtist"
              class="hidden cursor-pointer items-center gap-1.5 rounded-full border border-[#DCE4F2] bg-white px-2.5 py-1 text-xs text-[#555F73] md:inline-flex"
            >
              <span>隐藏已存</span>
              <Switch v-model="feedStore.hideDownloaded" />
            </label>

            <label
              v-if="feedStore.activeArtist"
              class="hidden cursor-pointer items-center gap-1.5 rounded-full border border-[#DCE4F2] bg-white px-2.5 py-1 text-xs text-[#555F73] md:inline-flex"
            >
              <span>过滤杂图 ({{ feedStore.filteredOutCount }})</span>
              <Switch v-model="filterEnabledModel" />
            </label>

            <Button
              v-if="feedStore.activeArtist"
              :variant="feedStore.collapseMultiImagePosts ? 'tonal' : 'outline'"
              size="sm"
              class="hidden h-8 md:inline-flex"
              @click="feedStore.collapseMultiImagePosts = !feedStore.collapseMultiImagePosts"
            >
              <Layers class="h-3.5 w-3.5" />
              <span>折叠多图</span>
            </Button>

            <!-- Unified Filter & Display Sheet Trigger -->
            <Button
              v-if="feedStore.activeArtist"
              :variant="hasActiveFilterHints ? 'tonal' : 'outline'"
              size="sm"
              class="relative h-8 px-2.5"
              aria-label="显示与筛选"
              @click="filterStore.sheetOpen = true"
            >
              <SlidersHorizontal class="h-3.5 w-3.5" />
              <span class="text-xs md:hidden">筛选</span>
              <span
                v-if="feedStore.filteredOutCount > 0 && filterStore.rules.enabled"
                class="rounded-full bg-[#3B67C7] px-1.5 text-[10px] font-semibold text-white md:hidden"
              >
                {{ feedStore.filteredOutCount }}
              </span>
            </Button>

            <!-- Desktop multi-select toggle (mobile uses intuitive long-press) -->
            <Button
              v-if="feedStore.activeArtist"
              :variant="feedStore.selectionMode ? 'tonal' : 'outline'"
              size="sm"
              class="hidden h-8 md:inline-flex"
              @click="
                feedStore.selectionMode
                  ? feedStore.clearSelection()
                  : (feedStore.selectionMode = true)
              "
            >
              <CheckSquare class="h-3.5 w-3.5" />
              <span>{{ feedStore.selectionMode ? '退出' : '多选' }}</span>
            </Button>

            <Button
              v-if="feedStore.activeArtist"
              variant="outline"
              size="icon"
              class="h-8 w-8"
              aria-label="刷新"
              @click="handleRefreshFeed"
            >
              <RefreshCw class="h-3.5 w-3.5" :class="{ 'animate-spin': feedStore.loading }" />
            </Button>
          </div>
        </div>
      </header>

      <!-- Spacer matching the real measured fixed mobile/tablet header height (pt-3=12px, md:pt-4=16px) -->
      <div
        class="!mt-0 lg:hidden"
        :style="{ height: `${Math.max(0, headerHeight - mainTopPadding)}px` }"
        aria-hidden="true"
      />

      <!-- No Artist Selected Empty State -->
      <section
        v-if="!feedStore.activeArtist"
        class="flex flex-col items-center justify-center rounded-3xl border border-dashed border-[#CBD5E6] bg-white/75 px-6 py-14 text-center"
      >
        <div
          class="flex h-12 w-12 items-center justify-center rounded-2xl bg-[#DAE6FF] text-[#2850A7]"
        >
          <Images class="h-5 w-5" />
        </div>
        <p class="mt-3 text-sm font-medium text-[#1B1E28]">还没有添加画师</p>
        <Button size="sm" class="mt-3.5" @click="emit('go-artists')">
          <Users class="h-4 w-4" />
          <span>添加画师</span>
        </Button>
      </section>

      <!-- Active Artist Feed Workspace -->
      <template v-else>
        <!-- Compact Collapsible Error Banner -->
        <div
          v-if="feedStore.error"
          class="space-y-2 rounded-2xl border border-[#F2C9C7] bg-[#FCECEB] px-3.5 py-2.5 text-xs text-[#7D2622]"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex min-w-0 flex-1 items-center gap-2">
              <AlertCircle class="h-4 w-4 shrink-0" />
              <p class="min-w-0 flex-1 font-medium leading-snug">
                {{ feedStore.error.message }}
              </p>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <button
                v-if="feedStore.error.detail"
                type="button"
                class="inline-flex h-7 cursor-pointer items-center gap-0.5 rounded-full px-2 text-[11px] font-medium text-[#7D2622]/85 transition hover:bg-[#7D2622]/10"
                @click="errorDetailExpanded = !errorDetailExpanded"
              >
                <span>{{ errorDetailExpanded ? '收起' : '详情' }}</span>
                <ChevronUp v-if="errorDetailExpanded" class="h-3.5 w-3.5" />
                <ChevronDown v-else class="h-3.5 w-3.5" />
              </button>
              <Button variant="outline" size="sm" class="h-7 px-2.5 text-xs" @click="emit('go-settings')">
                去设置
              </Button>
              <Button size="sm" class="h-7 px-2.5 text-xs" @click="feedStore.loadNextPage(true)">
                重试
              </Button>
            </div>
          </div>

          <p
            v-if="feedStore.error.detail && errorDetailExpanded"
            class="max-h-24 overflow-y-auto break-all rounded-xl bg-white/65 px-2.5 py-1.5 font-mono text-[11px] leading-relaxed text-[#7D2622]/90"
          >
            {{ feedStore.error.detail }}
          </p>
        </div>

        <!-- Incremental Masonry Grid -->
        <div ref="gridWrapRef" class="relative w-full">
          <MasonryInfiniteGrid
            v-if="feedStore.displayItems.length > 0"
            ref="gridRef"
            :key="gridLayoutKey"
            class="relative w-full"
            :gap="GRID_GAP"
            align="stretch"
            :column="columnCount"
            :column-size-ratio="true"
            :use-resize-observer="true"
            :observe-children="true"
            :use-recycle="false"
            @render-complete="maybeTriggerAutoLoad(false)"
          >
            <div
              v-for="(item, index) in feedStore.displayItems"
              :key="item.mediaId"
              :data-grid-groupkey="item.batchKey"
              :style="{ width: itemWidthStyle }"
            >
              <ArtworkCard
                :item="item"
                :selected="feedStore.selectedIds.has(item.mediaId)"
                :selection-mode="feedStore.selectionMode"
                :downloaded="downloadsStore.isDownloaded(item.platform, item.mediaId)"
                :filter-result="feedStore.filterEvaluationMap.get(item.mediaId)"
                :ignored="filterStore.isIgnored(item.platform, item.mediaId)"
                :collapsed-count="getCollapsedPostCount(item)"
                @open="handleOpenLightbox(item, index)"
                @toggle-select="feedStore.toggleSelect(item.mediaId)"
                @toggle-ignore="handleToggleCardIgnore(item)"
                @quick-save="handleQuickSave(item)"
              />
            </div>
          </MasonryInfiniteGrid>

          <!-- Empty Feed State after load -->
          <div
            v-else-if="!feedStore.loading && !feedStore.error && !feedStore.pausedByCircuitBreaker"
            class="rounded-3xl border border-[#DCE4F2] bg-white px-6 py-10 text-center text-xs text-[#555F73]"
          >
            {{
              feedStore.items.length > 0 && (filterStore.rules.enabled || feedStore.hideDownloaded)
                ? '当前页作品已全部被筛选或隐藏'
                : '暂无图片作品'
            }}
          </div>
        </div>

        <!-- Circuit Breaker Pause Banner -->
        <div
          v-if="feedStore.pausedByCircuitBreaker"
          class="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#F0D7A7] bg-[#FDF5E6] px-4 py-3 text-xs text-[#734A08]"
        >
          <div class="flex items-center gap-2">
            <PauseCircle class="h-4 w-4 shrink-0 text-[#B4720C]" />
            <span>已连续跳过多页无图，点击继续</span>
          </div>
          <Button size="sm" :disabled="feedStore.loading" @click="feedStore.loadNextPage()">
            继续加载
          </Button>
        </div>

        <!-- Loading Indicator & Pagination Sentinel -->
        <div ref="sentinelRef" class="flex flex-col items-center justify-center py-5">
          <div
            v-if="feedStore.loading"
            class="inline-flex items-center gap-2 rounded-full border border-[#DCE4F2] bg-white px-4 py-1.5 text-xs text-[#555F73] shadow-2xs"
          >
            <Loader2 class="h-3.5 w-3.5 animate-spin text-[#3B67C7]" />
            <span>加载中...</span>
          </div>

          <Button
            v-else-if="feedStore.hasMore && !feedStore.pausedByCircuitBreaker"
            variant="tonal"
            size="sm"
            @click="handleManualLoadMore"
          >
            加载更多
          </Button>

          <span
            v-else-if="!feedStore.hasMore && feedStore.items.length > 0"
            class="text-xs text-[#7B8499]"
          >
            没有更多了
          </span>
        </div>
      </template>
    </div>

    <!-- Floating Back-to-Top Pill -->
    <Transition
      enter-active-class="transition duration-150 ease-out"
      enter-from-class="scale-90 opacity-0"
      enter-to-class="scale-100 opacity-100"
      leave-active-class="transition duration-120 ease-in"
      leave-from-class="scale-100 opacity-100"
      leave-to-class="scale-90 opacity-0"
    >
      <button
        v-if="showBackToTop && !feedStore.selectionMode"
        type="button"
        aria-label="回到顶部"
        class="fixed bottom-16 right-4 z-20 flex h-10 w-10 cursor-pointer items-center justify-center rounded-full border border-[#DCE4F2] bg-white/95 text-[#112D63] shadow-md backdrop-blur-md transition-all duration-150 hover:bg-[#DAE6FF] active:scale-95 md:bottom-6 md:right-6"
        @click="scrollToTop"
      >
        <ArrowUp class="h-4 w-4" />
      </button>
    </Transition>

    <!-- Multi-Select Action Bar (replaces mobile bottom nav cleanly; floating pill on desktop) -->
    <Transition
      enter-active-class="transition duration-200 ease-out"
      enter-from-class="translate-y-6 opacity-0"
      enter-to-class="translate-y-0 opacity-100"
      leave-active-class="transition duration-150 ease-in"
      leave-from-class="translate-y-0 opacity-100"
      leave-to-class="translate-y-6 opacity-0"
    >
      <div
        v-if="feedStore.selectionMode"
        class="safe-bottom fixed inset-x-0 bottom-0 z-30 flex items-center justify-between gap-2 border-t border-[#C9DBFF] bg-white/98 px-3.5 pt-2.5 shadow-2xl backdrop-blur-md md:inset-x-auto md:bottom-6 md:left-1/2 md:w-[min(92vw,520px)] md:-translate-x-1/2 md:rounded-full md:border md:py-2"
      >
        <div class="flex items-center gap-1.5">
          <Button
            variant="ghost"
            size="icon"
            class="h-8 w-8"
            aria-label="退出多选"
            @click="feedStore.clearSelection()"
          >
            <X class="h-4 w-4" />
          </Button>
          <Badge variant="default">已选 {{ feedStore.selectedCount }}</Badge>
          <Button variant="ghost" size="sm" class="px-2" @click="feedStore.selectAllUnsaved()">
            <ListChecks class="h-3.5 w-3.5" />
            <span>全选未存</span>
          </Button>
        </div>
        <div class="flex items-center gap-1.5">
          <Button
            variant="ghost"
            size="sm"
            class="px-2"
            :disabled="feedStore.selectedCount === 0"
            @click="handleIgnoreSelected"
          >
            <EyeOff class="h-3.5 w-3.5" />
            <span>忽略</span>
          </Button>
          <Button
            size="sm"
            :disabled="downloadingBatch || feedStore.selectedCount === 0"
            @click="handleDownloadSelected"
          >
            <Download class="h-3.5 w-3.5" />
            <span>{{ downloadingBatch ? '加入中...' : '存原图' }}</span>
          </Button>
        </div>
      </div>
    </Transition>

    <!-- Mobile / Collapsed Artist Switcher Left Drawer -->
    <Sheet v-model:open="mobilePickerOpen" title="切换画师" side="left">
      <template #header-actions>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 px-2 text-xs text-[#3B67C7]"
          @click="
            () => {
              mobilePickerOpen = false
              emit('go-artists')
            }
          "
        >
          <Plus class="h-3.5 w-3.5" />
          <span>管理</span>
        </Button>
      </template>
      <ArtistPickerPanel
        :active-artist-id="feedStore.activeArtist?.id"
        hide-manage-button
        @select="selectArtist"
        @manage="
          () => {
            mobilePickerOpen = false
            emit('go-artists')
          }
        "
      />
    </Sheet>

    <FilterRulesSheet />
  </div>
</template>
