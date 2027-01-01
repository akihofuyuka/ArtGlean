<script setup lang="ts">
import { Toaster as SonnerToaster } from 'vue-sonner'
</script>

<template>
  <SonnerToaster
    position="bottom-center"
    :duration="2400"
    :offset="24"
    :mobile-offset="{ bottom: '62px', left: '12px', right: '12px' }"
    :toast-options="{
      classes: {
        toast:
          '!rounded-2xl !border !border-[#DCE4F2] !bg-white/95 !backdrop-blur-md !text-[#1B1E28] !shadow-lg !text-xs !py-2.5 !px-3.5',
        description: '!text-[#555F73]',
      },
    }"
  />
</template>
