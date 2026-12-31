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
import { onBeforeUnmount, watch } from 'vue'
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

withDefaults(
  defineProps<{
    title: string
    description?: string
    contentClass?: string
  }>(),
  {
    description: '',
    contentClass: '',
  },
)
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay
        class="fixed inset-0 z-50 bg-[#1B1E28]/35 backdrop-blur-[2px] transition-opacity"
      />
      <DialogContent
        :class="
          cn(
            'fixed left-1/2 top-1/2 z-50 w-[min(92vw,520px)] max-h-[88vh] -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-3xl border border-[#DCE4F2] bg-white p-6 shadow-xl outline-none',
            contentClass,
          )
        "
      >
        <div class="flex items-start justify-between gap-3">
          <div>
            <DialogTitle class="text-base font-semibold text-[#1B1E28]">
              {{ title }}
            </DialogTitle>
            <DialogDescription v-if="description" class="mt-1 text-xs text-[#555F73]">
              {{ description }}
            </DialogDescription>
          </div>
          <DialogClose
            class="flex h-8 w-8 shrink-0 cursor-pointer items-center justify-center rounded-full text-[#555F73] transition hover:bg-[#EEF2FA] hover:text-[#1B1E28]"
            aria-label="关闭弹窗"
          >
            <X class="h-4 w-4" />
          </DialogClose>
        </div>
        <div class="mt-4">
          <slot />
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>
