<script setup lang="ts">
import {
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from 'reka-ui'
import { X } from 'lucide-vue-next'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { registerBackHandler } from '@/composables/useAndroidBack'
import { cn } from '@/lib/utils'

const open = defineModel<boolean>('open', { default: false })

let unregisterBack: (() => void) | null = null
watch(
  open,
  (isOpen) => {
    unregisterBack?.()
    unregisterBack = isOpen
      ? registerBackHandler(() => {
          open.value = false
          return true
        })
      : null
  },
  { immediate: true },
)
onBeforeUnmount(() => {
  unregisterBack?.()
})

const props = withDefaults(
  defineProps<{
    title: string
    description?: string
    side?: 'left' | 'right' | 'bottom'
    contentClass?: string
  }>(),
  {
    description: '',
    side: 'right',
    contentClass: '',
  },
)

// Swipe-left-to-close support for left drawer (never conflicts with Android system back edge)
const dragOffsetX = ref(0)
const isDragging = ref(false)
let touchStartX = 0
let touchStartY = 0
let touchStartAt = 0
let dragAxis: 'none' | 'x' | 'y' = 'none'
let touchBlocked = false

function onTouchStart(event: TouchEvent) {
  if (props.side !== 'left' || event.touches.length !== 1) return
  const target = event.target as HTMLElement | null
  touchBlocked = Boolean(target?.closest('[data-horizontal-scroll]'))
  if (touchBlocked) return
  const t = event.touches[0]
  touchStartX = t.clientX
  touchStartY = t.clientY
  touchStartAt = Date.now()
  dragAxis = 'none'
  dragOffsetX.value = 0
  isDragging.value = false
}

function onTouchMove(event: TouchEvent) {
  if (props.side !== 'left' || touchBlocked || event.touches.length !== 1) return
  const t = event.touches[0]
  const dx = t.clientX - touchStartX
  const dy = t.clientY - touchStartY

  if (dragAxis === 'none') {
    if (Math.abs(dx) < 8 && Math.abs(dy) < 8) return
    dragAxis = Math.abs(dx) > Math.abs(dy) * 1.2 && dx < 0 ? 'x' : 'y'
  }
  if (dragAxis !== 'x') return

  isDragging.value = true
  dragOffsetX.value = Math.min(0, dx)
}

function onTouchEnd() {
  if (props.side !== 'left' || !isDragging.value) {
    dragOffsetX.value = 0
    isDragging.value = false
    dragAxis = 'none'
    return
  }
  const elapsed = Date.now() - touchStartAt
  const shouldClose = dragOffsetX.value < -68 || (dragOffsetX.value < -36 && elapsed < 220)
  isDragging.value = false
  dragOffsetX.value = 0
  dragAxis = 'none'
  if (shouldClose) {
    open.value = false
  }
}

watch(open, (isOpen) => {
  if (!isOpen) {
    dragOffsetX.value = 0
    isDragging.value = false
    dragAxis = 'none'
  }
})

const panelClasses = computed(() => {
  if (props.side === 'bottom') {
    return 'sheet-panel-bottom fixed inset-x-0 bottom-0 z-50 flex max-h-[86vh] flex-col rounded-t-3xl border-t border-[#DCE4F2] bg-white px-5 pt-2.5 pb-safe shadow-2xl outline-none'
  }
  if (props.side === 'left') {
    return 'sheet-panel-left fixed inset-y-0 left-0 z-50 flex w-[82vw] max-w-[320px] flex-col border-r border-[#DCE4F2] bg-white px-4 pt-safe pb-safe shadow-2xl outline-none'
  }
  return 'sheet-panel-right fixed inset-y-0 right-0 z-50 flex w-[min(92vw,440px)] flex-col border-l border-[#DCE4F2] bg-white p-5 shadow-2xl outline-none'
})

const dragStyle = computed(() => {
  if (props.side !== 'left') return undefined
  if (isDragging.value && dragOffsetX.value < 0) {
    return {
      transform: `translateX(${dragOffsetX.value}px)`,
      transition: 'none',
    }
  }
  return {
    transition: 'transform 180ms cubic-bezier(0.22, 1, 0.36, 1)',
  }
})
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay
        class="fixed inset-0 z-50 bg-[#1B1E28]/35 backdrop-blur-[2px] transition-opacity"
      />
      <DialogContent
        :class="cn(panelClasses, contentClass)"
        :style="dragStyle"
        @touchstart.passive="onTouchStart"
        @touchmove.passive="onTouchMove"
        @touchend="onTouchEnd"
        @touchcancel="onTouchEnd"
      >
        <!-- Bottom Sheet Minimal Drag Handle -->
        <div
          v-if="side === 'bottom'"
          class="mx-auto mb-2.5 h-1 w-9 shrink-0 rounded-full bg-[#555F73]/25"
          aria-hidden="true"
        />

        <!-- Fixed Header -->
        <div class="flex shrink-0 items-center justify-between gap-2 border-b border-[#EEF2FA] pb-3">
          <div class="min-w-0">
            <DialogTitle class="truncate text-base font-semibold text-[#1B1E28]">
              {{ title }}
            </DialogTitle>
            <DialogDescription v-if="description" class="mt-0.5 text-xs text-[#555F73]">
              {{ description }}
            </DialogDescription>
          </div>
          <div class="flex shrink-0 items-center gap-1">
            <slot name="header-actions" />
            <DialogClose
              class="flex h-8 w-8 shrink-0 cursor-pointer items-center justify-center rounded-full text-[#555F73] transition hover:bg-[#EEF2FA] hover:text-[#1B1E28]"
              aria-label="关闭抽屉"
            >
              <X class="h-4 w-4" />
            </DialogClose>
          </div>
        </div>

        <!-- Independent Scrollable Body with Natural Top Breathing Room -->
        <div class="flex min-h-0 flex-1 flex-col overflow-y-auto pt-3.5 pb-1">
          <slot />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
