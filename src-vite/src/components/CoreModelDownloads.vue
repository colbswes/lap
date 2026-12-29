<template>
  <aside class="fixed bottom-5 right-5 z-[999] flex w-80 max-w-[90vw] flex-col gap-2">
    <template v-for="(group, index) in groups" :key="group">
      <section v-if="status[index]?.file || status[index]?.error || errors[index]"
        class="rounded-box border border-base-content/10 bg-base-100 p-4 text-sm shadow-lg">
        <div class="font-medium">{{ $t(`core_models.${group}`) }}</div>
        <template v-if="status[index]?.error || errors[index]">
          <p class="mt-1 text-error" role="alert">{{ $t('core_models.failed') }}</p>
          <p class="my-2 max-h-24 overflow-auto break-all text-xs opacity-75">{{ errors[index] || status[index].error }}</p>
          <button class="btn btn-primary btn-sm" :disabled="pending[index]" @click="retry(group, index)">
            {{ $t('core_models.retry') }}
          </button>
        </template>
        <template v-else>
          <p class="mt-1 text-xs opacity-75" role="status">{{ $t('core_models.downloading', { file: status[index].file }) }}</p>
          <progress class="progress progress-primary my-2 w-full" :aria-label="status[index].file"
            :value="status[index].total ? status[index].bytes : undefined" :max="status[index].total || 1" />
          <div class="text-right text-xs tabular-nums">
            {{ formatFileSize(status[index].bytes) }}
            <span v-if="status[index].total"> / {{ formatFileSize(status[index].total) }}</span>
          </div>
        </template>
      </section>
    </template>
  </aside>
</template>

<script setup>
import { onMounted, onUnmounted, ref } from 'vue';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { config } from '@/common/config';
import { formatFileSize } from '@/common/utils';
import { requestAutoAnalyze } from '@/common/autoAnalyze';

const groups = ['search', 'faces'];
const status = ref([]);
const errors = ref([]);
const pending = ref([]);
let unlisten;

onMounted(async () => {
  unlisten = await listen('core-model-progress', ({ payload }) => { status.value = payload; });
  const snapshot = await invoke('core_model_status');
  if (!status.value.length) status.value = snapshot;
});
onUnmounted(() => unlisten?.());

async function retry(group, index) {
  if (pending.value[index]) return;
  pending.value[index] = true;
  errors.value[index] = '';
  try {
    await invoke('retry_core_models', { group, model: config.settings.imageSearch.model || 0 });
    requestAutoAnalyze();
  } catch (error) {
    errors.value[index] = String(error);
  } finally {
    pending.value[index] = false;
  }
}
</script>
