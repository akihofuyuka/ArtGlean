<script setup lang="ts">
import { cn } from '@/lib/utils'

const model = defineModel<string>({ default: '' })

withDefaults(
  defineProps<{
    type?: string
    placeholder?: string
    disabled?: boolean
    class?: string
  }>(),
  {
    type: 'text',
    placeholder: '',
    disabled: false,
    class: '',
  },
)
</script>

<template>
  <input
    v-model="model"
    :type="type"
    :placeholder="placeholder"
    :disabled="disabled"
    :class="
      cn(
        'flex h-10 w-full min-w-0 rounded-2xl border border-[#D6DEEC] bg-[#F6F8FC] px-3.5 py-2 text-sm text-[#1B1E28] placeholder:text-[#7B8499] outline-none transition focus:border-[#3B67C7] focus:bg-white disabled:cursor-not-allowed disabled:opacity-50',
        $props.class,
      )
    "
  />
</template>
