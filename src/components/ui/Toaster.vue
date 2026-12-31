<script setup lang="ts">
import { Toaster as SonnerToaster } from 'vue-sonner'
</script>

<template>
  <SonnerToaster
    position="top-center"
    :duration="2600"
    :toast-options="{
      classes: {
        toast:
          '!rounded-2xl !border !border-[#DCE4F2] !bg-white !text-[#1B1E28] !shadow-lg !text-xs',
        description: '!text-[#555F73]',
      },
    }"
  />
</template>
