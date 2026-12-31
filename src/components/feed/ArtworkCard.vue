<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import { Check, CheckCircle2, Download, Eye, EyeOff, ImageOff, Layers, RefreshCw } from 'lucide-vue-next'
import { useAppStore } from '@/stores/app'
import type { SoftFilterResult } from '@/types/filter'
import type { ArtworkItem } from '@/types/media'

const props = defineProps<{
  item: ArtworkItem
  selected: boolean
  selectionMode: boolean
  downloaded: boolean
  filterResult?: SoftFilterResult
  ignored?: boolean
  collapsedCount?: number
}>()

const emit = defineEmits<{
  (e: 'open'): void
  (e: 'toggle-select'): void
  (e: 'toggle-ignore'): void
  (e: 'quick-save'): void
}>()

const appStore = useAppStore()
const imageLoaded = ref(false)
const imageFailed = ref(false)
const retryNonce = ref(0)

let pressTimer: ReturnType<typeof setTimeout> | null = null
let longPressTriggered = false
let startX = 0
let startY = 0

const aspectRatio = computed(() => {
  if (props.item.width && props.item.height && props.item.height > 0) {
    const ratio = props.item.width / props.item.height
    return String(Math.min(2.2, Math.max(0.45, ratio)))
  }
  return '0.75'
})

const thumbSrc = computed(() => {
  const base = appStore.proxiedImage(props.item.thumbUrl) ?? props.item.thumbUrl
  if (retryNonce.value === 0) return base
  const sep = base.includes('?') ? '&' : '?'
  return `${base}${sep}_r=${retryNonce.value}`
})

function clearPress() {
  if (pressTimer) {
    clearTimeout(pressTimer)
    pressTimer = null
  }
}

function handlePointerDown(e: PointerEvent) {
  if (e.button !== 0 && e.pointerType === 'mouse') return
  longPressTriggered = false
  startX = e.clientX
  startY = e.clientY
  clearPress()
  pressTimer = setTimeout(() => {
    longPressTriggered = true
    if (typeof navigator !== 'undefined' && 'vibrate' in navigator) {
      navigator.vibrate(15)
    }
    emit('toggle-select')
  }, 380)
}

function handlePointerMove(e: PointerEvent) {
  if (!pressTimer) return
  if (Math.hypot(e.clientX - startX, e.clientY - startY) > 10) {
    clearPress()
  }
}

function handleCardClick() {
  if (longPressTriggered) {
    longPressTriggered = false
    return
  }
  if (imageFailed.value && !props.selectionMode) {
    retryLoad()
    return
  }
  if (props.selectionMode) {
    emit('toggle-select')
  } else {
    emit('open')
  }
}

function retryLoad() {
  imageFailed.value = false
  imageLoaded.value = false
  retryNonce.value += 1
}

onBeforeUnmount(clearPress)
</script>

<template>
  <article
    class="group relative overflow-hidden rounded-2xl border bg-white transition-all select-none"
    :class="
      selected
        ? 'border-[#3B67C7] ring-2 ring-[#3B67C7]/35 shadow-sm'
        : 'border-[#DCE4F2] hover:border-[#B6C8EB] shadow-2xs'
    "
    @pointerdown="handlePointerDown"
    @pointermove="handlePointerMove"
    @pointerup="clearPress"
    @pointercancel="clearPress"
    @pointerleave="clearPress"
    @click="handleCardClick"
  >
    <!-- Aspect-ratio locked frame prevents vertical masonry jumps while images decode -->
    <div
      class="relative w-full overflow-hidden bg-[#EEF2FA] cursor-pointer"
      :style="{ aspectRatio }"
    >
      <img
        v-if="!imageFailed"
        :src="thumbSrc"
        :alt="item.caption || item.artistName || item.mediaId"
        loading="lazy"
        decoding="async"
        class="h-full w-full object-cover transition duration-300"
        :class="[
          imageLoaded ? 'opacity-100' : 'opacity-0',
          filterResult?.filtered ? 'opacity-65' : '',
          selected ? 'scale-[0.97]' : 'group-hover:scale-[1.02]',
        ]"
        @load="imageLoaded = true"
        @error="imageFailed = true"
      />

      <div
        v-else
        class="flex h-full w-full flex-col items-center justify-center gap-1.5 p-3 text-center text-[#7B8499]"
      >
        <ImageOff class="h-5 w-5" />
        <span class="text-[11px]">加载失败</span>
        <span class="inline-flex items-center gap-1 rounded-full bg-white/90 px-2 py-0.5 text-[10px] text-[#3B67C7]">
          <RefreshCw class="h-2.5 w-2.5" />
          点击重试
        </span>
      </div>

      <!-- Top-left lightweight status badges -->
      <div class="pointer-events-none absolute left-2 top-2 z-10 flex max-w-[calc(100%-3rem)] flex-col items-start gap-1">
        <div
          v-if="downloaded"
          class="inline-flex items-center gap-1 rounded-full bg-[#E3F3EC]/95 px-2 py-0.5 text-[10px] font-semibold text-[#15573E] shadow-xs backdrop-blur-xs"
        >
          <CheckCircle2 class="h-3 w-3 shrink-0" />
          <span>已存</span>
        </div>
        <div
          v-if="filterResult?.filtered && filterResult.label"
          class="inline-flex max-w-full items-center gap-1 rounded-full bg-[#FDF5E6]/95 px-2 py-0.5 text-[10px] font-semibold text-[#734A08] shadow-xs backdrop-blur-xs"
        >
          <EyeOff class="h-3 w-3 shrink-0" />
          <span class="truncate">{{ filterResult.label }}</span>
        </div>
      </div>

      <!-- Selection Checkbox: only shown in multi-select mode (or desktop hover) so normal browsing stays clean -->
      <button
        v-if="selectionMode || selected"
        type="button"
        aria-label="勾选图片"
        class="absolute right-2 top-2 z-10 flex h-7 w-7 cursor-pointer items-center justify-center rounded-full border transition"
        :class="
          selected
            ? 'border-[#3B67C7] bg-[#3B67C7] text-white shadow-sm'
            : 'border-white/90 bg-black/35 text-white/90 backdrop-blur-xs'
        "
        @click.stop="emit('toggle-select')"
        @pointerdown.stop
      >
        <Check v-if="selected" class="h-4 w-4 stroke-[2.5]" />
        <span v-else class="h-3.5 w-3.5 rounded-full border border-white/85" />
      </button>

      <!-- Desktop Hover Quick Actions (1-click save / select / ignore without cluttering mobile) -->
      <div
        v-if="!selectionMode"
        class="absolute right-2 top-2 z-10 hidden items-center gap-1 opacity-0 transition group-hover:opacity-100 md:flex"
      >
        <button
          type="button"
          :aria-label="downloaded ? '重新存原图' : '存原图'"
          :title="downloaded ? '重新存原图' : '存原图'"
          class="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/92 text-[#112D63] shadow-xs backdrop-blur-xs transition hover:bg-[#DAE6FF]"
          @click.stop="emit('quick-save')"
          @pointerdown.stop
        >
          <Download class="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          aria-label="勾选图片"
          title="多选"
          class="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full border border-white/85 bg-black/35 text-white backdrop-blur-xs transition hover:bg-black/55"
          @click.stop="emit('toggle-select')"
          @pointerdown.stop
        >
          <span class="h-3.5 w-3.5 rounded-full border border-white/90" />
        </button>
      </div>

      <!-- Bottom-left Ignore badge/action (visible when ignored or on desktop hover) -->
      <button
        v-if="ignored || !selectionMode"
        type="button"
        :aria-label="ignored ? '取消忽略' : '忽略此图'"
        :title="ignored ? '取消忽略' : '忽略此图'"
        class="absolute bottom-2 left-2 z-10 h-6 cursor-pointer items-center gap-1 rounded-full px-2 text-[10px] font-medium transition backdrop-blur-xs"
        :class="
          ignored
            ? 'inline-flex bg-white/95 text-[#112D63] shadow-xs'
            : 'hidden bg-black/40 text-white/95 opacity-0 md:inline-flex md:group-hover:opacity-100 hover:bg-black/60'
        "
        @click.stop="emit('toggle-ignore')"
        @pointerdown.stop
      >
        <Eye v-if="ignored" class="h-3 w-3" />
        <EyeOff v-else class="h-3 w-3" />
        <span v-if="ignored">取消忽略</span>
      </button>

      <!-- Bottom-right Multi-image post badge -->
      <div
        v-if="(collapsedCount ?? item.pageTotal) > 1"
        class="pointer-events-none absolute bottom-2 right-2 z-10 inline-flex items-center gap-1 rounded-full bg-[#1B1E28]/65 px-2 py-0.5 text-[10px] font-medium text-white backdrop-blur-xs"
      >
        <Layers class="h-3 w-3" />
        <span>
          {{ collapsedCount ? `1/${collapsedCount}` : `${item.pageIndex + 1}/${item.pageTotal}` }}
        </span>
      </div>
    </div>
  </article>
</template>
