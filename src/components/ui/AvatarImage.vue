<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { UserCircle2 } from 'lucide-vue-next'
import { useAppStore } from '@/stores/app'

const props = withDefaults(
  defineProps<{
    src?: string
    alt?: string
    iconClass?: string
    loading?: 'lazy' | 'eager'
  }>(),
  {
    src: undefined,
    alt: '',
    iconClass: 'h-4 w-4',
    loading: 'eager',
  },
)

const appStore = useAppStore()
const loaded = ref(false)
const failed = ref(false)
const retryNonce = ref(0)

const resolvedSrc = computed(() => appStore.proxiedAvatar(props.src, retryNonce.value))

watch(
  () => props.src,
  () => {
    loaded.value = false
    failed.value = false
    retryNonce.value = 0
  },
)

watch(
  () => appStore.avatarRefreshTick,
  () => {
    // Only retry avatars that actually errored (never disturb offscreen lazy-loading or already-loaded avatars)
    if (!props.src || !failed.value) return
    failed.value = false
    retryNonce.value += 1
  },
)
</script>

<template>
  <img
    v-if="resolvedSrc && !failed"
    :src="resolvedSrc"
    :alt="alt"
    :loading="loading"
    decoding="async"
    class="h-full w-full object-cover"
    @load="loaded = true"
    @error="failed = true"
  />
  <UserCircle2 v-else :class="iconClass" />
</template>
