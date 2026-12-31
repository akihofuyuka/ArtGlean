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
import { computed, onBeforeUnmount, watch } from 'vue'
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
    side?: 'right' | 'bottom'
    contentClass?: string
  }>(),
  {
    description: '',
    side: 'right',
    contentClass: '',
  },
)

const panelClasses = computed(() =>
  props.side === 'bottom'
    ? 'fixed inset-x-0 bottom-0 z-50 max-h-[84vh] rounded-t-3xl border-t border-[#DCE4F2] bg-white p-5 shadow-2xl outline-none flex flex-col safe-bottom'
    : 'fixed inset-y-0 right-0 z-50 w-[min(92vw,440px)] border-l border-[#DCE4F2] bg-white p-5 shadow-2xl outline-none flex flex-col',
)
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay
        class="fixed inset-0 z-50 bg-[#1B1E28]/35 backdrop-blur-[2px] transition-opacity"
      />
      <DialogContent :class="cn(panelClasses, contentClass)">
        <div class="flex items-start justify-between gap-3 pb-3 border-b border-[#EEF2FA]">
          <div>
            <DialogTitle class="text-base font-semibold text-[#1B1E28]">
              {{ title }}
            </DialogTitle>
            <DialogDescription v-if="description" class="mt-0.5 text-xs text-[#555F73]">
              {{ description }}
            </DialogDescription>
          </div>
          <DialogClose
            class="flex h-8 w-8 shrink-0 cursor-pointer items-center justify-center rounded-full text-[#555F73] transition hover:bg-[#EEF2FA] hover:text-[#1B1E28]"
            aria-label="关闭抽屉"
          >
            <X class="h-4 w-4" />
          </DialogClose>
        </div>
        <div class="mt-3 min-h-0 flex-1 overflow-y-auto">
          <slot />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
