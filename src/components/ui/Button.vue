<script setup lang="ts">
import { cva, type VariantProps } from 'class-variance-authority'
import { computed } from 'vue'
import { cn } from '@/lib/utils'

const buttonVariants = cva(
  'inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-full font-medium transition-all duration-150 ease-out active:scale-[0.96] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#3B67C7]/40 disabled:pointer-events-none disabled:opacity-50 select-none cursor-pointer',
  {
    variants: {
      variant: {
        default: 'bg-[#3B67C7] text-white hover:bg-[#3157AD] shadow-xs',
        tonal: 'bg-[#DAE6FF] text-[#112D63] hover:bg-[#C9DBFF]',
        secondary: 'bg-[#EEF2FA] text-[#1B1E28] hover:bg-[#E2E9F6]',
        outline: 'border border-[#D6DEEC] bg-white text-[#1B1E28] hover:bg-[#EEF2FA]',
        ghost: 'text-[#555F73] hover:bg-[#EEF2FA] hover:text-[#1B1E28]',
        destructive: 'bg-[#FCECEB] text-[#8E2924] hover:bg-[#F8DAD8]',
      },
      size: {
        sm: 'h-8 px-3.5 text-xs',
        default: 'h-9 px-4 text-xs',
        lg: 'h-11 px-5 text-sm',
        icon: 'h-9 w-9 p-0',
      },
    },
    defaultVariants: {
      variant: 'default',
      size: 'default',
    },
  },
)

type ButtonVariants = VariantProps<typeof buttonVariants>

const props = withDefaults(
  defineProps<{
    variant?: ButtonVariants['variant']
    size?: ButtonVariants['size']
    type?: 'button' | 'submit' | 'reset'
    disabled?: boolean
    class?: string
  }>(),
  {
    variant: 'default',
    size: 'default',
    type: 'button',
    disabled: false,
    class: '',
  },
)

const classes = computed(() =>
  cn(buttonVariants({ variant: props.variant, size: props.size }), props.class),
)
</script>

<template>
  <button :type="type" :disabled="disabled" :class="classes">
    <slot />
  </button>
</template>
