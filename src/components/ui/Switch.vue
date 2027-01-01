<script setup lang="ts">
import { SwitchRoot, SwitchThumb } from 'reka-ui'
import { cn } from '@/lib/utils'

const checked = defineModel<boolean>({ default: false })

withDefaults(
  defineProps<{
    disabled?: boolean
    class?: string
  }>(),
  {
    disabled: false,
    class: '',
  },
)
</script>

<template>
  <SwitchRoot
    v-model="checked"
    :disabled="disabled"
    :class="
      cn(
        'peer inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border-2 border-transparent transition-colors duration-200 ease-out active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#3B67C7]/40 disabled:cursor-not-allowed disabled:opacity-50 data-[state=checked]:bg-[#3B67C7] data-[state=unchecked]:bg-[#CBD5E6]',
        $props.class,
      )
    "
  >
    <SwitchThumb
      class="pointer-events-none block h-5 w-5 rounded-full bg-white shadow-sm ring-0 transition-transform duration-200 ease-[cubic-bezier(0.34,1.56,0.64,1)] data-[state=checked]:translate-x-5 data-[state=unchecked]:translate-x-0"
    />
  </SwitchRoot>
</template>
