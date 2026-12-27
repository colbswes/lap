<template>
  <section class="min-h-0 flex-1 overflow-y-auto px-1 py-3 space-y-2">
    <fieldset class="min-w-0 space-y-2" :disabled="busy">
      <legend class="text-xs font-semibold text-base-content/80">{{ $t('info_panel.dedup.choose_keep') }}</legend>
      <label v-for="item in rows" :key="item.file_id"
        class="flex items-center gap-2 rounded-box border p-2 cursor-pointer transition-colors"
        :class="item.is_keep ? 'border-primary/70 bg-primary/10' : 'border-base-content/10 hover:bg-base-100/50'">
        <input type="radio" :name="'keeper-' + group.id" class="radio radio-xs radio-primary"
          :checked="!!item.is_keep" :disabled="item.can_set_keep === false && !item.is_keep"
          @click.prevent="choose(item.file_id)" />
        <img v-if="item.file.thumbnail" :src="item.file.thumbnail" alt="" class="size-12 rounded-box object-cover shrink-0" />
        <div v-else class="size-12 skeleton rounded-box shrink-0"></div>
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-1">
            <span class="truncate text-xs font-semibold" :title="item.file.name">{{ item.file.name }}</span>
            <IconLivePhoto v-if="item.file.media_subtype === 'live_photo'" class="size-3.5 shrink-0" />
          </div>
          <div class="truncate text-[11px] text-base-content/60" :title="item.file.file_path">
            {{ getFolderName(getFolderPath(item.file.file_path)) }}
          </div>
          <div class="text-[11px] text-base-content/70">
            <span v-if="item.file.width">{{ item.file.width }} × {{ item.file.height }} · </span>{{ formatFileSize(getMediaItemSize(item.file)) }}
          </div>
        </div>
        <span v-if="item.is_keep" class="text-xs font-semibold text-primary">{{ $t('info_panel.dedup.keep_label') }}</span>
      </label>
    </fieldset>
    <p class="text-xs leading-relaxed text-base-content/65" role="status">
      {{ unavailable ? $t('offline.requires_original') : needsMotion
        ? $t('info_panel.dedup.keep_motion')
        : $t('info_panel.dedup.merge_hint') }}
    </p>
    <p v-if="!unavailable && !needsMotion" class="text-xs leading-relaxed text-base-content/65 break-words">
      {{ $t(inPhotos ? 'info_panel.dedup.merge_photos' : 'info_panel.dedup.merge_trash', { name: other.file.name }) }}
    </p>
    <button class="btn btn-primary btn-sm w-full" :disabled="busy || unavailable || needsMotion" @click="merge">
      <span v-if="busy" class="loading loading-spinner loading-xs"></span>
      {{ $t('info_panel.dedup.merge') }}
    </button>
  </section>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { IconLivePhoto } from '@/common/icons';
import { dedupMergePair } from '@/common/api';
import { libConfig } from '@/common/config';
import { useToast } from '@/common/toast';
import { isOriginalUnavailable } from '@/common/availability';
import { formatFileSize, getFolderName, getFolderPath, getMediaItemSize, isApplePhotosPath } from '@/common/utils';

const props = defineProps<{
  group: { id: number; items: any[] };
  scope: string | null;
  setKeeper: (groupId: number, fileId: number) => Promise<void>;
}>();
const emit = defineEmits<{ merged: [ids: number[], other: any, keepId: number] }>();
const toast = useToast();
const { t } = useI18n();
const busy = ref(false);
// The backend sorts by keeper. Keep the cards stationary when switching sides.
const rows = computed(() => [...props.group.items].sort((a, b) => a.file_id - b.file_id));
const keeper = computed(() => rows.value.find(item => item.is_keep));
const other = computed(() => rows.value.find(item => !item.is_keep));
const inPhotos = computed(() => isApplePhotosPath(other.value.file.file_path));
const needsMotion = computed(() => other.value.file.media_subtype === 'live_photo' && keeper.value.file.media_subtype !== 'live_photo');
const unavailable = computed(() => rows.value.some(item => isOriginalUnavailable(item.file)));

async function choose(id: number) {
  if (busy.value || keeper.value.file_id === id) return;
  busy.value = true;
  try {
    await props.setKeeper(props.group.id, id);
  } catch (error) {
    toast.error(String(error));
  } finally {
    busy.value = false;
  }
}

async function merge() {
  if (busy.value || needsMotion.value || unavailable.value) return;
  busy.value = true;
  const libraryId = libConfig._libraryId;
  const kept = keeper.value;
  const discarded = other.value;
  try {
    const ids = await dedupMergePair({
      libraryId, groupId: props.group.id, visualScope: props.scope,
      keepId: kept.file_id, keepPath: kept.file.file_path,
      otherId: discarded.file_id, otherPath: discarded.file.file_path,
    });
    if (libConfig._libraryId !== libraryId) return;
    emit('merged', ids, discarded.file, kept.file_id);
    toast.success(t('info_panel.dedup.merged', { name: kept.file.name }));
  } catch (error) {
    if (libConfig._libraryId === libraryId) toast.error(String(error));
  } finally {
    busy.value = false;
  }
}
</script>
