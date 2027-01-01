<script setup lang="ts">
import { computed, ref } from 'vue'
import { Plus, Search } from 'lucide-vue-next'
import AvatarImage from '@/components/ui/AvatarImage.vue'
import Button from '@/components/ui/Button.vue'
import Input from '@/components/ui/Input.vue'
import { useArtistsStore } from '@/stores/artists'
import type { ArtistRecord } from '@/types/artist'
import type { Platform } from '@/types/media'

const props = withDefaults(
  defineProps<{
    activeArtistId?: number | null
    hideManageButton?: boolean
  }>(),
  {
    activeArtistId: null,
    hideManageButton: false,
  },
)

const emit = defineEmits<{
  (e: 'select', artist: ArtistRecord): void
  (e: 'manage'): void
}>()

const artistsStore = useArtistsStore()

const keyword = ref('')
const platformFilter = ref<'all' | Platform>('all')
const groupFilter = ref<string>('all')

function artistSecondaryLine(artist: ArtistRecord): string {
  if (artist.platform === 'bilibili') {
    return artist.groupName?.trim() || `UID ${artist.platformId}`
  }
  if (artist.handle?.trim()) {
    return `@${artist.handle.trim()}`
  }
  return artist.groupName?.trim() || `UID ${artist.platformId}`
}

const filteredArtists = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  return artistsStore.artists.filter((a) => {
    if (platformFilter.value !== 'all' && a.platform !== platformFilter.value) return false
    if (groupFilter.value !== 'all' && (a.groupName ?? '') !== groupFilter.value) return false
    if (!kw) return true
    return (
      a.displayName.toLowerCase().includes(kw) ||
      (a.alias?.toLowerCase().includes(kw) ?? false) ||
      (a.handle?.toLowerCase().includes(kw) ?? false) ||
      a.platformId.toLowerCase().includes(kw)
    )
  })
})
</script>

<template>
  <div class="flex h-full min-h-0 flex-col gap-2.5">
    <!-- Search Input -->
    <div class="relative shrink-0">
      <Search
        class="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#7B8499]"
      />
      <Input v-model="keyword" placeholder="搜索画师 / UID / @" class="h-9 pl-8 text-xs" />
    </div>

    <!-- Platform Filter Pills -->
    <div class="flex shrink-0 items-center justify-between gap-1.5">
      <div
        class="items-center gap-0.5 rounded-full bg-[#EEF2FA] p-0.5"
        :class="props.hideManageButton ? 'grid w-full grid-cols-3' : 'inline-flex'"
      >
        <button
          v-for="tab in [
            { id: 'all', label: '全部' },
            { id: 'bilibili', label: 'B 站' },
            { id: 'x', label: 'X' },
          ] as const"
          :key="tab.id"
          type="button"
          class="cursor-pointer rounded-full px-2.5 py-1 text-center text-[11px] font-medium transition-all duration-200 ease-out active:scale-95"
          :class="
            platformFilter === tab.id
              ? 'bg-white text-[#112D63] shadow-2xs'
              : 'text-[#555F73] hover:text-[#1B1E28]'
          "
          @click="platformFilter = tab.id"
        >
          {{ tab.label }}
        </button>
      </div>

      <Button
        v-if="!props.hideManageButton"
        variant="ghost"
        size="sm"
        class="h-7 shrink-0 px-2 text-[11px]"
        @click="emit('manage')"
      >
        <Plus class="h-3 w-3" />
        <span>管理</span>
      </Button>
    </div>

    <!-- Group Filter Chips (single horizontal scrollable row when user has groups) -->
    <div
      v-if="artistsStore.groups.length > 0"
      data-horizontal-scroll
      class="no-scrollbar flex shrink-0 items-center gap-1.5 overflow-x-auto pb-0.5"
    >
      <button
        type="button"
        class="shrink-0 cursor-pointer whitespace-nowrap rounded-full px-2.5 py-1 text-[11px] font-medium transition-all duration-200 ease-out active:scale-95"
        :class="
          groupFilter === 'all'
            ? 'bg-[#DAE6FF] text-[#112D63]'
            : 'bg-[#F6F8FC] text-[#555F73] hover:bg-[#EEF2FA]'
        "
        @click="groupFilter = 'all'"
      >
        全部分组
      </button>
      <button
        v-for="grp in artistsStore.groups"
        :key="grp"
        type="button"
        class="shrink-0 cursor-pointer whitespace-nowrap rounded-full px-2.5 py-1 text-[11px] font-medium transition-all duration-200 ease-out active:scale-95"
        :class="
          groupFilter === grp
            ? 'bg-[#DAE6FF] text-[#112D63]'
            : 'bg-[#F6F8FC] text-[#555F73] hover:bg-[#EEF2FA]'
        "
        @click="groupFilter = grp"
      >
        {{ grp }}
      </button>
    </div>

    <!-- Compact Scrollable Artist List -->
    <div class="min-h-0 flex-1 overflow-y-auto pr-0.5">
      <div
        v-if="filteredArtists.length === 0"
        class="rounded-2xl border border-dashed border-[#D6DEEC] px-3 py-8 text-center text-xs text-[#7B8499]"
      >
        {{ artistsStore.artists.length === 0 ? '还没有添加画师' : '无匹配画师' }}
      </div>

      <ul v-else class="space-y-1">
        <li v-for="artist in filteredArtists" :key="artist.id">
          <button
            type="button"
            class="flex min-h-[56px] w-full cursor-pointer items-center gap-2.5 rounded-2xl px-2.5 py-2 text-left transition-all duration-150 ease-out active:scale-[0.98]"
            :class="
              props.activeArtistId === artist.id
                ? 'bg-[#DAE6FF] text-[#112D63]'
                : 'text-[#1B1E28] hover:bg-[#EEF2FA]'
            "
            @click="emit('select', artist)"
          >
            <div
              class="flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-xl bg-[#EEF2FA] text-[#3B67C7]"
            >
              <AvatarImage
                :src="artist.avatarUrl"
                :alt="artist.alias || artist.displayName"
                icon-class="h-4 w-4"
                loading="lazy"
              />
            </div>

            <div class="min-w-0 flex-1">
              <div class="flex items-center justify-between gap-1.5">
                <span class="truncate text-xs font-semibold leading-snug">
                  {{ artist.alias || artist.displayName }}
                </span>
                <span
                  class="shrink-0 rounded-full px-1.5 py-0.2 text-[10px] font-medium"
                  :class="
                    props.activeArtistId === artist.id
                      ? 'bg-white/75 text-[#112D63]'
                      : 'bg-[#EEF2FA] text-[#555F73]'
                  "
                >
                  {{ artist.platform === 'bilibili' ? 'B' : 'X' }}
                </span>
              </div>
              <p class="mt-0.5 truncate text-[11px] leading-tight opacity-70">
                {{ artistSecondaryLine(artist) }}
              </p>
            </div>
          </button>
        </li>
      </ul>
    </div>
  </div>
</template>
