<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { Plus, RotateCcw, X } from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Input from '@/components/ui/Input.vue'
import Sheet from '@/components/ui/Sheet.vue'
import Switch from '@/components/ui/Switch.vue'
import Tabs from '@/components/ui/Tabs.vue'
import { useArtistsStore } from '@/stores/artists'
import { useFeedStore } from '@/stores/feed'
import { useFilterStore } from '@/stores/filter'
import { normalizeAppError } from '@/types/error'
import type { ArtistFilterOverride } from '@/types/filter'

const artistsStore = useArtistsStore()
const feedStore = useFeedStore()
const filterStore = useFilterStore()

const activeTab = ref<'artist' | 'global'>('artist')
const newGlobalKeyword = ref('')
const newArtistExclude = ref('')
const newArtistInclude = ref('')
const isMobile = ref(false)

function updateViewport() {
  isMobile.value = window.innerWidth < 768
}

onMounted(() => {
  updateViewport()
  window.addEventListener('resize', updateViewport)
})
onBeforeUnmount(() => {
  window.removeEventListener('resize', updateViewport)
})

const sheetSide = computed(() => (isMobile.value ? 'bottom' : 'right'))
const currentArtist = computed(() => feedStore.activeArtist)
const currentArtistLabel = computed(() => {
  const a = currentArtist.value
  return a ? a.alias?.trim() || a.displayName : ''
})

watch(
  () => filterStore.sheetOpen,
  (open) => {
    if (open) {
      activeTab.value = currentArtist.value ? 'artist' : 'global'
    }
  },
)

const artistOverride = computed<ArtistFilterOverride>(() => {
  const o = currentArtist.value?.filterOverride
  return {
    disableRuleFilter: o?.disableRuleFilter ?? false,
    overrideSizeRules: o?.overrideSizeRules ?? false,
    filterAspectRatio: o?.filterAspectRatio ?? filterStore.rules.filterAspectRatio,
    maxAspectRatio: o?.maxAspectRatio ?? filterStore.rules.maxAspectRatio,
    filterSmallImage: o?.filterSmallImage ?? filterStore.rules.filterSmallImage,
    minLongEdgePx: o?.minLongEdgePx ?? filterStore.rules.minLongEdgePx,
    ignoreGlobalKeywords: o?.ignoreGlobalKeywords ?? false,
  }
})

const hasArtistCustomRules = computed(() => {
  const a = currentArtist.value
  if (!a) return false
  return (
    a.excludeKeywords.length > 0 ||
    a.includeKeywords.length > 0 ||
    Boolean(a.filterOverride)
  )
})

async function patchGlobalRules(partial: Partial<typeof filterStore.rules>) {
  try {
    await filterStore.updateRules({
      ...filterStore.rules,
      ...partial,
    })
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

async function saveArtistRules(next: {
  excludeKeywords?: string[]
  includeKeywords?: string[]
  overridePatch?: Partial<ArtistFilterOverride>
  clearOverride?: boolean
}) {
  const artist = currentArtist.value
  if (!artist) return
  const excludeKeywords = next.excludeKeywords ?? [...artist.excludeKeywords]
  const includeKeywords = next.includeKeywords ?? [...artist.includeKeywords]
  const mergedOverride: ArtistFilterOverride | null = next.clearOverride
    ? null
    : {
        ...artistOverride.value,
        ...(next.overridePatch ?? {}),
      }

  try {
    await artistsStore.updateFilterRules({
      id: artist.id,
      excludeKeywords,
      includeKeywords,
      filterOverride: mergedOverride,
    })
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

function handleGlobalRatioChange(event: Event) {
  const val = Number((event.target as HTMLInputElement).value)
  if (!Number.isFinite(val)) return
  const clamped = Math.min(20, Math.max(1.2, Math.round(val * 10) / 10))
  void patchGlobalRules({ maxAspectRatio: clamped })
}

function handleGlobalMinEdgeChange(event: Event) {
  const val = Number((event.target as HTMLInputElement).value)
  if (!Number.isFinite(val)) return
  const clamped = Math.min(4000, Math.max(50, Math.round(val)))
  void patchGlobalRules({ minLongEdgePx: clamped })
}

function handleArtistRatioChange(event: Event) {
  const val = Number((event.target as HTMLInputElement).value)
  if (!Number.isFinite(val)) return
  const clamped = Math.min(20, Math.max(1.2, Math.round(val * 10) / 10))
  void saveArtistRules({ overridePatch: { overrideSizeRules: true, maxAspectRatio: clamped } })
}

function handleArtistMinEdgeChange(event: Event) {
  const val = Number((event.target as HTMLInputElement).value)
  if (!Number.isFinite(val)) return
  const clamped = Math.min(4000, Math.max(50, Math.round(val)))
  void saveArtistRules({ overridePatch: { overrideSizeRules: true, minLongEdgePx: clamped } })
}

async function handleAddGlobalKeyword() {
  const kw = newGlobalKeyword.value.trim()
  if (!kw) return
  if (filterStore.rules.globalExcludeKeywords.some((k) => k.toLowerCase() === kw.toLowerCase())) {
    newGlobalKeyword.value = ''
    return
  }
  await patchGlobalRules({
    globalExcludeKeywords: [...filterStore.rules.globalExcludeKeywords, kw],
  })
  newGlobalKeyword.value = ''
}

async function handleRemoveGlobalKeyword(kw: string) {
  await patchGlobalRules({
    globalExcludeKeywords: filterStore.rules.globalExcludeKeywords.filter((k) => k !== kw),
  })
}

async function handleAddArtistKeyword(kind: 'exclude' | 'include') {
  const artist = currentArtist.value
  if (!artist) return
  const draft = kind === 'exclude' ? newArtistExclude : newArtistInclude
  const kw = draft.value.trim()
  if (!kw) return
  const currentList = kind === 'exclude' ? artist.excludeKeywords : artist.includeKeywords
  if (currentList.some((k) => k.toLowerCase() === kw.toLowerCase())) {
    draft.value = ''
    return
  }
  const updatedList = [...currentList, kw]
  draft.value = ''
  if (kind === 'exclude') {
    await saveArtistRules({ excludeKeywords: updatedList })
  } else {
    await saveArtistRules({ includeKeywords: updatedList })
  }
}

async function handleRemoveArtistKeyword(kind: 'exclude' | 'include', kw: string) {
  const artist = currentArtist.value
  if (!artist) return
  if (kind === 'exclude') {
    await saveArtistRules({
      excludeKeywords: artist.excludeKeywords.filter((k) => k !== kw),
    })
  } else {
    await saveArtistRules({
      includeKeywords: artist.includeKeywords.filter((k) => k !== kw),
    })
  }
}

async function handleResetArtistRules() {
  await saveArtistRules({
    excludeKeywords: [],
    includeKeywords: [],
    clearOverride: true,
  })
  toast.info('已恢复跟随全局规则')
}

async function handleResetGlobalDefaults() {
  await patchGlobalRules({
    enabled: true,
    filterAspectRatio: true,
    maxAspectRatio: 3.0,
    filterSmallImage: true,
    minLongEdgePx: 500,
    globalExcludeKeywords: ['抽奖', '转抽', '公告', '通知', '拼团', '晒单'],
  })
  toast.info('已恢复默认规则')
}
</script>

<template>
  <Sheet v-model:open="filterStore.sheetOpen" title="显示与筛选" :side="sheetSide">
    <div class="space-y-4">
      <!-- Quick Display Mode -->
      <div class="space-y-2.5 rounded-2xl bg-[#F6F8FC] p-3.5">
        <div class="flex items-center justify-between">
          <span class="text-sm font-medium text-[#1B1E28]">隐藏已存</span>
          <Switch v-model="feedStore.hideDownloaded" />
        </div>
        <div class="flex items-center justify-between border-t border-[#E4EBF7] pt-2.5">
          <span class="text-sm font-medium text-[#1B1E28]">
            过滤杂图
            <span v-if="feedStore.filteredOutCount > 0" class="text-xs text-[#555F73]">
              ({{ feedStore.filteredOutCount }})
            </span>
          </span>
          <Switch
            :model-value="filterStore.rules.enabled"
            @update:model-value="(v) => patchGlobalRules({ enabled: v })"
          />
        </div>
        <div class="flex items-center justify-between border-t border-[#E4EBF7] pt-2.5">
          <span class="text-sm font-medium text-[#1B1E28]">折叠多图动态</span>
          <Switch v-model="feedStore.collapseMultiImagePosts" />
        </div>
        <div
          v-if="isMobile"
          class="flex items-center justify-between border-t border-[#E4EBF7] pt-2.5"
        >
          <span class="text-sm font-medium text-[#1B1E28]">每行列数</span>
          <div class="inline-flex items-center gap-1 rounded-full bg-white p-0.5 border border-[#DCE4F2]">
            <button
              v-for="cols in ([2, 3] as const)"
              :key="cols"
              type="button"
              class="cursor-pointer rounded-full px-3 py-1 text-xs font-medium transition"
              :class="
                feedStore.mobileColumns === cols
                  ? 'bg-[#DAE6FF] text-[#112D63]'
                  : 'text-[#555F73]'
              "
              @click="feedStore.setMobileColumns(cols)"
            >
              {{ cols }} 列
            </button>
          </div>
        </div>
      </div>

      <!-- Scoped Rule Tabs (Current Artist vs Global) -->
      <Tabs
        v-model="activeTab"
        :tabs="
          currentArtist
            ? [
                { value: 'artist', label: '当前画师' },
                { value: 'global', label: '全局规则' },
              ]
            : [{ value: 'global', label: '全局规则' }]
        "
        list-class="w-full justify-start"
      >
        <!-- Per-Artist Rules Tab -->
        <template v-if="currentArtist" #artist>
          <div class="space-y-3.5">
            <div class="flex items-center justify-between px-1">
              <span class="truncate text-xs font-semibold text-[#1B1E28]">
                {{ currentArtistLabel }}
              </span>
              <Badge v-if="hasArtistCustomRules" variant="default">已自定义</Badge>
              <Badge v-else variant="secondary">跟随全局</Badge>
            </div>

            <!-- Bypass Automatic Rules for This Artist -->
            <div class="flex items-center justify-between rounded-2xl border border-[#DCE4F2] bg-white px-4 py-3">
              <span class="text-xs font-medium text-[#1B1E28]">对该画师跳过自动规则</span>
              <Switch
                :model-value="artistOverride.disableRuleFilter"
                @update:model-value="(v) => saveArtistRules({ overridePatch: { disableRuleFilter: v } })"
              />
            </div>

            <template v-if="!artistOverride.disableRuleFilter">
              <!-- Per-Artist Size & Aspect Ratio Override -->
              <section class="space-y-3 rounded-2xl border border-[#DCE4F2] bg-white p-4">
                <div class="flex items-center justify-between">
                  <span class="text-xs font-semibold text-[#1B1E28]">独立尺寸与比例</span>
                  <Switch
                    :model-value="artistOverride.overrideSizeRules"
                    @update:model-value="
                      (v) =>
                        saveArtistRules({
                          overridePatch: {
                            overrideSizeRules: v,
                            filterAspectRatio: artistOverride.filterAspectRatio,
                            maxAspectRatio: artistOverride.maxAspectRatio,
                            filterSmallImage: artistOverride.filterSmallImage,
                            minLongEdgePx: artistOverride.minLongEdgePx,
                          },
                        })
                    "
                  />
                </div>

                <template v-if="artistOverride.overrideSizeRules">
                  <div class="flex items-center justify-between gap-3 border-t border-[#F0F3FA] pt-3">
                    <div class="flex items-center gap-2">
                      <span class="text-xs font-medium text-[#1B1E28]">过滤细长图</span>
                      <div class="flex items-center gap-1 text-xs text-[#555F73]">
                        <span>比例 &gt;</span>
                        <input
                          type="number"
                          step="0.5"
                          min="1.2"
                          max="20"
                          :value="artistOverride.maxAspectRatio"
                          :disabled="!artistOverride.filterAspectRatio"
                          class="h-8 w-16 rounded-xl border border-[#D6DEEC] bg-[#F6F8FC] px-2 text-center text-xs text-[#1B1E28] outline-none focus:border-[#3B67C7] focus:bg-white disabled:opacity-50"
                          @change="handleArtistRatioChange"
                        />
                      </div>
                    </div>
                    <Switch
                      :model-value="Boolean(artistOverride.filterAspectRatio)"
                      @update:model-value="
                        (v) =>
                          saveArtistRules({
                            overridePatch: { overrideSizeRules: true, filterAspectRatio: v },
                          })
                      "
                    />
                  </div>

                  <div class="flex items-center justify-between gap-3 border-t border-[#F0F3FA] pt-3">
                    <div class="flex items-center gap-2">
                      <span class="text-xs font-medium text-[#1B1E28]">过滤小图</span>
                      <div class="flex items-center gap-1 text-xs text-[#555F73]">
                        <span>长边 &lt;</span>
                        <input
                          type="number"
                          step="50"
                          min="50"
                          max="4000"
                          :value="artistOverride.minLongEdgePx"
                          :disabled="!artistOverride.filterSmallImage"
                          class="h-8 w-20 rounded-xl border border-[#D6DEEC] bg-[#F6F8FC] px-2 text-center text-xs text-[#1B1E28] outline-none focus:border-[#3B67C7] focus:bg-white disabled:opacity-50"
                          @change="handleArtistMinEdgeChange"
                        />
                        <span>px</span>
                      </div>
                    </div>
                    <Switch
                      :model-value="Boolean(artistOverride.filterSmallImage)"
                      @update:model-value="
                        (v) =>
                          saveArtistRules({
                            overridePatch: { overrideSizeRules: true, filterSmallImage: v },
                          })
                      "
                    />
                  </div>
                </template>
              </section>

              <!-- Per-Artist Keywords -->
              <section class="space-y-3 rounded-2xl border border-[#DCE4F2] bg-white p-4">
                <div class="flex items-center justify-between">
                  <span class="text-xs font-semibold text-[#1B1E28]">不使用全局排除词</span>
                  <Switch
                    :model-value="artistOverride.ignoreGlobalKeywords"
                    @update:model-value="
                      (v) => saveArtistRules({ overridePatch: { ignoreGlobalKeywords: v } })
                    "
                  />
                </div>

                <!-- Artist Exclude Words -->
                <div class="space-y-2 border-t border-[#F0F3FA] pt-3">
                  <span class="block text-xs font-semibold text-[#555F73]">专属排除词</span>
                  <form class="flex gap-2" @submit.prevent="handleAddArtistKeyword('exclude')">
                    <Input v-model="newArtistExclude" placeholder="命中即隐藏" class="h-9 text-xs" />
                    <Button type="submit" size="sm" variant="tonal" class="shrink-0">
                      <Plus class="h-3.5 w-3.5" />
                      <span>添加</span>
                    </Button>
                  </form>
                  <div v-if="currentArtist.excludeKeywords.length > 0" class="flex flex-wrap gap-1.5">
                    <Badge
                      v-for="kw in currentArtist.excludeKeywords"
                      :key="kw"
                      variant="secondary"
                      class="pr-1.5"
                    >
                      <span>{{ kw }}</span>
                      <button
                        type="button"
                        class="ml-0.5 flex h-4 w-4 cursor-pointer items-center justify-center rounded-full hover:bg-[#CBD5E6]/70"
                        @click="handleRemoveArtistKeyword('exclude', kw)"
                      >
                        <X class="h-3 w-3" />
                      </button>
                    </Badge>
                  </div>
                </div>

                <!-- Artist Include Whitelist Words -->
                <div class="space-y-2 border-t border-[#F0F3FA] pt-3">
                  <span class="block text-xs font-semibold text-[#555F73]">专属只看词</span>
                  <form class="flex gap-2" @submit.prevent="handleAddArtistKeyword('include')">
                    <Input
                      v-model="newArtistInclude"
                      placeholder="仅看包含这些词的动态，如 #插画"
                      class="h-9 text-xs"
                    />
                    <Button type="submit" size="sm" variant="tonal" class="shrink-0">
                      <Plus class="h-3.5 w-3.5" />
                      <span>添加</span>
                    </Button>
                  </form>
                  <div v-if="currentArtist.includeKeywords.length > 0" class="flex flex-wrap gap-1.5">
                    <Badge
                      v-for="kw in currentArtist.includeKeywords"
                      :key="kw"
                      variant="default"
                      class="pr-1.5"
                    >
                      <span>{{ kw }}</span>
                      <button
                        type="button"
                        class="ml-0.5 flex h-4 w-4 cursor-pointer items-center justify-center rounded-full hover:bg-[#B8CFFA]"
                        @click="handleRemoveArtistKeyword('include', kw)"
                      >
                        <X class="h-3 w-3" />
                      </button>
                    </Badge>
                  </div>
                </div>
              </section>
            </template>

            <div v-if="hasArtistCustomRules" class="flex justify-end">
              <Button variant="ghost" size="sm" @click="handleResetArtistRules">
                <RotateCcw class="h-3.5 w-3.5" />
                <span>恢复跟随全局</span>
              </Button>
            </div>
          </div>
        </template>

        <!-- Global Rules Tab -->
        <template #global>
          <div class="space-y-3.5">
            <!-- Size & Aspect Ratio -->
            <section class="space-y-3 rounded-2xl border border-[#DCE4F2] bg-white p-4">
              <h3 class="text-xs font-semibold text-[#555F73]">尺寸与比例</h3>

              <div class="flex items-center justify-between gap-3">
                <div class="flex items-center gap-2">
                  <span class="text-xs font-medium text-[#1B1E28]">过滤细长图</span>
                  <div class="flex items-center gap-1 text-xs text-[#555F73]">
                    <span>比例 &gt;</span>
                    <input
                      type="number"
                      step="0.5"
                      min="1.2"
                      max="20"
                      :value="filterStore.rules.maxAspectRatio"
                      :disabled="!filterStore.rules.filterAspectRatio"
                      class="h-8 w-16 rounded-xl border border-[#D6DEEC] bg-[#F6F8FC] px-2 text-center text-xs text-[#1B1E28] outline-none focus:border-[#3B67C7] focus:bg-white disabled:opacity-50"
                      @change="handleGlobalRatioChange"
                    />
                  </div>
                </div>
                <Switch
                  :model-value="filterStore.rules.filterAspectRatio"
                  @update:model-value="(v) => patchGlobalRules({ filterAspectRatio: v })"
                />
              </div>

              <div class="flex items-center justify-between gap-3 border-t border-[#F0F3FA] pt-3">
                <div class="flex items-center gap-2">
                  <span class="text-xs font-medium text-[#1B1E28]">过滤小图</span>
                  <div class="flex items-center gap-1 text-xs text-[#555F73]">
                    <span>长边 &lt;</span>
                    <input
                      type="number"
                      step="50"
                      min="50"
                      max="4000"
                      :value="filterStore.rules.minLongEdgePx"
                      :disabled="!filterStore.rules.filterSmallImage"
                      class="h-8 w-20 rounded-xl border border-[#D6DEEC] bg-[#F6F8FC] px-2 text-center text-xs text-[#1B1E28] outline-none focus:border-[#3B67C7] focus:bg-white disabled:opacity-50"
                      @change="handleGlobalMinEdgeChange"
                    />
                    <span>px</span>
                  </div>
                </div>
                <Switch
                  :model-value="filterStore.rules.filterSmallImage"
                  @update:model-value="(v) => patchGlobalRules({ filterSmallImage: v })"
                />
              </div>
            </section>

            <!-- Global Exclude Keywords -->
            <section class="space-y-3 rounded-2xl border border-[#DCE4F2] bg-white p-4">
              <h3 class="text-xs font-semibold text-[#555F73]">全局排除词</h3>

              <form class="flex gap-2" @submit.prevent="handleAddGlobalKeyword">
                <Input v-model="newGlobalKeyword" placeholder="输入关键词后添加" class="h-9 text-xs" />
                <Button type="submit" size="sm" variant="tonal" class="shrink-0">
                  <Plus class="h-3.5 w-3.5" />
                  <span>添加</span>
                </Button>
              </form>

              <div
                v-if="filterStore.rules.globalExcludeKeywords.length > 0"
                class="flex flex-wrap gap-1.5"
              >
                <Badge
                  v-for="kw in filterStore.rules.globalExcludeKeywords"
                  :key="kw"
                  variant="secondary"
                  class="pr-1.5"
                >
                  <span>{{ kw }}</span>
                  <button
                    type="button"
                    class="ml-0.5 flex h-4 w-4 cursor-pointer items-center justify-center rounded-full hover:bg-[#CBD5E6]/70"
                    :aria-label="`删除 ${kw}`"
                    @click="handleRemoveGlobalKeyword(kw)"
                  >
                    <X class="h-3 w-3" />
                  </button>
                </Badge>
              </div>
              <p v-else class="text-xs text-[#7B8499]">暂无排除词</p>
            </section>

            <div class="flex justify-end">
              <Button variant="ghost" size="sm" @click="handleResetGlobalDefaults">
                <RotateCcw class="h-3.5 w-3.5" />
                <span>恢复默认</span>
              </Button>
            </div>
          </div>
        </template>
      </Tabs>
    </div>
  </Sheet>
</template>
