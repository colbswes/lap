<template>
  <DedupSettings
    v-if="showKeepRules"
    @cancel="showKeepRules = false"
  />
  <div class="w-full h-full rounded-box bg-base-200 flex flex-col overflow-hidden">
    <div class="flex items-center gap-2 px-3 py-2">
      <h2 class="flex-1 text-sm font-semibold">{{ $t('info_panel.dedup.title') }}</h2>
      <TButton :icon="IconAdjustments" :tooltip="$t('info_panel.dedup.keep_rules.title')"
        buttonSize="small" @click="showKeepRules = true" />
    </div>
    <div class="mx-2 mb-2 flex rounded-box bg-base-100/50 p-1 text-sm">
      <button v-for="tab in tabs" :key="tab.id" class="flex-1 rounded-box py-1 cursor-pointer"
        :class="activeTab === tab.id ? 'bg-base-300 font-semibold text-primary' : 'text-base-content/70'"
        :aria-pressed="activeTab === tab.id" @click="activeTab = tab.id">
        {{ $t(tab.label) }}
      </button>
    </div>
    <div v-if="activeTab === 'duplicates' && !isDedupLoading" class="px-3 pb-2 text-xs">
      <div v-if="totalGroupCount && copyCount" class="flex flex-wrap gap-3 pb-2">
        <button class="cursor-pointer" :class="{ 'text-primary': !showBinary }" @click="preferBinary = false">
          {{ $t('info_panel.dedup.tabs.copies') }} · {{ copyCount }}
        </button>
        <button class="cursor-pointer" :class="{ 'text-primary': showBinary }" @click="preferBinary = true">
          {{ $t('info_panel.dedup.tabs.identical') }} · {{ totalGroupCount }}
        </button>
      </div>
      <p v-if="totalGroupCount || copyCount" class="text-base-content/60">
        {{ $t(showBinary ? 'info_panel.dedup.tabs.identical_hint' : 'info_panel.dedup.tabs.copies_hint') }}
      </p>
    </div>
    <div
      class="mb-2 px-2 flex-1 min-h-0 overflow-hidden flex flex-col"
    >
      <div v-if="dedupScanError" class="m-auto text-center text-sm">
        <p>{{ $t('info_panel.dedup.error_title') }}</p>
        <PanelActionButton class="mx-auto mt-2" :icon="IconRefresh" primary @click="rescan()">
          {{ $t('info_panel.dedup.rescan') }}
        </PanelActionButton>
      </div>
      <div v-else-if="isDedupLoading && !similarLoading" class="m-auto text-center text-xs" role="status">
        <span class="loading loading-spinner text-primary"></span>
        <p>{{ $t('info_panel.dedup.scanning') }}</p>
      </div>
      <template v-else-if="similarLoading || !showBinary">
        <div v-if="similarLoading" class="p-4 flex-1 flex items-center justify-center">
          <div class="text-center text-base-content/30 space-y-3 max-w-65">
            <span class="loading loading-spinner text-primary w-8 h-8 mx-auto"></span>
            <p class="text-xs font-medium">{{ similarProgressLabel }}</p>
            <progress class="progress progress-primary w-full" :value="similarStatus.current" :max="Math.max(1, similarStatus.total)"></progress>
          </div>
        </div>
        <div v-else-if="similarError" class="p-4 flex-1 flex items-center justify-center">
          <div class="text-center text-base-content/30 space-y-3 max-w-65">
            <p class="text-xs font-medium">{{ $t('info_panel.dedup.similar.error_title') }}</p>
            <PanelActionButton
              class="mx-auto"
              :icon="IconRefresh"
              primary
              @click="rescan()"
            >
              {{ $t('info_panel.dedup.rescan') }}
            </PanelActionButton>
          </div>
        </div>
        <div v-else-if="similarGroups.length === 0" class="p-4 flex-1 flex items-center justify-center">
          <div class="text-center text-base-content/30 space-y-3 max-w-65">
            <p class="text-sm" role="status">
              {{ $t(activeTab === 'similar' ? 'info_panel.dedup.similar.empty_title' : 'info_panel.dedup.empty_title') }}
            </p>
          </div>
        </div>
        <div v-else class="flex min-h-0 flex-1 flex-col">
          <section class="mb-2 flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 rounded-box border border-base-content/10 bg-base-100/40 px-3 py-2" :aria-label="$t(activeTab === 'similar' ? 'info_panel.dedup.tabs.similar' : 'info_panel.dedup.tabs.copies')">
            <div class="min-w-0">
              <div class="text-[10px] font-bold uppercase tracking-widest text-base-content/30">
                {{ $t(activeTab === 'similar' ? 'info_panel.dedup.similar.results' : 'info_panel.dedup.tabs.copies') }}
              </div>
              <div class="text-xs text-base-content/60">
                {{ $t(activeTab === 'similar' ? 'info_panel.dedup.similar_items_summary' : 'info_panel.dedup.copy_items_summary', {
                  count: similarPhotoCount.toLocaleString(),
                  size: formatFileSize(similarPhotoBytes),
                }) }}
              </div>
            </div>
          </section>
          <div ref="similarSplitPaneRef" class="flex min-h-0 flex-1 flex-col">
          <div
            class="min-h-0 shrink-0 flex flex-col border-t border-base-content/5 px-1 py-3 space-y-3"
            :style="{ height: `${config.dedup.duplicateSetsHeight}%` }"
          >
              <div class="flex items-center gap-2">
                <span class="text-[10px] uppercase tracking-widest font-bold text-base-content/30">
                  {{ $t(activeTab === 'similar' ? 'info_panel.dedup.similar.groups_title' : 'info_panel.dedup.groups_title') }}
                </span>
                <span class="ml-auto sidebar-item-count">
                  {{ similarTotalGroups.toLocaleString() }}
                </span>
              </div>
            <div ref="similarGroupsScrollRef" class="min-h-0 flex-1 overflow-y-auto py-1" @scroll="loadMoreSimilarGroups">
            <div class="mx-2 grid grid-cols-[repeat(auto-fill,minmax(5rem,1fr))] gap-2">
              <button
                v-for="group in visibleSimilarGroups"
                :key="group.id"
                class="group/thumb relative h-20 min-w-0 overflow-hidden rounded-box cursor-pointer"
                :class="selectedSimilarGroupId === group.id ? 'ring-2 ring-primary' : ''"
                :data-similar-group-id="group.id"
                @click="selectSimilarGroup(group)"
              >
                <img v-if="group.representative?.thumbnail" :src="group.representative.thumbnail" class="h-full w-full object-cover" loading="lazy" />
                <div v-else class="h-full w-full skeleton"></div>
                <div class="absolute left-0.5 top-0.5 thumb-badge">
                  {{ group.file_count }}
                </div>
              </button>
            </div>
            </div>
          </div>
          <div
            v-if="activeSimilarGroup"
            class="-mx-2 z-10 flex h-1 border-b border-base-content/5 shrink-0 touch-none cursor-row-resize items-center select-none"
            @pointerdown.prevent="startDraggingDuplicateSplitter"
          >
            <div class="h-1 w-full splitter-indicator splitter-horizontal" :class="{ 'splitter-dragging': isDraggingDuplicateSplitter }"></div>
          </div>
          <DuplicatePair v-if="canMergePair(activeSimilarGroup)" :key="activeSimilarGroup.id"
            :group="activeSimilarGroup" :scope="visualScope" :set-keeper="(groupId, fileId) => setSimilarKeep(groupId, fileId, false)"
            @preview="(fileId, rawPrimaryId) => emit('preview-file', fileId, rawPrimaryId)" @merged="onMerged" />
          <div v-else-if="activeSimilarGroup" class="min-h-0 flex-1 overflow-y-auto px-1 py-3 space-y-3">
            <div class="flex items-center gap-2">
              <span class="text-[10px] uppercase tracking-widest font-bold text-base-content/30">
                {{ $t('info_panel.dedup.actions_title') }}
              </span>
              <span v-if="selectedSimilarCount > 0" class="ml-auto text-xs text-base-content/70">
                {{ $t('toolbar.filter.select_count', { count: selectedSimilarCount.toLocaleString() }) }} · {{ formatFileSize(selectedSimilarBytes) }}
              </span>
            </div>
            <div class="flex flex-wrap gap-1">
              <PanelActionButton
                :icon="isAllSimilarItemsSelected(activeSimilarGroup.id) ? IconDeselect : IconSelectAll"
                @click="selectAllSimilarItems(activeSimilarGroup)"
              >
                {{ isAllSimilarItemsSelected(activeSimilarGroup.id) ? $t('menu.select.none') : $t('menu.select.all') }}
              </PanelActionButton>
              <PanelActionButton :icon="selectedSimilarCount >= 2 ? IconSplitOn4 : IconSplitOn" :disabled="selectedSimilarCount === 0 || !hasSimilarKeep" @click="compareSelectedSimilarPhotos">
                {{ $t('info_panel.dedup.compare') }}
              </PanelActionButton>
              <PanelActionButton :icon="IconTrash" :disabled="selectedSimilarCount === 0" danger @click="trashSelectedSimilar(activeSimilarGroup.id)">
                {{ $t(config.settings.fileDeleteBehavior === 'permanent' ? 'menu.file.delete' : 'msgbox.move_to_trash.title') }}
              </PanelActionButton>
            </div>
            <TransitionGroup
              :key="activeSimilarGroup.id"
              tag="div"
              name="dedup-item"
              move-class="transition-transform duration-200 ease-out"
              class="space-y-2.5"
            >
              <div
                v-for="item in activeSimilarGroup.items"
                :key="item.file_id"
                role="button"
                tabindex="0"
                class="group/row w-full rounded-box p-2.5 border text-left transition-colors cursor-pointer"
                :class="getDedupItemClass(item.file_id, item.is_keep !== 1 && isSimilarSelected(activeSimilarGroup.id, item.file_id))"
                @click="handleSimilarSelection(item.file_id, true)"
                @dblclick="handleSimilarSelection(item.file_id, true)"
                @keydown.enter.self="handleSimilarSelection(item.file_id, true)"
                @keydown.space.self.prevent="handleSimilarSelection(item.file_id, true)"
              >
                <div class="flex items-center gap-2">
                  <label v-if="item.is_keep !== 1" class="flex items-center shrink-0" :class="!canSelectForDeletion(item) ? 'cursor-not-allowed' : 'cursor-pointer'" @click.stop @dblclick.stop>
                    <input
                      type="checkbox"
                      class="checkbox checkbox-xs disabled:cursor-not-allowed"
                      :class="!canSelectForDeletion(item) ? 'opacity-30' : 'checkbox-primary opacity-70'"
                      :checked="isSimilarSelected(activeSimilarGroup.id, item.file_id)"
                      :disabled="!canSelectForDeletion(item)"
                      @change="toggleSimilarSelected(activeSimilarGroup.id, item.file_id)"
                    />
                  </label>
                  <div v-else class="w-4 shrink-0 flex items-center justify-center">
                  <IconShield class="w-3.5 h-3.5 text-base-content/40" aria-hidden="true" />
                </div>
                  <div class="w-10 h-10 rounded-box overflow-hidden shrink-0">
                    <img v-if="item.file?.thumbnail" :src="item.file.thumbnail" class="w-full h-full object-cover" />
                    <div v-else class="w-full h-full skeleton"></div>
                  </div>
                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-1 text-xs font-semibold text-base-content/70">
                      <span class="truncate">{{ item.file?.name }}</span>
                      <span
                        v-if="dedupPairBadge(item)"
                        class="inline-flex shrink-0 items-center gap-0.5 rounded bg-base-content/10 px-1 text-[9px] font-medium text-base-content/60"
                      >
                        <IconLivePhoto v-if="isDedupLivePhoto(item)" class="h-3 w-3 shrink-0" aria-hidden="true" />
                        {{ dedupPairBadge(item) }}
                      </span>
                      <IconExclamation v-if="isOriginalUnavailable(item.file)" class="w-3.5 h-3.5 shrink-0 text-warning" />
                    </div>
                    <div
                      class="text-[11px] text-base-content/30 truncate"
                      :title="formatDedupFolderPath(item.file)"
                    >
                      {{ formatDedupFolderPath(item.file) }}
                    </div>
                    <div v-if="keepRules.preferredSize !== 'ignore'" class="text-[11px] text-base-content/30 truncate">
                      <template v-if="item.file?.width && item.file?.height">
                        {{ item.file.width }} × {{ item.file.height }}
                      </template>
                      <template v-else>—</template>
                      · {{ formatFileSize(getMediaItemSize(item.file)) }}
                    </div>
                    <div v-else-if="item.file?.[preferredDateField] > 0" class="text-[11px] text-base-content/30">
                      {{ $t(`file_info.${preferredDateField}`) }}: {{ formatTimestamp(item.file[preferredDateField], 'date_time') }}
                    </div>
                  </div>
                  <div class="shrink-0 w-20 min-h-10 flex flex-col items-center justify-center gap-0.5">
                    <span v-if="item.is_keep === 1" class="rounded px-1.5 py-0.5 text-[11px] font-semibold bg-primary/15 text-primary">
                      {{ $t('info_panel.dedup.keeping_badge') }}
                    </span>
                    <PanelActionButton
                      v-else
                      size="small"
                      class="transition-opacity"
                      :class="keepActionClass(item.file_id)"
                      :title="$t('info_panel.dedup.keep_this')"
                      :aria-label="$t('info_panel.dedup.keep_this')"
                      @click.stop="setSimilarKeep(activeSimilarGroup.id, item.file_id)"
                    >
                      {{ $t('info_panel.dedup.keep_this') }}
                    </PanelActionButton>
                  </div>
                </div>
              </div>
            </TransitionGroup>
          </div>
          </div>
        </div>
      </template>
      <template v-else>
      <div v-if="duplicateGroups.length === 0" class="m-auto text-sm">
        {{ $t('info_panel.dedup.empty_title') }}
      </div>

      <div v-else class="flex min-h-0 flex-1 flex-col">
        <section v-if="totalGroupCount > 1 || !canMergePair(activeGroup)" class="mb-2 flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 rounded-box border border-base-content/10 bg-base-100/40 px-3 py-2" aria-label="Bulk duplicate actions">
          <div class="min-w-0">
            <div class="text-[10px] font-bold uppercase tracking-widest text-base-content/30">
              {{ $t('info_panel.dedup.reclaimable_size') }}
            </div>
            <div class="text-xs text-base-content/60">
              {{ $t('info_panel.dedup.removable_copies_summary', {
                count: totalDuplicateFileCount.toLocaleString(),
                size: formatFileSize(totalReclaimableBytes),
              }) }}
            </div>
          </div>
          <PanelActionButton
            class="ml-auto"
            :icon="IconTrash"
            danger
            :disabled="totalDuplicateFileCount === 0 || duplicateAccessPending || hasUnavailableDuplicates"
            @click="trashAllDuplicates"
          >
            {{ $t(config.settings.fileDeleteBehavior === 'permanent' ? 'info_panel.dedup.delete_all' : 'info_panel.dedup.trash_all') }}
          </PanelActionButton>
        </section>
      <div ref="dedupSplitPaneRef" class="flex min-h-0 flex-1 flex-col">
        <div
          class="min-h-0 shrink-0 flex flex-col border-t border-base-content/5 px-1 py-3 space-y-3"
          :style="{ height: `${config.dedup.duplicateSetsHeight}%` }"
        >
          <div class="flex items-center gap-2">
            <span class="text-[10px] uppercase tracking-widest font-bold text-base-content/30">
              {{ $t('info_panel.dedup.groups_title') }}
            </span>
            <span class="ml-auto sidebar-item-count">
              {{ totalGroupCount.toLocaleString() }}
            </span>
          </div>
          <div v-if="skippedCloudOnlyCount > 0" class="px-1 text-xs text-base-content/50">
            {{ $t('info_panel.dedup.skipped_cloud_only', { count: skippedCloudOnlyCount.toLocaleString() }) }}
          </div>
          <div
            ref="duplicateGroupsScrollRef"
            class="min-h-0 flex-1 overflow-y-auto py-1"
            @scroll="loadMoreDuplicateThumbnails"
          >
            <div class="mx-2 grid grid-cols-[repeat(auto-fill,minmax(5rem,1fr))] gap-2">
              <button
              v-for="group in visibleDuplicateGroups"
              :key="group.id"
              :data-duplicate-group-id="group.id"
              class="group/thumb relative h-20 min-w-0 overflow-hidden rounded-box cursor-pointer"
                :class="selectedGroupId === group.id ? 'ring-2 ring-primary' : ''"
                @click="selectDuplicateGroup(group)"
              >
                <img
                  v-if="group.keepItem?.file?.thumbnail"
                  :src="group.keepItem.file.thumbnail"
                  class="h-full w-full object-cover"
                  loading="lazy"
                />
                <div v-else class="h-full w-full skeleton"></div>
                <div class="absolute left-0.5 top-0.5 thumb-badge">
                  {{ group.file_count }}
                </div>
                <div
                  v-if="group.keepItem && dedupPairBadge(group.keepItem)"
                  class="absolute right-0.5 top-0.5 thumb-badge"
                >
                  {{ dedupPairBadge(group.keepItem) }}
                </div>
                <div
                  class="absolute inset-x-0 bottom-0 bg-linear-to-t from-black/80 to-transparent px-1.5 pb-1 pt-4 text-left text-[10px] leading-tight text-white/90 opacity-0 transition-opacity group-hover/thumb:opacity-100"
                  :class="{ 'opacity-100': selectedGroupId === group.id }"
                >
                  <div>{{ formatFileSize(group.keepItem ? getMediaItemSize(group.keepItem.file) : group.file_size) }}</div>
                  <div v-if="group.keepItem?.file?.width && group.keepItem?.file?.height" class="text-white/70">
                    {{ group.keepItem.file.width }} x {{ group.keepItem.file.height }}
                  </div>
                </div>
              </button>
            </div>
          </div>
        </div>
        <div
          v-if="activeGroup"
          class="-mx-2 z-10 flex h-1 border-b border-base-content/5 shrink-0 touch-none cursor-row-resize items-center select-none"
          @pointerdown.prevent="startDraggingDuplicateSplitter"
        >
          <div class="h-1 w-full splitter-indicator splitter-horizontal" :class="{ 'splitter-dragging': isDraggingDuplicateSplitter }"></div>
        </div>
        <DuplicatePair v-if="canMergePair(activeGroup)" :key="activeGroup.id"
          :group="activeGroup" :scope="null" :set-keeper="(groupId, fileId) => setKeep(groupId, fileId, false)"
          @preview="(fileId, rawPrimaryId) => emit('preview-file', fileId, rawPrimaryId)" @merged="onMerged" />
        <div v-else-if="activeGroup" class="min-h-0 flex-1 overflow-y-auto px-1 py-3 space-y-3">
          <div class="flex items-center gap-2">
            <span class="text-[10px] uppercase tracking-widest font-bold text-base-content/30">
              {{ $t('info_panel.dedup.actions_title') }}
            </span>
            <span v-if="selectedDeleteCount > 0" class="ml-auto text-xs text-base-content/70">
              {{ $t('toolbar.filter.select_count', { count: selectedDeleteCount.toLocaleString() }) }} · {{ formatFileSize(selectedDeleteBytes) }}
            </span>
          </div>

          <div class="flex flex-wrap gap-1">
            <PanelActionButton
              :icon="isAllGroupDuplicatesSelected(activeGroup.id) ? IconDeselect : IconSelectAll"
              @click="selectGroupDuplicates(activeGroup.id, activeGroup.keepItem?.file_id || 0)"
            >
              {{ isAllGroupDuplicatesSelected(activeGroup.id) ? $t('menu.select.none') : $t('menu.select.all') }}
            </PanelActionButton>
            <PanelActionButton
              :icon="IconTrash"
              :disabled="selectedDeleteCount === 0"
              danger
              @click="trashSelectedDuplicates(activeGroup.id)"
            >
              {{ $t(config.settings.fileDeleteBehavior === 'permanent' ? 'menu.file.delete' : 'msgbox.move_to_trash.title') }}
            </PanelActionButton>
          </div>
          <TransitionGroup
            :key="activeGroup.id"
            tag="div"
            name="dedup-item"
            move-class="transition-transform duration-200 ease-out"
            class="space-y-2.5"
          >
            <div
              v-for="item in activeGroup.items"
              :key="item.file_id"
              role="button"
              tabindex="0"
              class="group/row w-full rounded-box p-2.5 border text-left transition-colors cursor-pointer"
              :class="getDedupItemClass(item.file_id, item.is_keep !== 1 && isDupSelected(activeGroup.id, item.file_id), item.raw_pair_primary_id)"
              @click="handleDuplicateSelection(item, true)"
              @dblclick="handleDuplicateSelection(item, true)"
              @keydown.enter.self="handleDuplicateSelection(item, true)"
              @keydown.space.self.prevent="handleDuplicateSelection(item, true)"
            >
              <div class="flex items-center gap-2">
                <label v-if="item.is_keep !== 1" class="flex items-center shrink-0" :class="!canSelectForDeletion(item) ? 'cursor-not-allowed' : 'cursor-pointer'" @click.stop @dblclick.stop>
                  <input
                    type="checkbox"
                    class="checkbox checkbox-xs disabled:cursor-not-allowed"
                    :class="!canSelectForDeletion(item) ? 'opacity-30' : 'checkbox-primary opacity-70'"
                    :checked="isDupSelected(activeGroup.id, item.file_id)"
                    :disabled="!canSelectForDeletion(item)"
                    @change="toggleDupSelected(activeGroup.id, item.file_id)"
                  />
                </label>
                <div v-else class="w-4 shrink-0 flex items-center justify-center">
                  <IconShield class="w-3.5 h-3.5 text-base-content/40" aria-hidden="true" />
                </div>
                <div class="w-10 h-10 rounded-box overflow-hidden shrink-0">
                  <img v-if="item.file?.thumbnail" :src="item.file.thumbnail" class="w-full h-full object-cover" />
                  <div v-else class="w-full h-full skeleton"></div>
                </div>
                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-1 text-xs font-semibold text-base-content/70">
                    <span class="truncate">{{ item.file?.name }}</span>
                    <span
                      v-if="dedupPairBadge(item)"
                      class="inline-flex shrink-0 items-center gap-0.5 rounded bg-base-content/10 px-1 text-[9px] font-medium text-base-content/60"
                    >
                      <IconLivePhoto v-if="isDedupLivePhoto(item)" class="h-3 w-3 shrink-0" aria-hidden="true" />
                      {{ dedupPairBadge(item) }}
                    </span>
                    <IconExclamation v-if="isOriginalUnavailable(item.file)" class="w-3.5 h-3.5 shrink-0 text-warning" />
                  </div>
                  <div
                    class="text-[11px] text-base-content/30 truncate"
                    :title="formatDedupFolderPath(item.file)"
                  >
                    {{ formatDedupFolderPath(item.file) }}
                  </div>
                  <div v-if="item.file?.[preferredDateField] > 0" class="text-[11px] text-base-content/30">
                    {{ $t(`file_info.${preferredDateField}`) }}: {{ formatTimestamp(item.file[preferredDateField], 'date_time') }}
                  </div>
                </div>
                <div class="shrink-0 w-20 min-h-10 flex items-center justify-center">
                  <span v-if="item.is_keep === 1" class="rounded px-1.5 py-0.5 text-[11px] font-semibold bg-primary/15 text-primary">
                    {{ $t('info_panel.dedup.keeping_badge') }}
                  </span>
                  <PanelActionButton
                    v-else-if="item.can_set_keep !== false"
                    size="small"
                    class="transition-opacity"
                    :class="keepActionClass(item.file_id)"
                    :title="$t('info_panel.dedup.keep_this')"
                    :aria-label="$t('info_panel.dedup.keep_this')"
                    @click.stop="setKeep(activeGroup.id, item.file_id)"
                  >
                    {{ $t('info_panel.dedup.keep_this') }}
                  </PanelActionButton>
                </div>
              </div>
            </div>
          </TransitionGroup>
        </div>
      </div>
      </div>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch, onMounted, onUnmounted, nextTick } from 'vue';
import { listen } from '@tauri-apps/api/event';
import { useI18n } from 'vue-i18n';
import {
  formatFileSize,
  formatRawPairBadge,
  getFolderName,
  getFolderPath,
  formatFolderBreadcrumb,
  getThumbnailDataUrl,
  getThumbUrl,
  isMac,
  formatTimestamp,
  getMediaItemSize,
} from '@/common/utils';
import DedupSettings from './DedupSettings.vue';
import DuplicatePair from './DuplicatePair.vue';
import { isApplePhotosPath } from '@/common/applePhotos';
import TButton from '@/components/TButton.vue';
import PanelActionButton from '@/components/PanelActionButton.vue';
import { duplicateSync } from '@/common/duplicateSync';
import { IconAdjustments, IconSelectAll, IconExclamation, IconDeselect, IconLivePhoto, IconShield, IconRefresh, IconSplitOn, IconSplitOn4, IconTrash } from '@/common/icons';
import {
  dedupStartScan,
  dedupGetScanStatus,
  dedupGetOverview,
  dedupListGroups,
  dedupSetKeep,
  dedupGetGroupItems,
  getAlbum,
  getFileThumb,
  checkFileAccessibility,
  similarStartScan,
  similarGetScanStatus,
  similarListGroups,
  similarGetOverview,
  similarGetGroup,
  similarSetKeep,
  similarHasScan,
} from '@/common/api';
import { config, libConfig } from '@/common/config';
import { isOriginalUnavailable, setFileAccessibility } from '@/common/availability';
import { SIMILAR_SCAN, DEDUP_THUMBNAIL_PAGE_SIZE } from '@/common/constants';

const thumbnailPlaceholder = new URL('@/assets/images/image-file.png', import.meta.url).href;
const { t } = useI18n();

const props = defineProps({
  selectedFileId: {
    type: [Number, String],
    default: -1,
  },
  dedupScanKey: {
    type: String,
    default: '',
  },
  similarScanKey: {
    type: String,
    default: '',
  },
  refreshTick: {
    type: Number,
    default: 0,
  },
  panelOpen: Boolean,
  similarityThreshold: {
    type: Number,
    required: true,
  },
  dedupQueryParams: {
    type: Object as () => Record<string, any> | null,
    default: null,
  },
});

const emit = defineEmits<{
  'select-file': [fileId: number, rawPrimaryId?: number];
  'preview-file': [fileId: number, rawPrimaryId?: number];
  'trash-selected-duplicates': [groupId: string, fileIds: number[]];
  'trash-all-duplicates': [];
  'trash-selected-similar': [groupId: string, fileIds: number[]];
  'compare-selected-photos': [files: any[]];
  merged: [ids: number[], other: any, keepId: number];
  'dedup-status-updated': [statuses: Record<number, 'keep' | 'dup'>];
}>();

const selectedDupIdsByGroup = ref<Map<number, Set<number>>>(new Map());
const selectedSimilarIdsByGroup = ref<Map<number, Set<number>>>(new Map());
const isDedupLoading = ref(true);
const hasStoredResults = ref(false);
const loadedScopeKey = ref('');
const isBackgroundScanning = ref(false);
const activeTab = ref<'duplicates' | 'similar'>(
  config.dedup.activeTab === 'similar' ? 'similar' : 'duplicates',
);
const similarLoading = ref(false);
const tabs = [
  { id: 'duplicates', label: 'info_panel.dedup.tabs.exact' },
  { id: 'similar', label: 'info_panel.dedup.tabs.similar' },
] as const;
watch(activeTab, tab => { config.dedup.activeTab = tab; });
const copyCount = ref(0);
const preferBinary = ref(false);
const showBinary = computed(() => activeTab.value === 'duplicates' && totalGroupCount.value > 0
  && (preferBinary.value || copyCount.value === 0));
const visualScope = computed(() => activeTab.value === 'similar'
  ? props.similarScanKey : props.similarScanKey + '|exact');
const showKeepRules = ref(false);
const keepRules = computed(() => ({
  preferFormat: config.dedup.keepRules?.preferFormat ?? 'raw',
  preferredDate: config.dedup.keepRules?.preferredDate ?? 'modifiedEarliest',
  preferredSize: config.dedup.keepRules?.preferredSize ?? 'largestDimensions',
  folderIds: libConfig.dedupPreferredFolderIds ?? [],
}));
const preferredDateField = computed(() =>
  ['createdEarliest', 'createdLatest'].includes(keepRules.value.preferredDate) ? 'created_at' : 'modified_at'
);
const similarStatus = ref<any>({ phase: 'idle', current: 0, total: 0 });
const similarGroups = ref<any[]>([]);
const similarTotalGroups = ref(0);
const similarPhotoCount = ref(0);
const similarPhotoBytes = ref(0);
const isLoadingMoreSimilarGroups = ref(false);
const selectedSimilarGroupId = ref<number | null>(null);
const similarError = ref(false);
const dedupScanError = ref(false);
const rawGroups = ref<any[]>([]);
const selectedGroupId = ref<number | null>(null);
const totalGroupCount = ref(0);
const totalDuplicateFileCount = ref(0);
const totalReclaimableBytes = ref(0);
const albumRootPaths = ref<Map<number, string>>(new Map());
// Online-only files the last scan left unhashed (hashing would download them).
const skippedCloudOnlyCount = ref(0);
const loadedDuplicateGroupCount = ref(DEDUP_THUMBNAIL_PAGE_SIZE);
const duplicateGroupsScrollRef = ref<HTMLElement | null>(null);
const similarGroupsScrollRef = ref<HTMLElement | null>(null);
const dedupSplitPaneRef = ref<HTMLElement | null>(null);
const similarSplitPaneRef = ref<HTMLElement | null>(null);
const isDraggingDuplicateSplitter = ref(false);
const isLoadingMoreDuplicateThumbnails = ref(false);

const duplicateGroups = computed(() =>
  rawGroups.value.map((group: any) => {
    const sourceItems = group.items || [];
    const keepItem = sourceItems.find((item: any) => item.is_keep === 1) || null;
    const duplicateItems = sourceItems.filter((item: any) => item.is_keep === 0);
    return {
      ...group,
      items: keepItem ? [keepItem, ...duplicateItems] : sourceItems,
      keepItem,
      duplicateItems,
      reclaimableBytes: duplicateItems.reduce((sum: number, item: any) => sum + getMediaItemSize(item.file), 0),
    };
  })
);

const activeGroup = computed(() => {
  if (selectedGroupId.value === null) return null;
  return duplicateGroups.value.find(group => group.id === selectedGroupId.value) || null;
});
const activeSimilarGroup = computed(() => similarGroups.value.find(group => Number(group.id) === selectedSimilarGroupId.value && Array.isArray(group.items)) || null);
const hasSimilarKeep = computed(() => activeSimilarGroup.value?.items?.some((item: any) => item.is_keep === 1) || false);
const similarProgressLabel = computed(() => ({
  preparing: t('info_panel.dedup.similar.preparing'),
  finding_matches: t('info_panel.dedup.similar.finding_matches'),
  building_sets: t('info_panel.dedup.similar.building_sets'),
})[similarStatus.value.phase] || t('info_panel.dedup.similar.analyzing'));
const visibleDuplicateGroups = computed(() => duplicateGroups.value.slice(0, loadedDuplicateGroupCount.value));
const visibleSimilarGroups = computed(() => similarGroups.value);

const pairMatchIds = ref<number[]>([]);

function emitDedupStatuses() {
  const statuses: Record<number, 'keep' | 'dup'> = {};
  for (const fileId of pairMatchIds.value) statuses[fileId] = 'dup';
  for (const group of rawGroups.value) {
    for (const item of group.items || []) {
      statuses[Number(item.file_id)] = item.is_keep === 1 ? 'keep' : 'dup';
    }
  }
  emit('dedup-status-updated', statuses);
}

const selectedDeleteCount = computed(() => {
  if (!activeGroup.value) return 0;
  return activeGroup.value.duplicateItems.filter((item: any) => isDupSelected(activeGroup.value.id, item.file_id)).length;
});

const selectedDeleteBytes = computed(() => {
  if (!activeGroup.value) return 0;
  return activeGroup.value.duplicateItems.reduce((sum: number, item: any) => {
    return isDupSelected(activeGroup.value.id, item.file_id) ? sum + getMediaItemSize(item.file) : sum;
  }, 0);
});

const selectedSimilarCount = computed(() => {
  if (!activeSimilarGroup.value) return 0;
  return activeSimilarGroup.value.items.filter((item: any) =>
    item.is_keep !== 1 && isSimilarSelected(activeSimilarGroup.value.id, item.file_id)
  ).length;
});

const selectedSimilarBytes = computed(() => {
  if (!activeSimilarGroup.value) return 0;
  return activeSimilarGroup.value.items.reduce((sum: number, item: any) =>
    item.is_keep !== 1 && isSimilarSelected(activeSimilarGroup.value.id, item.file_id)
      ? sum + getMediaItemSize(item.file)
      : sum, 0);
});

function getDupSelectedSet(groupId: number): Set<number> {
  const existing = selectedDupIdsByGroup.value.get(groupId);
  if (existing) return existing;
  const set = new Set<number>();
  selectedDupIdsByGroup.value.set(groupId, set);
  return set;
}

const duplicateItemsById = computed(() => new Map<number, any>(rawGroups.value.flatMap((group: any) =>
  (group.items || []).map((item: any) => [Number(item.file_id), item] as [number, any]))));
const similarItemsById = computed(() => new Map<number, any>(similarGroups.value.flatMap((group: any) =>
  (group.items || []).map((item: any) => [Number(item.file_id), item] as [number, any]))));

function canMergePair(group: any) {
  const items = group?.items;
  return items?.length === 2 && items.filter((item: any) => item.is_keep).length === 1
    && items.every((item: any) => item.file?.file_path && !item.is_live_photo_companion
      && !item.raw_pair_primary_id && item.file.media_subtype !== 'raw_jpeg_pair'
      && (!item.file.live_photo_video_id || isApplePhotosPath(item.file.file_path)));
}

function onMerged(ids: number[], other: any, keepId: number) {
  emit('merged', ids, other, keepId);
  if (showBinary.value) {
    if (activeGroup.value) applyDeletedFiles(activeGroup.value.id, ids);
  } else {
    if (activeSimilarGroup.value) applyDeletedSimilarFiles(activeSimilarGroup.value.id, ids, false);
    pruneExactGroupsForDeletedIds(ids);
    void refreshOverview();
  }
}

function canSelectForDeletion(item: any): boolean {
  return item?.can_delete === true && !isOriginalUnavailable(item.file);
}

function isDupSelected(groupId: number, fileId: number) {
  return canSelectForDeletion(duplicateItemsById.value.get(Number(fileId)))
    && getDupSelectedSet(groupId).has(fileId);
}

function getSimilarSelectedSet(groupId: number): Set<number> {
  const existing = selectedSimilarIdsByGroup.value.get(groupId);
  if (existing) return existing;
  const selected = new Set<number>();
  selectedSimilarIdsByGroup.value.set(groupId, selected);
  return selected;
}

function isSimilarSelected(groupId: number, fileId: number) {
  return canSelectForDeletion(similarItemsById.value.get(Number(fileId)))
    && getSimilarSelectedSet(groupId).has(fileId);
}

function selectSimilarDuplicatesByDefault(group: any) {
  const groupId = Number(group?.id || 0);
  if (!groupId || selectedSimilarIdsByGroup.value.has(groupId)) return;
  selectedSimilarIdsByGroup.value.set(
    groupId,
    new Set(
      (group.items || [])
        .filter((item: any) => item.is_keep !== 1 && canSelectForDeletion(item))
        .map((item: any) => Number(item.file_id)),
    ),
  );
}

function toggleSimilarSelected(groupId: number, fileId: number) {
  if (!canSelectForDeletion(similarItemsById.value.get(Number(fileId)))) return;
  const selected = getSimilarSelectedSet(groupId);
  if (selected.has(fileId)) selected.delete(fileId);
  else selected.add(fileId);
}

function isAllSimilarItemsSelected(groupId: number) {
  if (!activeSimilarGroup.value?.items?.length || activeSimilarGroup.value.id !== groupId) return false;
  const unkeptItems = activeSimilarGroup.value.items.filter((item: any) => item.is_keep !== 1 && canSelectForDeletion(item));
  if (unkeptItems.length === 0) return false;
  const selected = getSimilarSelectedSet(groupId);
  return unkeptItems.every((item: any) => selected.has(Number(item.file_id)));
}

function selectAllSimilarItems(group: any) {
  const groupId = Number(group?.id || 0);
  if (!groupId) return;
  const selected = getSimilarSelectedSet(groupId);
  if (isAllSimilarItemsSelected(groupId)) {
    selected.clear();
    return;
  }
  selected.clear();
  for (const item of group.items || []) {
    if (item.is_keep !== 1 && canSelectForDeletion(item)) selected.add(Number(item.file_id));
  }
}

function compareSelectedSimilarPhotos() {
  if (!activeSimilarGroup.value) return;
  const keepItem = activeSimilarGroup.value.items.find((item: any) => item.is_keep === 1);
  if (!keepItem?.file) return;
  const files = [keepItem.file]
    .concat(activeSimilarGroup.value.items
    .filter((item: any) => item.is_keep !== 1 && isSimilarSelected(activeSimilarGroup.value.id, item.file_id))
      .map((item: any) => item.file)
    )
    .filter(Boolean);
  if (files.length >= 2) emit('compare-selected-photos', files);
}

function trashSelectedSimilar(groupId: number) {
  const keptIds = new Set(
    (activeSimilarGroup.value?.items || [])
      .filter((item: any) => item.is_keep === 1)
      .map((item: any) => Number(item.file_id)),
  );
  const fileIds = Array.from(getSimilarSelectedSet(groupId)).filter(fileId => !keptIds.has(fileId) && isSimilarSelected(groupId, fileId));
  if (fileIds.length > 0) emit('trash-selected-similar', String(groupId), fileIds);
}

function keepActionClass(fileId: number) {
  const isActive = Number(props.selectedFileId) === Number(fileId);
  return isActive
    ? 'opacity-100'
    : 'opacity-0 pointer-events-none group-hover/row:opacity-100 group-hover/row:pointer-events-auto focus-visible:opacity-100 focus-visible:pointer-events-auto';
}

function getDedupItemClass(fileId: number, isDuplicateSelected = false, rawPrimaryId?: number) {
  const selectedId = Number(props.selectedFileId);
  const isActive = selectedId === Number(fileId)
    || (config.settings.groupRawJpegPairs && !!rawPrimaryId && selectedId === Number(rawPrimaryId));
  // if (isDuplicateSelected) {
  //   return isActive
  //     ? 'border-error/70 bg-error/10'
  //     : 'border-error/30 hover:bg-error/5';
  // }
  return isActive
    ? 'border-primary/70 bg-primary/10'
    : 'border-base-content/10 hover:bg-primary/5';
}

function toggleDupSelected(groupId: number, fileId: number) {
  if (!canSelectForDeletion(duplicateItemsById.value.get(Number(fileId)))) return;
  const set = getDupSelectedSet(groupId);
  if (set.has(fileId)) set.delete(fileId);
  else set.add(fileId);
}

function handleDuplicateSelection(item: { file_id: number; raw_pair_primary_id?: number }, preview = false) {
  if (preview) emit('preview-file', item.file_id, item.raw_pair_primary_id);
  else emit('select-file', item.file_id, item.raw_pair_primary_id);
}

function handleSimilarSelection(fileId: number, preview = false) {
  emit('select-file', fileId);
  if (preview) emit('preview-file', fileId);
}

let unlistenAlbumAccessChanged: (() => void) | undefined;
let unlistenDuplicatesDeleted: (() => void) | undefined;
const duplicateAccessPending = ref(false);
const hasUnavailableDuplicates = computed(() => rawGroups.value.some((group: any) =>
  (group.items || []).some((item: any) => item.is_keep !== 1 && item.can_delete && isOriginalUnavailable(item.file))));

async function refreshFileAccess(files: any[]) {
  const libraryId = libConfig._libraryId;
  const unique = [...new Map(files.filter(file => file?.file_path && file.album_accessible !== false)
    .map(file => [file.file_path, file])).values()];
  for (let i = 0; i < unique.length; i += 8) {
    await Promise.all(unique.slice(i, i + 8).map(async file => {
      try {
        const available = await checkFileAccessibility(file.file_path);
        if (libraryId === libConfig._libraryId) setFileAccessibility(file.file_path, available);
      } catch { /* Keep the last known state on IPC errors. */ }
    }));
    if (libraryId !== libConfig._libraryId) return;
  }
}

async function hydrateSimilarThumbnails(groups: any[], activeGroupId: number | null) {
  const visibleIds = new Set(
    visibleSimilarGroups.value.map(group => Number(group.id))
  );
  const files = groups.flatMap(group => {
    if (Number(group.id) === activeGroupId) return [group.representative, ...(group.items || []).map((item: any) => item.file)];
    return visibleIds.has(Number(group.id)) ? [group.representative] : [];
  }).filter(Boolean);
  await refreshFileAccess(groups.flatMap(group => Number(group.id) === activeGroupId
    ? (group.items || []).map((item: any) => item.file) : []));
  await Promise.all(files.map(async (file: any) => {
    if (file.thumbnail || !file.file_path) return;
    const thumb = await getFileThumb(
      file.id,
      file.file_path,
      file.file_type || 1,
      file.e_orientation || 0,
      config.settings.thumbnailSize,
      false,
      null,
      file.album_id || 0,
    );
    file.thumbnail = resolveDedupThumbnail(file, thumb);
  }));
}

async function fetchSimilarGroups(append = false) {
  const scopeKey = visualScope.value;
  const offset = append ? similarGroups.value.length : 0;
  let page;
  try { page = await similarListGroups(scopeKey, SIMILAR_SCAN.PAGE_SIZE, offset); }
  catch (error) {
    console.error('fetchSimilarGroups error:', error);
    if (scopeKey === visualScope.value) similarError.value = true;
    return;
  }
  if (scopeKey !== visualScope.value) return;
  similarError.value = false;
  const groups = Array.isArray(page?.items) ? page.items : [];
  similarGroups.value = append ? [...similarGroups.value, ...groups] : groups;
  similarTotalGroups.value = Number(page?.total || 0);
  if (!append) await refreshSimilarOverview(scopeKey);
  if (scopeKey !== visualScope.value) return;
  if (!append) {
    const keepSelected = selectedSimilarGroupId.value !== null
      && similarGroups.value.some((group: any) => Number(group.id) === selectedSimilarGroupId.value);
    selectedSimilarGroupId.value = keepSelected
      ? selectedSimilarGroupId.value
      : (similarGroups.value[0] ? Number(similarGroups.value[0].id) : null);
    const activeGroupToLoad = similarGroups.value.find((group: any) => Number(group.id) === selectedSimilarGroupId.value);
    if (activeGroupToLoad) {
      let detail;
      try { detail = await similarGetGroup(activeGroupToLoad.id, scopeKey); }
      catch (error) {
        console.error('getSimilarGroup error:', error);
        if (scopeKey === visualScope.value) similarError.value = true;
        return;
      }
      if (scopeKey !== visualScope.value) return;
      Object.assign(activeGroupToLoad, detail);
      selectSimilarDuplicatesByDefault(activeGroupToLoad);
    }
  }
  await hydrateSimilarThumbnails(similarGroups.value, selectedSimilarGroupId.value);
}

async function refreshSimilarOverview(scopeKey = visualScope.value) {
  if (!scopeKey) {
    similarPhotoCount.value = 0;
    similarPhotoBytes.value = 0;
    return;
  }
  try {
    const overview = await similarGetOverview(scopeKey);
    if (scopeKey !== visualScope.value) return;
    similarPhotoCount.value = Number(overview?.total_files || 0);
    similarPhotoBytes.value = Number(overview?.total_size || 0);
  } catch (error) {
    console.error('refreshSimilarOverview error:', error);
  }
}

async function loadMoreSimilarGroups(event: Event) {
  const target = event.currentTarget as HTMLElement;
  if (isLoadingMoreSimilarGroups.value || similarGroups.value.length >= similarTotalGroups.value) return;
  if (target.scrollTop + target.clientHeight < target.scrollHeight - 24) return;
  isLoadingMoreSimilarGroups.value = true;
  try { await fetchSimilarGroups(true); }
  finally { isLoadingMoreSimilarGroups.value = false; }
}

function resetSimilarResults() {
  similarGroups.value = [];
  similarTotalGroups.value = 0;
  similarPhotoCount.value = 0;
  similarPhotoBytes.value = 0;
  selectedSimilarIdsByGroup.value.clear();
  selectedSimilarGroupId.value = null;
  similarError.value = false;
}

async function selectSimilarGroup(group: any, emitSelection = true) {
  selectedSimilarGroupId.value = Number(group.id);
  try { Object.assign(group, await similarGetGroup(group.id, visualScope.value)); }
  catch (error) { console.error('getSimilarGroup error:', error); similarError.value = true; return; }
  selectSimilarDuplicatesByDefault(group);
  await hydrateSimilarThumbnails(similarGroups.value, selectedSimilarGroupId.value);
  if (emitSelection && group.representative?.id) emit('select-file', group.representative.id);
}

function selectDuplicateGroup(group: any) {
  selectedGroupId.value = Number(group.id);
  const keepFileId = Number(group.keepItem?.file_id || 0);
  if (keepFileId > 0) {
    emit('select-file', keepFileId, group.keepItem?.raw_pair_primary_id);
  }
}

function scrollSelectedDuplicateGroupIntoView(groupId: number) {
  const container = duplicateGroupsScrollRef.value;
  const item = container?.querySelector<HTMLElement>(`[data-duplicate-group-id="${groupId}"]`);
  if (!container || !item) return;

  const containerRect = container.getBoundingClientRect();
  const itemRect = item.getBoundingClientRect();
  const padding = 4;
  if (itemRect.top < containerRect.top + padding) {
    container.scrollBy({ top: itemRect.top - containerRect.top - padding, behavior: 'smooth' });
  } else if (itemRect.bottom > containerRect.bottom - padding) {
    container.scrollBy({ top: itemRect.bottom - containerRect.bottom + padding, behavior: 'smooth' });
  }
}

async function setKeep(groupId: number, fileId: number, emitSelection = true) {
  await dedupSetKeep(groupId, fileId);
  const groupIndex = rawGroups.value.findIndex((group: any) => Number(group.id) === groupId);
  if (groupIndex < 0) return;

  const group = rawGroups.value[groupIndex];
  const previousKeepId = Number(
    (group.items || []).find((item: any) => Number(item.is_keep) === 1)?.file_id || 0,
  );
  const previousFiles = new Map((group.items || []).map((item: any) => [item.file_id, item.file]));
  let items;
  try {
    const detail = await dedupGetGroupItems(groupId);
    items = detail.map((item: any) => ({
      ...item,
      file: previousFiles.get(item.file_id) || item.file,
    }));
  } catch (error) {
    // The KEEP change already succeeded; fall back to the local state rather
    // than showing a failure, and let the next group reload refresh permissions.
    console.error('Failed to refresh dedup group:', error);
    items = (group.items || []).map((item: any) => ({
      ...item,
      is_keep: Number(item.file_id) === fileId ? 1 : 0,
    }));
  }
  rawGroups.value[groupIndex] = { ...group, items };
  emitDedupStatuses();
  void refreshOverview();

  const selectedIds = getDupSelectedSet(groupId);
  selectedIds.delete(fileId);
  const previousKeep = items.find((item: any) => Number(item.file_id) === previousKeepId);
  if (previousKeepId !== fileId && canSelectForDeletion(previousKeep)) selectedIds.add(previousKeepId);
  if (emitSelection) {
    const keep = items.find((item: any) => Number(item.file_id) === fileId);
    handleDuplicateSelection(keep ?? { file_id: fileId });
  }
}

async function setSimilarKeep(groupId: number, fileId: number, emitSelection = true) {
  const scopeKey = visualScope.value;
  await similarSetKeep(groupId, fileId, scopeKey);
  const detail = await similarGetGroup(groupId, scopeKey);
  if (scopeKey !== visualScope.value) return;
  const groupIndex = similarGroups.value.findIndex((group: any) => Number(group.id) === groupId);
  if (groupIndex < 0) return;

  const group = similarGroups.value[groupIndex];
  const previousKeepId = Number(
    (group.items || []).find((item: any) => Number(item.is_keep) === 1)?.file_id || 0,
  );
  const previousFiles = new Map((group.items || []).map((item: any) => [item.file_id, item.file]));
  const items = (detail.items || []).map((item: any) => ({
    ...item,
    file: previousFiles.get(item.file_id) || item.file,
  }));
  similarGroups.value[groupIndex] = {
    ...group,
    ...detail,
    representative: items.find((item: any) => item.is_keep === 1)?.file || group.representative,
    items,
  };
  // The new keep replaces the old one; the old keep becomes deletable again.
  const selected = getSimilarSelectedSet(groupId);
  selected.delete(fileId);
  if (previousKeepId > 0 && previousKeepId !== fileId) selected.add(previousKeepId);
  if (emitSelection) emit('select-file', fileId);
}

function selectGroupDuplicates(groupId: number, keepFileId: number) {
  const group = duplicateGroups.value.find(g => g.id === groupId);
  if (!group) return;

  const set = getDupSelectedSet(groupId);
  const duplicateIds = group.duplicateItems.filter(canSelectForDeletion).map((item: any) => item.file_id);
  const allSelected = duplicateIds.length > 0 && duplicateIds.every((id: number) => set.has(id));

  if (allSelected) {
    set.clear();
    return;
  }

  set.clear();
  for (const id of duplicateIds) {
    if (id !== keepFileId) set.add(id);
  }
}

function isAllGroupDuplicatesSelected(groupId: number) {
  const group = duplicateGroups.value.find(g => g.id === groupId);
  if (!group || group.duplicateItems.length === 0) return false;
  const set = getDupSelectedSet(groupId);
  const available = group.duplicateItems.filter(canSelectForDeletion);
  return available.length > 0 && available.every((item: any) => set.has(item.file_id));
}

function trashSelectedDuplicates(groupId: number) {
  const ids = Array.from(getDupSelectedSet(groupId).values()).filter(fileId => isDupSelected(groupId, fileId));
  if (ids.length === 0) return;
  emit('trash-selected-duplicates', String(groupId), ids);
}

async function trashAllDuplicates() {
  if (totalDuplicateFileCount.value <= 0 || duplicateAccessPending.value || hasUnavailableDuplicates.value) return;
  const libraryId = libConfig._libraryId;
  duplicateAccessPending.value = true;
  try {
    await refreshFileAccess(rawGroups.value.flatMap((group: any) => (group.items || [])
      .filter((item: any) => item.is_keep !== 1 && item.can_delete).map((item: any) => item.file)));
    if (libraryId !== libConfig._libraryId || hasUnavailableDuplicates.value) return;
    emit('trash-all-duplicates');
  } finally {
    duplicateAccessPending.value = false;
  }
}

function applyDeletedFiles(groupId: number, deletedFileIds: number[]) {
  const groupIndex = rawGroups.value.findIndex((group: any) => Number(group.id) === groupId);
  if (groupIndex < 0 || deletedFileIds.length === 0) return;

  const group = rawGroups.value[groupIndex];
  const oldItems = Array.isArray(group.items) ? group.items : [];
  const deletedIds = new Set(deletedFileIds);
  const remainingItems = oldItems.filter((item: any) => !deletedIds.has(Number(item.file_id)));
  if (remainingItems.length === oldItems.length) return;

  const fileSize = Number(group.file_size || 0);
  const selectedIds = selectedDupIdsByGroup.value.get(groupId);
  for (const fileId of deletedIds) {
    selectedIds?.delete(fileId);
  }

  if (remainingItems.length <= 1) {
    rawGroups.value.splice(groupIndex, 1);
    selectedDupIdsByGroup.value.delete(groupId);
    void refreshOverview();

    if (selectedGroupId.value === groupId) {
      const nextGroup = rawGroups.value[groupIndex] || rawGroups.value[groupIndex - 1];
      selectedGroupId.value = nextGroup ? Number(nextGroup.id) : null;
    }
    emitDedupStatuses();
    return;
  }

  rawGroups.value[groupIndex] = {
    ...group,
    items: remainingItems,
    file_count: remainingItems.length,
    total_size: remainingItems.length * fileSize,
  };
  void refreshOverview();
  emitDedupStatuses();
}

function pruneExactGroupsForDeletedIds(deletedFileIds: number[]) {
  if (!deletedFileIds.length || !rawGroups.value.length) return;
  const deleted = new Set(deletedFileIds.map(Number));
  let changed = false;
  const nextGroups: any[] = [];
  for (const group of rawGroups.value) {
    const oldItems = Array.isArray(group.items) ? group.items : [];
    const remaining = oldItems.filter((item: any) => !deleted.has(Number(item.file_id)));
    if (remaining.length === oldItems.length) {
      nextGroups.push(group);
      continue;
    }
    changed = true;
    const groupId = Number(group.id);
    const selectedIds = selectedDupIdsByGroup.value.get(groupId);
    deleted.forEach(id => selectedIds?.delete(id));
    if (remaining.length <= 1) {
      selectedDupIdsByGroup.value.delete(groupId);
      if (selectedGroupId.value === groupId) selectedGroupId.value = null;
      continue;
    }
    const fileSize = Number(group.file_size || 0);
    nextGroups.push({
      ...group,
      items: remaining,
      file_count: remaining.length,
      total_size: remaining.length * fileSize,
    });
  }
  if (!changed) return;
  rawGroups.value = nextGroups;
  if (selectedGroupId.value === null && rawGroups.value.length > 0) {
    selectedGroupId.value = Number(rawGroups.value[0].id);
  }
  emitDedupStatuses();
}

function applyDeletedSimilarFiles(groupId: number, deletedFileIds: number[], emitSelection = true) {
  if (deletedFileIds.length === 0) return;
  const index = similarGroups.value.findIndex((group: any) => Number(group.id) === groupId);
  if (index < 0) return;
  const deleted = new Set(deletedFileIds.map(Number));
  const group = similarGroups.value[index];
  const items = (group.items || []).filter((item: any) => !deleted.has(Number(item.file_id)));
  const selected = selectedSimilarIdsByGroup.value.get(groupId);
  deleted.forEach(fileId => selected?.delete(fileId));
  void refreshSimilarOverview();
  if (items.length < 2) {
    similarGroups.value.splice(index, 1);
    similarTotalGroups.value = Math.max(0, similarTotalGroups.value - 1);
    if (activeTab.value === 'duplicates') copyCount.value = similarTotalGroups.value;
    selectedSimilarIdsByGroup.value.delete(groupId);
    if (selectedSimilarGroupId.value === groupId) {
      const next = similarGroups.value[index] || similarGroups.value[index - 1];
      selectedSimilarGroupId.value = next ? Number(next.id) : null;
      if (next) void selectSimilarGroup(next, emitSelection);
      else if (similarTotalGroups.value > 0) void fetchSimilarGroups(false);
    }
    return;
  }
  similarGroups.value[index] = { ...group, items, file_count: items.length };
}

function isDedupLivePhoto(item: any): boolean {
  return item.is_live_photo_companion === true || item.file?.media_subtype === 'live_photo';
}

function dedupPairBadge(item: any): string {
  if (isDedupLivePhoto(item)) {
    return t('image_viewer.live');
  }
  if (config.settings.groupRawJpegPairs && item.file?.media_subtype === 'raw_jpeg_pair') {
    return formatRawPairBadge(item.file.live_photo_video_path);
  }
  return '';
}

function formatDedupFolderPath(file: any): string {
  const folderPath = getFolderPath(file?.file_path);
  if (!folderPath) return '';

  const albumId = Number(file?.album_id || 0);
  const albumRoot = albumId ? albumRootPaths.value.get(albumId) || '' : '';
  const albumLabel = file?.album_name || (albumRoot ? getFolderName(albumRoot) : '');
  return formatFolderBreadcrumb(folderPath, albumRoot, albumLabel);
}

async function hydrateAlbumRootPaths(groups: any[]) {
  const albumIds = new Set<number>();
  for (const group of groups || []) {
    for (const item of Array.isArray(group?.items) ? group.items : []) {
      const albumId = Number(item?.file?.album_id || 0);
      if (albumId > 0 && !albumRootPaths.value.has(albumId)) {
        albumIds.add(albumId);
      }
    }
  }

  if (albumIds.size === 0) return;

  const results = await Promise.all(
    Array.from(albumIds).map(async (albumId) => ({
      albumId,
      album: await getAlbum(albumId),
    }))
  );

  for (const { albumId, album } of results) {
    if (album?.path) {
      albumRootPaths.value.set(albumId, album.path);
    }
  }
}

async function hydrateGroupThumbnails(groups: any[], activeGroupId: number | null) {
  await refreshFileAccess(groups.flatMap(group => Number(group.id) === activeGroupId
    ? (group.items || []).map((item: any) => item.file) : []));
  const tasks: Promise<void>[] = [];
  const visibleGroupIds = new Set(
    (groups || []).slice(0, loadedDuplicateGroupCount.value).map((group: any) => Number(group.id))
  );

  for (const group of groups || []) {
    const groupId = Number(group?.id);
    const allItems = Array.isArray(group?.items) ? group.items : [];
    const items = groupId === activeGroupId
      ? allItems
      : visibleGroupIds.has(groupId)
        ? [allItems.find((item: any) => item.is_keep === 1) || allItems[0]].filter(Boolean)
        : [];

    for (const item of items) {
      const file = item?.file;
      if (!file) continue;
      if (file.thumbnail) continue;
      if (!file.file_path) {
        file.thumbnail = thumbnailPlaceholder;
        continue;
      }
      tasks.push((async () => {
        const thumb = await getFileThumb(
          file.id,
          file.file_path,
          file.file_type || 1,
          file.e_orientation || 0,
          config.settings.thumbnailSize,
          false,
          null,
          file.album_id || 0,
        );
        file.thumbnail = resolveDedupThumbnail(file, thumb);
      })());
    }
  }
  await Promise.all(tasks);
}

function resolveDedupThumbnail(file: any, thumb: Parameters<typeof getThumbnailDataUrl>[0]) {
  const size = config.settings.thumbnailSize;
  const version = Number(file.modified_at || 0);
  if (!thumb && !file.cloud_only && !isOriginalUnavailable(file)) {
    return getThumbUrl(file.id, false, size, version) || thumbnailPlaceholder;
  }
  return getThumbnailDataUrl(thumb, thumbnailPlaceholder, false, size, version);
}

let overviewRequestId = 0;

async function refreshOverview() {
  const request = ++overviewRequestId;
  const libraryId = libConfig._libraryId;
  const scopeKey = props.dedupScanKey;
  try {
    const overview = await dedupGetOverview();
    if (!overview || request !== overviewRequestId || libraryId !== libConfig._libraryId
      || scopeKey !== props.dedupScanKey) return;
    totalGroupCount.value = Number(overview.total_groups || 0);
    totalDuplicateFileCount.value = Number(overview.total_files || 0);
    totalReclaimableBytes.value = Number(overview.total_reclaimable_bytes || 0);
    pairMatchIds.value = overview.pair_match_ids || [];
    emitDedupStatuses();
  } catch (error) {
    console.error('refreshOverview error:', error);
  }
}

async function fetchGroups(preferredGroupId: number | null = null) {
  duplicateAccessPending.value = true;
  try {
    const groups = await dedupListGroups(1, 0, 'count_desc', 'all');
    const normalized = Array.isArray(groups) ? groups : [];
    const availableGroupIds = new Set(normalized.map((group: any) => Number(group.id)));
    const nextSelectedGroupId =
      preferredGroupId && availableGroupIds.has(preferredGroupId)
        ? preferredGroupId
        : selectedGroupId.value && availableGroupIds.has(selectedGroupId.value)
          ? selectedGroupId.value
          : normalized.length > 0
            ? Number(normalized[0].id)
            : null;

    loadedDuplicateGroupCount.value = DEDUP_THUMBNAIL_PAGE_SIZE;
    await hydrateAlbumRootPaths(normalized);
    await hydrateGroupThumbnails(normalized, nextSelectedGroupId);
    rawGroups.value = normalized;
    emitDedupStatuses();
    await refreshOverview();

    for (const key of Array.from(selectedDupIdsByGroup.value.keys())) {
      if (!availableGroupIds.has(key)) {
        selectedDupIdsByGroup.value.delete(key);
      }
    }

    // Default-select all duplicate (non-keep) items for newly loaded groups
    for (const group of rawGroups.value) {
      const groupId = Number(group.id);
      if (!selectedDupIdsByGroup.value.has(groupId)) {
        const set = new Set<number>();
        for (const item of (group.items || [])) {
          if (item.is_keep !== 1 && canSelectForDeletion(item)) {
            set.add(Number(item.file_id));
          }
        }
        if (set.size > 0) {
          selectedDupIdsByGroup.value.set(groupId, set);
        }
      }
    }

    selectedGroupId.value = nextSelectedGroupId;
    dedupScanError.value = false;
  } catch (error) {
    console.error('fetchGroups error:', error);
    showDedupScanError();
  } finally {
    duplicateAccessPending.value = false;
  }
}

async function loadMoreDuplicateThumbnails(event: Event) {
  const target = event.currentTarget as HTMLElement;
  const hasMore = loadedDuplicateGroupCount.value < duplicateGroups.value.length;
  const isAtBottom = target.scrollTop + target.clientHeight >= target.scrollHeight - 24;
  if (!hasMore || !isAtBottom || isLoadingMoreDuplicateThumbnails.value) return;

  isLoadingMoreDuplicateThumbnails.value = true;
  loadedDuplicateGroupCount.value = Math.min(
    duplicateGroups.value.length,
    loadedDuplicateGroupCount.value + DEDUP_THUMBNAIL_PAGE_SIZE,
  );
  try {
    await nextTick();
    await hydrateGroupThumbnails(rawGroups.value, selectedGroupId.value);
  } finally {
    isLoadingMoreDuplicateThumbnails.value = false;
  }
}

function startDraggingDuplicateSplitter(event: PointerEvent) {
  (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  isDraggingDuplicateSplitter.value = true;
  document.addEventListener('pointermove', handleDuplicateSplitterMouseMove);
  document.addEventListener('pointerup', stopDraggingDuplicateSplitter);
  document.addEventListener('pointercancel', stopDraggingDuplicateSplitter);
}

function handleDuplicateSplitterMouseMove(event: PointerEvent) {
  const container = !showBinary.value
    ? similarSplitPaneRef.value
    : dedupSplitPaneRef.value;
  if (!isDraggingDuplicateSplitter.value || !container) return;
  const rect = container.getBoundingClientRect();
  const nextHeight = ((event.clientY - rect.top) / rect.height) * 100;
  config.dedup.duplicateSetsHeight = Math.max(20, Math.min(nextHeight, 80));
}

function stopDraggingDuplicateSplitter() {
  isDraggingDuplicateSplitter.value = false;
  document.removeEventListener('pointermove', handleDuplicateSplitterMouseMove);
  document.removeEventListener('pointerup', stopDraggingDuplicateSplitter);
  document.removeEventListener('pointercancel', stopDraggingDuplicateSplitter);
}

function showDedupScanError() {
  dedupScanError.value = true;
  isDedupLoading.value = false;
  similarLoading.value = false;
}

// Only hydrate review rows while visible. The background job persists both
// lists even if the user stays in Folders throughout an import.
async function loadReview() {
  if (!props.panelOpen || isDedupLoading.value || similarLoading.value || dedupScanError.value) return;
  if (showBinary.value) await fetchGroups();
  else await fetchSimilarGroups();
}

async function settled(status: () => Promise<any>, current: () => boolean, visual = false) {
  let value = await status();
  while (current() && (value.isScanning || value.state === 'running')) {
    if (visual) similarStatus.value = value;
    await new Promise(resolve => setTimeout(resolve, 500));
    value = await status();
  }
  return value;
}

async function hydrateStoredSummary(key: string, current: () => boolean) {
  const [overview, copies] = await Promise.all([
    dedupGetOverview(),
    similarListGroups(key + '|exact', 1, 0),
  ]);
  if (!current() || props.similarScanKey !== key) return;
  copyCount.value = Number(copies?.total || 0);
  if (overview) {
    totalGroupCount.value = Number(overview.total_groups || 0);
    totalDuplicateFileCount.value = Number(overview.total_files || 0);
    totalReclaimableBytes.value = Number(overview.total_reclaimable_bytes || 0);
    pairMatchIds.value = overview.pair_match_ids || [];
  } else {
    totalGroupCount.value = 0;
    totalDuplicateFileCount.value = 0;
    totalReclaimableBytes.value = 0;
    pairMatchIds.value = [];
  }
  hasStoredResults.value = true;
  loadedScopeKey.value = key;
  dedupScanError.value = false;
  similarError.value = false;
  isDedupLoading.value = false;
  similarLoading.value = false;
  emitDedupStatuses();
}

let forceRescan = false;

const sync = duplicateSync(async (current: () => boolean) => {
  const key = props.similarScanKey;
  if (!key) return;
  const shouldRescan = forceRescan;
  forceRescan = false;
  const sameScope = loadedScopeKey.value === key && hasStoredResults.value;

  if (!shouldRescan) {
    await settled(dedupGetScanStatus, current);
    await settled(similarGetScanStatus, current);
    if (!current() || props.similarScanKey !== key) return;
    if (await similarHasScan(key)) {
      await hydrateStoredSummary(key, current);
      if (!current() || props.similarScanKey !== key) return;
      await loadReview();
      return;
    }
  }

  const background = sameScope;
  if (background) {
    isBackgroundScanning.value = true;
  } else {
    isDedupLoading.value = true;
    dedupScanError.value = false;
    similarLoading.value = false;
    selectedDupIdsByGroup.value.clear();
    rawGroups.value = [];
    pairMatchIds.value = [];
    emitDedupStatuses();
    selectedGroupId.value = null;
    resetSimilarResults();
    copyCount.value = 0;
  }
  try {
    await settled(dedupGetScanStatus, current);
    await settled(similarGetScanStatus, current);
    if (!current() || props.similarScanKey !== key) return;
    await dedupStartScan(props.dedupQueryParams, null, null, keepRules.value);
    const binary = await settled(dedupGetScanStatus, current);
    if (!current() || props.similarScanKey !== key) return;
    if (binary.state !== 'finished') throw new Error('Duplicate scan failed');
    if (!background) {
      skippedCloudOnlyCount.value = Number(binary.skipped || 0);
      totalGroupCount.value = Number(binary.groups || 0);
      similarLoading.value = true;
      similarStatus.value = { phase: 'preparing', current: 0, total: 0 };
    }
    await similarStartScan(key, 0, props.similarityThreshold, props.dedupQueryParams, null, null, keepRules.value);
    const visual = await settled(similarGetScanStatus, current, !background);
    if (!current() || props.similarScanKey !== key) return;
    if (visual.state !== 'finished' || visual.scopeKey !== key) throw new Error('Visual scan failed');
    const copies = await similarListGroups(key + '|exact', 1, 0);
    if (!current() || props.similarScanKey !== key) return;
    skippedCloudOnlyCount.value = Number(binary.skipped || 0);
    copyCount.value = Number(copies.total || 0);
    totalGroupCount.value = Number(binary.groups || 0);
    hasStoredResults.value = true;
    loadedScopeKey.value = key;
    dedupScanError.value = false;
    similarError.value = false;
    isDedupLoading.value = false;
    similarLoading.value = false;
    await refreshOverview();
    if (!current() || props.similarScanKey !== key) return;
    await loadReview();
  } finally {
    isBackgroundScanning.value = false;
  }
}, (error: unknown) => {
  console.error('Duplicate sync failed', error);
  if (!hasStoredResults.value) showDedupScanError();
});

function ensureLoaded() {
  void sync.refresh();
}

function rescan() {
  forceRescan = true;
  void sync.refresh();
}

async function handleDuplicatesDeleted(payload: {
  libraryId?: string;
  fileIds?: number[];
  affectedExact?: boolean;
  affectedSimilar?: boolean;
}) {
  if (!payload || (payload.libraryId && payload.libraryId !== libConfig._libraryId)) return;
  if (!payload.affectedExact && !payload.affectedSimilar) return;
  if (!hasStoredResults.value) return;
  const key = props.similarScanKey;
  if (payload.affectedExact) {
    if (props.panelOpen && showBinary.value) {
      await fetchGroups();
    } else {
      await refreshOverview();
    }
  }
  if (payload.affectedSimilar) {
    if (key !== props.similarScanKey) return;
    try {
      const copies = await similarListGroups(key + '|exact', 1, 0);
      if (key !== props.similarScanKey) return;
      copyCount.value = Number(copies?.total || 0);
    } catch (error) {
      console.error('Failed to refresh copy count after deletion:', error);
    }
    if (props.panelOpen && !showBinary.value) {
      await fetchSimilarGroups(false);
    }
  }
}

watch(() => props.similarScanKey, () => {
  hasStoredResults.value = false;
  loadedScopeKey.value = '';
  ensureLoaded();
});
watch(() => props.refreshTick, () => {
  rescan();
});
watch([() => props.panelOpen, activeTab, showBinary], () => {
  resetSimilarResults();
  void loadReview();
});

watch(selectedGroupId, async (groupId, prevGroupId) => {
  if (!groupId || groupId === prevGroupId) return;
  await nextTick();
  scrollSelectedDuplicateGroupIntoView(groupId);
  await hydrateGroupThumbnails(rawGroups.value, groupId);
  if (selectedGroupId.value !== groupId || !props.panelOpen || !showBinary.value) return;
  const group = duplicateGroups.value.find((item: any) => item.id === groupId);
  const keepId = group?.keepItem?.file_id;
  if (keepId) {
    emit('select-file', keepId);
  }
});

watch(selectedSimilarGroupId, async (groupId, prevGroupId) => {
  if (!groupId || groupId === prevGroupId) return;
  await hydrateSimilarThumbnails(similarGroups.value, groupId);
});

onMounted(async () => {
  unlistenAlbumAccessChanged = await listen('album-accessibility-changed', async (event: any) => {
    const { libraryId, albumId, available } = event.payload || {};
    if (libraryId !== libConfig._libraryId) return;
    for (const group of [...rawGroups.value, ...similarGroups.value]) {
      for (const file of [group.representative, ...(group.items || []).map((item: any) => item.file)]) {
        if (file && Number(file.album_id) === Number(albumId)) file.album_accessible = available;
      }
    }
    if (activeTab.value === 'similar' || !showBinary.value) {
      await hydrateSimilarThumbnails(similarGroups.value, selectedSimilarGroupId.value);
    } else {
      await hydrateGroupThumbnails(rawGroups.value, selectedGroupId.value);
    }
  });
  unlistenDuplicatesDeleted = await listen('duplicates-deleted', (event: any) => {
    void handleDuplicatesDeleted(event.payload);
  });
  ensureLoaded();
});

onUnmounted(() => {
  sync.stop();
  unlistenAlbumAccessChanged?.();
  unlistenDuplicatesDeleted?.();
  stopDraggingDuplicateSplitter();
});

defineExpose({
  applyDeletedFiles,
  applyDeletedSimilarFiles,
  refreshGroups: fetchGroups,
});
</script>
