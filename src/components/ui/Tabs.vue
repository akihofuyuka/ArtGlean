<script setup lang="ts">
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from 'reka-ui'
import { cn } from '@/lib/utils'

export interface TabOption {
  value: string
  label: string
  count?: number
}

const model = defineModel<string>({ required: true })

withDefaults(
  defineProps<{
    tabs: TabOption[]
    listClass?: string
  }>(),
  {
    listClass: '',
  },
)
</script>

<template>
  <TabsRoot v-model="model" class="w-full">
    <TabsList
      :class="
        cn(
          'inline-flex items-center gap-1 rounded-full bg-[#EEF2FA] p-1 text-[#555F73]',
          listClass,
        )
      "
    >
      <TabsTrigger
        v-for="tab in tabs"
        :key="tab.value"
        :value="tab.value"
        class="inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-medium transition-all duration-200 ease-out active:scale-[0.97] data-[state=active]:bg-white data-[state=active]:text-[#112D63] data-[state=active]:shadow-xs"
      >
        <span>{{ tab.label }}</span>
        <span
          v-if="tab.count !== undefined"
          class="rounded-full bg-[#DAE6FF]/70 px-1.5 py-0.2 text-[10px] text-[#112D63]"
        >
          {{ tab.count }}
        </span>
      </TabsTrigger>
    </TabsList>
    <TabsContent
      v-for="tab in tabs"
      :key="tab.value"
      :value="tab.value"
      class="tab-panel-anim mt-3 outline-none"
    >
      <slot :name="tab.value" />
    </TabsContent>
  </TabsRoot>
</template>
