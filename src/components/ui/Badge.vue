<script setup lang="ts">
import { cva, type VariantProps } from 'class-variance-authority'
import { computed } from 'vue'
import { cn } from '@/lib/utils'

const badgeVariants = cva(
  'inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition-colors',
  {
    variants: {
      variant: {
        default: 'bg-[#DAE6FF] text-[#112D63]',
        secondary: 'bg-[#EEF2FA] text-[#4C566A]',
        success: 'bg-[#E3F3EC] text-[#15573E]',
        warning: 'bg-[#FEF3DF] text-[#7D4F09]',
        destructive: 'bg-[#FCECEB] text-[#7D2622]',
        outline: 'border border-[#D6DEEC] bg-white text-[#555F73]',
      },
    },
    defaultVariants: {
      variant: 'default',
    },
  },
)

type BadgeVariants = VariantProps<typeof badgeVariants>

const props = withDefaults(
  defineProps<{
    variant?: BadgeVariants['variant']
    class?: string
  }>(),
  {
    variant: 'default',
    class: '',
  },
)

const classes = computed(() => cn(badgeVariants({ variant: props.variant }), props.class))
</script>

<template>
  <span :class="classes">
    <slot />
  </span>
</template>
