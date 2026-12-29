<template>
  <div class="w-full h-full rounded-box bg-base-200 flex flex-col overflow-hidden">
    <!-- Header & Close -->
    <div class="my-2 px-2 flex items-center w-full shrink-0">
      <div class="flex-1 pl-1">
        <span class="text-sm font-semibold text-primary/70">
          {{ $t('file_info.title') }}
        </span>
      </div>
      <div class="flex items-center gap-1">
        <TButton
          :icon="showDelayedLoading ? LoadingIcon : IconRefresh"
          :tooltip="$t(showDelayedLoading ? 'tooltip.loading' : 'toolbar.tooltip.refresh')"
          :buttonSize="'small'"
          :disabled="!fileInfo || fileInfoBusy"
          @click.stop="refreshInfo"
        />
        <TButton :icon="IconAdjustments" :tooltip="$t('file_info.customize_fields')" :buttonSize="'small'" @click.stop="showFieldSettings = true" />
        <TButton
          :icon="IconClose"
          :tooltip="$t('msgbox.close')"
          :buttonSize="'small'"
          @click.stop="$emit('close')"
        />
      </div>
    </div>

    <FileInfoFieldsDialog v-if="showFieldSettings" @cancel="showFieldSettings = false" />
    <EditLocationDialog v-if="showLocationEditor && fileInfo" :files="[fileInfo]" @saved="onLocationSaved" @cancel="showLocationEditor = false" />

    <!-- Info Content -->
    <div v-if="fileInfo" :class="{ invisible: !infoReady && (!hasDisplayedInfo || showDelayedLoading) }" :inert="!infoReady || undefined" :aria-hidden="!infoReady || undefined" class="mb-2 px-2 flex-1 overflow-y-auto overflow-x-hidden flex flex-col [overflow-anchor:none]">

      <div v-memo="[renderInfoRevision(), tagsExpanded, focusTagId, metadataEdit, metadataDraft, savingMetadata]" class="contents">
      <!-- Preview Section -->
      <div class="group/thumbnail shrink-0 border-t border-base-content/5 px-1 py-3">
        <div
          class="flex items-center gap-1 cursor-pointer text-base-content/70 hover:text-base-content transition-all duration-200 ease-in-out"
          @click.stop="togglePreview"
        >
          <IconRight
            class="w-3 h-3 transition-transform duration-200"
            :class="{ 'rotate-90': showPreviewPanel }"
            @click.stop="togglePreview"
          />
          <span class="py-1 font-bold mr-auto uppercase text-xs tracking-wide text-base-content/30">
            {{ $t('file_info.preview') }}
          </span>
          <button v-if="showPreviewPanel && isVideoFile" type="button"
            class="tab h-6 text-xs shrink-0 hover:text-primary cursor-pointer disabled:opacity-40 disabled:cursor-wait"
            :disabled="!canChangeThumbnail || changingThumbnail || fileInfoBusy || !changeThumbnail || isOriginalUnavailable(fileInfo)"
            :aria-busy="changingThumbnail"
            @click.stop="changePreviewThumbnail"
          >{{ $t('file_info.change_thumbnail') }}{{ changingThumbnail ? '…' : '' }}</button>
          <div v-else-if="showPreviewPanel" role="tablist" class="tabs tabs-xs shrink-0">
            <button
              role="tab"
              :class="['tab', !isHistogramPreview ? 'tab-active text-primary' : '']"
              @click.stop="setPreviewMode('thumbnail')"
            >{{ $t('file_info.thumbnail') }}</button>
            <button
              v-if="canShowHistogram"
              role="tab"
              :class="['tab', isHistogramPreview ? 'tab-active text-primary' : '']"
              @click.stop="setPreviewMode('histogram')"
            >{{ $t('file_info.histogram') }}</button>
          </div>
        </div>

        <div class="shrink-0">
          <div v-if="showPreviewPanel" class="pt-3 overflow-hidden">
            <div
              v-if="!isHistogramPreview"
              class="relative w-full overflow-hidden rounded-box border border-base-content/5 shadow-sm transition-[padding-top] duration-200 ease-out"
              :style="{ paddingTop: `${75 * previewScale}%` }"
              @pointerenter="playVideoPreviewOnHover"
              @pointerleave="stopPreviewVideo"
            >
              <span v-if="previewFormatLabel" class="thumb-badge pointer-events-none absolute right-1.5 top-1.5 z-20">
                <IconLivePhoto v-if="isLivePhoto || isMotionPhoto" class="h-3.5 w-3.5 shrink-0" />
                <IconVideo v-else-if="isVideoFile" class="h-3.5 w-3.5 shrink-0" />
                {{ previewFormatLabel }}
              </span>
              <div
                class="absolute top-2 left-2 flex bg-base-100/30 hover:bg-base-100/70 rounded-box z-20 cursor-pointer opacity-0 pointer-events-none transition-opacity duration-150 group-hover/thumbnail:opacity-100 group-hover/thumbnail:pointer-events-auto"
              >
                <TButton
                  :icon="IconZoomOut"
                  :tooltip="$t('map.zoom_out')"
                  :disabled="previewScale <= previewScaleOptions[previewScaleOptions.length - 1]"
                  @click.stop="decreasePreviewScale"
                />
                <TButton
                  :icon="IconZoomIn"
                  :tooltip="$t('map.zoom_in')"
                  :disabled="previewScale >= previewScaleOptions[0]"
                  @click.stop="increasePreviewScale"
                />
              </div>
              <div class="absolute" :style="previewContentStyle">
                <ImageNavigator
                  v-if="hasPreviewNavigator"
                  class="h-full w-full"
                  :source="fileInfo.thumbnail"
                  :viewport="navigatorViewport"
                  :sharpness="config.settings.navigatorSharpnessGrid"
                  @navigate="emit('navigator-navigate', $event)"
                  @zoom="emit('navigator-zoom', $event)"
                  @toggle-fit="emit('navigator-toggle-fit')"
                />
                <img
                  v-else-if="fileInfo?.thumbnail"
                  :src="fileInfo.thumbnail"
                  @load="onPreviewImageLoad"
                  class="h-full w-full object-contain"
                  :style="previewImageStyle"
                  draggable="false"
                />
                <video
                  v-if="showVideoPreview"
                  ref="previewVideoRef"
                  class="pointer-events-none absolute inset-0 h-full w-full object-contain"
                  :class="isVideoPreviewReady ? 'opacity-100' : 'opacity-0'"
                  :style="previewImageStyle"
                  :poster="fileInfo?.thumbnail"
                  muted
                  autoplay
                  loop
                  playsinline
                  preload="metadata"
                  @canplay="isVideoPreviewReady = true"
                  @playing="isVideoPreviewReady = true"
                  @error="stopPreviewVideo"
                ></video> 
                <div v-if="!fileInfo?.thumbnail && !showVideoPreview" class="flex h-full w-full items-center justify-center bg-base-content/5">
                  <component
                    :is="fileInfo?.file_type === 2 ? IconVideo : IconPhoto"
                    class="w-10 h-10 text-base-content/30"
                  />
                </div>
              </div>
            </div>
            <div v-else class="rounded-box border border-base-content/5 bg-base-300/30 p-3 shadow-sm">
              <ImageHistogram :source="fileInfo?.thumbnail || ''" />
            </div>
          </div>
        </div>
      </div>

      <div class="shrink-0 border-t border-base-content/5 px-1 py-3">
        <div class="flex items-center gap-2">
        <button type="button" class="flex w-full items-center gap-1 cursor-pointer text-base-content/70 hover:text-base-content" :aria-expanded="showOrganizationPanel" @click="toggleOrganization">
          <IconRight class="w-3 h-3 transition-transform duration-200" :class="{ 'rotate-90': showOrganizationPanel }" />
          <span class="font-bold uppercase text-xs tracking-wide text-base-content/30">{{ $t('file_info.organization') }}</span>
        </button>
          <TButton :icon="IconEdit" :disabled="!editableMetadataFields.some(field => fieldVisible(`organization.${field.key}`))" :tooltip="$t('file_info.edit_metadata')" :shortcut="getShortcutLabel('meta.edit')" button-size="small" @click.stop="emit('editMetadata', 'e_title')" />
        </div>
        <div class="shrink-0">
          <div v-if="showOrganizationPanel" class="pt-3 space-y-1.5">
            <FavoriteControl class="pl-4"
              :favorite="Boolean(fileInfo?.is_favorite)"
              @favorite="emit('toggleFavorite')"
            />

            <!-- Tags -->
            <div class="pl-4 flex items-center min-h-8 gap-1">
              <div class="text-[12px] text-base-content/70 flex flex-wrap gap-1 flex-1 min-w-0">
                <button v-for="tag in displayTags" :key="tag.id" type="button"
                  class="badge badge-sm badge-outline max-w-full min-w-0 border-base-content/5 bg-base-content/5 font-medium text-base-content/70 hover:text-base-content cursor-pointer"
                  :title="tag.path || tag.name" @click.stop="emit('navigateMetadata', { type: 'tag', tagId: tag.id, name: tag.path || tag.name })"><span class="min-w-0 truncate">{{ tag.name }}</span></button>
                <button type="button"
                  class="badge badge-sm badge-outline max-w-full min-w-0 border-base-content/5 bg-base-content/5 font-medium text-base-content/70 hover:text-base-content cursor-pointer gap-1"
                  @click.stop="openTags()"><IconAdd class="size-3 shrink-0" /><span class="min-w-0 truncate">{{ $t('assign_tags.title') }}</span></button>
              </div>
            </div>
            <AssignTagsPanel v-if="tagsExpanded"
              :file-ids="fileInfo?.id ? [Number(fileInfo.id)] : []" :focus-tag-id="focusTagId"
              @close="tagsExpanded = false" @changed="(states, context) => emit('tagStatesChanged', states, context)" />


          <div class="pl-4 grid grid-cols-[84px_minmax(0,1fr)] gap-y-1.5 gap-x-4 text-xs">
            <!-- Collections -->
            <template v-if="fileCollections.length">
              <div class="flex items-center text-[11px] text-base-content/30 min-h-6 py-1.5">{{ $t('collection.title') }}</div>
              <div class="group/field flex items-center min-h-6 gap-1">
                <div class="flex items-center min-h-6 gap-x-3 gap-y-1 flex-wrap flex-1 min-w-0">
                  <button
                    v-for="collection in fileCollections"
                    :key="collection.id"
                    type="button"
                    class="inline-flex items-center gap-1 text-[12px] font-medium text-base-content/70 transition-colors hover:text-base-content cursor-pointer"
                    @click.stop="emit('quickEditCollection')"
                  >
                    <component :is="collectionKindIcon(collection.kind)" class="h-4 w-4 shrink-0" />
                    {{ collection.name }}
                  </button>
                </div>
              </div>
            </template>

            <!-- Artists: who is performing in this photo/video (per file, not per event) -->
            <div class="flex items-center text-[11px] text-base-content/30 min-h-6 py-1.5">{{ $t('artist.title') }}</div>
            <div class="flex items-center min-h-6 gap-x-2.5 gap-y-1.5 flex-wrap">
              <span v-for="artist in fileArtists" :key="artist.id" class="group inline-flex items-center gap-1 text-[12px] font-medium">
                <button
                  type="button"
                  class="inline-flex items-center gap-1 text-base-content/70 transition-colors hover:text-base-content cursor-pointer"
                  @click.stop="emit('navigateMetadata', { type: 'artist', artistId: artist.id, name: artist.name })"
                >
                  <IconMicrophone class="h-4 w-4 shrink-0" />
                  {{ artist.name }}
                </button>
                <button
                  type="button"
                  class="p-0.5 rounded text-base-content/30 hover:text-base-content/80 opacity-0 group-hover:opacity-100 focus:opacity-100 transition-opacity cursor-pointer"
                  :title="$t('artist.remove')"
                  @click.stop="removeFileArtist(artist)"
                >
                  <IconClose class="w-3 h-3" />
                </button>
              </span>
              <input
                v-if="addingArtist"
                ref="artistInputRef"
                v-model="artistDraft"
                list="file-info-artist-options"
                class="input input-xs w-36 text-[12px]"
                :placeholder="$t('artist.placeholder')"
                maxlength="255"
                @click.stop
                @keydown.stop
                @keydown.enter.prevent="commitArtist"
                @keydown.escape.prevent="cancelArtist"
                @blur="commitArtist"
              />
              <datalist id="file-info-artist-options">
                <option v-for="name in artistSuggestions" :key="name" :value="name" />
              </datalist>
              <button
                v-if="!addingArtist"
                type="button"
                class="badge badge-sm badge-outline max-w-full min-w-0 border-base-content/10 bg-base-content/5 font-medium text-base-content/65 hover:text-base-content cursor-pointer gap-1"
                @click.stop="startAddArtist"
              >
                <IconAdd class="size-3 shrink-0" />
                <span class="min-w-0 truncate">{{ $t('artist.add') }}</span>
              </button>
            </div>

            <!-- People / Pets: one chip per detected/manual face; edit to confirm, rename, dismiss, or add manually -->
            <template v-if="config.settings.face.enabled && [1, 2, 3].includes(Number(fileInfo?.file_type))">
              <div class="flex items-center text-[11px] text-base-content/30 min-h-6 py-1.5">{{ $t(fileFacesSectionLabelKey) }}</div>
              <div class="flex items-center min-h-6 gap-x-2.5 gap-y-1.5 flex-wrap">
                <span
                  v-for="face in fileFaces"
                  :key="face.id"
                  class="group inline-flex items-center gap-1.5 text-[12px] font-medium"
                >
                  <button
                    type="button"
                    class="inline-flex items-center gap-1.5 transition-colors cursor-pointer"
                    :class="face.person_id ? 'text-base-content/70 hover:text-base-content' : 'text-base-content/40 italic hover:text-base-content/70'"
                    :title="face.person_id ? undefined : $t('menu.person.assign_dialog_title')"
                    @click.stop="face.person_id ? navigatePerson({ id: face.person_id, name: face.person_name || '', kind: face.kind === 'pet' ? 'pet' : 'person' }) : openAssignFace(face)"
                  >
                    <span class="w-5 h-5 rounded-full overflow-hidden bg-base-300/70 ring-1 ring-base-content/5 shrink-0 flex items-center justify-center">
                      <img
                        v-if="face.thumbnail"
                        :src="'data:image/jpeg;base64,' + face.thumbnail"
                        class="w-full h-full object-cover"
                        draggable="false"
                      />
                      <IconPerson v-else class="w-3.5 h-3.5 text-base-content/30" />
                    </span>
                    {{ face.person_id ? (face.person_name || face.person_id) : $t(face.kind === 'pet' ? 'menu.person.unknown_pet' : 'menu.person.unknown_face') }}
                  </button>
                  <button
                    type="button"
                    class="p-0.5 rounded text-base-content/30 hover:text-base-content/80 opacity-0 group-hover:opacity-100 focus:opacity-100 transition-opacity cursor-pointer"
                    :title="$t(face.kind === 'pet' ? 'menu.person.edit_pet' : 'menu.person.edit_face')"
                    @click.stop="openAssignFace(face)"
                  >
                    <IconEdit class="w-3 h-3" />
                  </button>
                </span>
                <button
                  type="button"
                  class="badge badge-sm badge-outline max-w-full min-w-0 border-base-content/10 bg-base-content/5 font-medium text-base-content/65 hover:text-base-content cursor-pointer gap-1"
                  :title="$t('menu.person.add_person_or_pet')"
                  @click.stop="openAddManualFace"
                >
                  <IconAdd class="size-3 shrink-0" />
                  <span class="min-w-0 truncate">{{ $t('menu.person.add_short') }}</span>
                </button>
                <button
                  type="button"
                  class="badge badge-sm badge-outline max-w-full min-w-0 border-base-content/10 bg-base-content/5 font-medium text-base-content/65 hover:text-base-content cursor-pointer gap-1 disabled:opacity-50"
                  :disabled="isScanningFaces"
                  :title="$t(isVideoFile ? 'menu.person.scan_video_tooltip' : 'menu.person.scan_photo_tooltip')"
                  @click.stop="handleScanFileFaces"
                >
                  <span v-if="isScanningFaces" class="loading loading-spinner loading-xs size-3!"></span>
                  <IconRefresh v-else class="size-3 shrink-0" />
                  <span class="min-w-0 truncate">{{ isScanningFaces ? $t('menu.person.scan_photo_scanning') : $t(isVideoFile ? 'menu.person.scan_video' : 'menu.person.scan_photo') }}</span>
                </button>
              </div>
            </template>

            <!-- Metadata -->
            <template v-for="field in organizationMetadata" :key="field.key">
              <div class="text-[11px] text-base-content/30 min-h-6 py-1">{{ $t(field.label) }}</div>
              <component v-if="metadataEdit?.key === field.key" :is="['comments', 'e_artist'].includes(field.key) ? 'textarea' : 'input'"
                :ref="setMetadataInput" :value="metadataDraft" :placeholder="$t('file_info.add_metadata', { field: $t(field.label) })" @input="metadataDraft = $event.target.value"
                class="text-[12px] text-base-content input input-xs input-bordered p-1 leading-6 w-full min-w-0 resize-none"
                :class="['comments', 'e_artist'].includes(field.key) ? 'h-12' : 'h-6'"
                @blur="saveInlineMetadata" @keydown.stop="handleInlineMetadataKeydown" @click.stop />
              <button v-else type="button" class="min-h-6 py-1 text-left text-[12px] text-base-content/70 whitespace-pre-wrap wrap-break-word cursor-pointer hover:text-base-content"
                :disabled="savingMetadata || fileInfoBusy" @click.stop="startInlineMetadata(field.key)"><span :class="{ 'text-base-content/30': !field.value }">{{ field.value || $t('file_info.add_metadata', { field: $t(field.label) }) }}</span></button>
            </template>

          </div>
          </div>
        </div>
      </div>

      <!-- File Info Section -->
      <div v-if="hasFileInfo" class="group/general shrink-0 border-t border-base-content/5 px-1 py-3">

        <div class="flex items-center gap-1 cursor-pointer text-base-content/70 hover:text-base-content transition-all duration-200 ease-in-out" 
          @click.stop="toggleBasicInfo"
        >
          <IconRight
            class="w-3 h-3 transition-transform duration-200"
            :class="{ 'rotate-90': showBasicInfoPanel }"
            @click.stop="toggleBasicInfo"
          />
          <span class="py-1 font-bold mr-auto uppercase text-xs tracking-wide text-base-content/30">{{ $t('file_info.file') }}</span>
          <div v-if="showBasicInfoPanel && hasFileCompanion" role="tablist" class="tabs tabs-xs shrink-0">
            <button
              role="tab"
              :class="['tab', generalInfoTab === 'primary' ? 'tab-active text-primary' : '']"
              @click.stop="generalInfoTab = 'primary'"
            >{{ primaryFileLabel }}</button>
            <button
              role="tab"
              :class="['tab', generalInfoTab === 'companion' ? 'tab-active text-primary' : '']"
              :disabled="!hasFileCompanion"
              @click.stop="selectFileCompanionTab"
            >{{ isLivePhoto ? 'MOV' : rawJpegCompanionLabel }}</button>
          </div>
        </div>

        <div class="shrink-0">
          <div v-if="showBasicInfoPanel" class="pt-3 overflow-hidden">
            <div class="pl-4 grid grid-cols-[84px_minmax(0,1fr)] gap-y-1.5 gap-x-4 text-xs">
            <template v-if="displayField('file.name', generalFileInfo?.name)">
            <!-- Name -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.name') }}</div>
            <div class="group/field flex items-center gap-1">
              <div
                v-if="canRenameGeneralFile && isRenaming"
                class="flex items-center w-full min-w-0"
              >
                <input
                  ref="renameInputRef"
                  v-model="renamingName"
                  class="text-[12px] text-base-content input input-xs input-bordered p-1 h-6 leading-6 w-full min-w-0"
                  @blur="finishRename"
                  @keydown.enter.stop.prevent="finishRename"
                  @keydown.esc.stop.prevent="cancelRename"
                  @click.stop
                />
                <span
                  v-if="renamingExt"
                  class="ml-1 text-[12px] text-base-content/70 whitespace-nowrap"
                >.{{ renamingExt }}</span>
              </div>
              <template v-else>
                <span
                  class="flex flex-1 min-w-0 items-center gap-1 text-[12px] font-medium text-base-content/70"
                  :class="{ 'cursor-text hover:text-base-content': canRenameGeneralFile }"
                  @click.stop="startRename"
                >
                  <span class="min-w-0 break-all">{{ generalFileInfo?.name }}</span>
                  <span
                    v-if="generalFileInfo?.cloud_only"
                    class="shrink-0 text-base-content/50"
                    :title="t('offline.cloud_only')"
                    :aria-label="t('offline.cloud_only')"
                    role="img"
                  >
                    <IconCloud class="size-3.5" aria-hidden="true" />
                  </span>
                  <span
                    v-else-if="generalFileUnavailable"
                    class="shrink-0 text-warning/70"
                    :title="t('offline.original_unavailable')"
                    :aria-label="t('offline.original_unavailable')"
                    role="img"
                  >
                    <IconExclamation class="size-3.5" aria-hidden="true" />
                  </span>
                  <span v-if="videoDurationBadge" class="shrink-0 whitespace-nowrap rounded bg-base-content/10 px-1 text-[10px] font-medium">
                    {{ videoDurationBadge }}
                  </span>
                </span>
                <button
                  type="button"
                  class="shrink-0 p-1 cursor-pointer hover:text-primary"
                  :title="`${t('file_info.copy_path')} (${getShortcutLabel('file.copyPath')})`"
                  :aria-label="t('file_info.copy_path')"
                  @click.stop="copyInfoFilePath"
                >
                  <IconCopy class="size-3.5" />
                </button>
              </template>
            </div>
            </template>

            <template v-if="displayField('file.folder', generalFolderBreadcrumbs.length ? 'folder' : '')">
            <!-- Path -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.folder') }}</div>
            <Breadcrumb
              :icon="IconFolder"
              :items="generalFolderBreadcrumbs"
              @navigate="(path: string) => emit('navigateFolder', path)"
            />
            </template>

            <template v-if="displayField('file.album_name', generalFileInfo?.album_name)">
            <!-- Album -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.album_name') }}</div>
            <div class="flex items-center min-w-0 text-[12px] text-base-content/70 break-all">{{ generalFileInfo?.album_name }}</div>
            </template>

            <template v-if="displayField('file.size', generalFileInfo?.size)">
            <!-- Size -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.size') }}</div>
            <div class="flex items-center text-[12px] text-base-content/70">{{ generalFileInfo?.size != null ? formatFileSize(generalFileInfo.size) : '' }}</div>
            </template>

            <template v-if="displayField('file.dimension', generalFileInfo?.width && generalFileInfo?.height ? 'dimension' : '')">
            <!-- Dimension -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.dimension') }}</div>
            <div class="flex items-center text-[12px] text-base-content/70">{{ generalFileInfo?.width && generalFileInfo?.height ? formatDimensionText(generalFileInfo.width, generalFileInfo.height, true) : '' }}<span v-if="generalFileInfo?.width && generalFileInfo?.height && normalizedRotate" class="ml-1">· {{ normalizedRotate }}°</span></div>
            </template>

            <template v-for="row in imageDetailRows" :key="row.key">
              <div class="text-[11px] text-base-content/30 min-h-6 py-1">{{ row.label }}</div>
              <div class="min-h-6 text-[12px] text-base-content/70 wrap-break-word py-1">{{ row.value }}</div>
            </template>


            <div class="col-span-2">
              <div class="grid grid-cols-[84px_1fr] gap-y-1.5 gap-x-4">
                <template v-if="displayField('file.created_at', generalFileInfo?.created_at)">
                <!-- Created At -->
                <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.created_at') }}</div>
                <div class="flex items-center text-[12px] text-base-content/70">{{ generalFileInfo?.created_at != null ? formatTimestamp(generalFileInfo.created_at, 'date_time') : '' }}</div>
                </template>

                <template v-if="displayField('file.modified_at', generalFileInfo?.modified_at)">
                <!-- Modified At -->
                <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.modified_at') }}</div>
                <div class="flex items-center text-[12px] text-base-content/70">{{ generalFileInfo?.modified_at != null ? formatTimestamp(generalFileInfo.modified_at, 'date_time') : '' }}</div>
                </template>

                <!-- Last Scan -->
                <template v-if="displayField('file.last_scan_time', generalFileInfo?.last_scan_time > 0 ? generalFileInfo.last_scan_time : '')">
                  <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.last_scan_time') }}</div>
                  <div class="flex min-h-6 items-center gap-2">
                    <!-- <span class="text-[12px] text-base-content/70">{{ formatTimestamp(fileInfo.last_scan_time / 1000, 'date_time') }}</span> -->
                    <span class="text-[11px] text-base-content/30">{{ generalFileInfo?.last_scan_time > 0 ? formatRelativeTime(generalFileInfo.last_scan_time / 1000, $t) : '' }}</span>
                  </div>
                </template>
              </div>
            </div>

            
            </div>
          </div>
        </div>
      </div>

      <!-- Capture information -->
      <div class="shrink-0">
      <div v-if="hasCaptureInfo" class="border-t border-base-content/5 px-1 py-4">

        <div class="flex items-center gap-1 cursor-pointer text-base-content/70 hover:text-base-content" @click.stop="toggleMetadata">
          <IconRight
            class="w-3 h-3 transition-transform duration-200"
            :class="{ 'rotate-90': showMetadataPanel }"
            @click.stop="toggleMetadata"
          />
          <span class="font-bold mr-auto uppercase text-xs tracking-wide text-base-content/30">{{ $t('file_info.capture') }}</span>
        </div>

          <div v-if="showMetadataPanel" class="pt-3 pl-4 grid grid-cols-[84px_1fr] gap-y-1.5 gap-x-4 text-xs overflow-hidden">
            <template v-if="displayField('capture.taken_at', captureTimeText)">
              <!-- Taken At -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.taken_at') }}</div>
            <div class="flex items-center text-[12px] text-base-content/70">{{ captureTimeText }}</div>
            </template>

            <template v-if="displayField('capture.camera', cameraText)">
            <!-- Camera -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.camera') }}</div>
            <div
              :class="['flex items-center text-[12px] text-base-content/70', hasCamera ? 'cursor-pointer hover:text-base-content' : '']"
              @click.stop="navigateCamera"
            >{{ cameraText }}</div>
            </template>

            <template v-if="displayField('capture.lens', fileInfo?.e_lens_model)">
            <!-- Lens -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.lens') }}</div>
            <div
              :class="['flex items-center text-[12px] text-base-content/70', hasLens ? 'cursor-pointer hover:text-base-content' : '']"
              @click.stop="navigateLens"
            >{{ fileInfo?.e_lens_model }}</div>
            </template>

            <template v-if="displayField('capture.capture_settings', exposureText)">
            <!-- Capture Settings -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.capture_settings') }}</div>
            <div class="flex items-center text-[12px] text-base-content/70">{{ exposureText }}</div>
            </template>



            <template v-for="row in captureDetailRows" :key="row.key">
              <div class="text-[11px] text-base-content/30 min-h-6 py-1">{{ row.label }}</div>
              <div class="text-[12px] text-base-content/70 wrap-break-word py-1">{{ row.value }}</div>
            </template>

        </div>
      </div>
      </div>

      <div class="shrink-0">
      <div class="border-t border-base-content/5 px-1 py-3">
        <div class="flex items-center gap-2">
        <button type="button" class="flex w-full items-center gap-1 cursor-pointer text-base-content/70 hover:text-base-content" :aria-expanded="showMapPanel" @click="toggleMapPanel">
          <IconRight class="w-3 h-3 transition-transform duration-200" :class="{ 'rotate-90': showMapPanel }" />
          <span class="font-bold uppercase text-xs tracking-wide text-base-content/30">{{ $t('file_info.geo_location') }}</span>
        </button>
          <TButton :icon="IconEdit" :tooltip="$t('file_info.edit_location')" button-size="small" @click.stop="showLocationEditor = true" />
        </div>
        <div v-if="showMapPanel && hasLocationInfo" class="pt-3 pl-4 grid grid-cols-[84px_minmax(0,1fr)] gap-y-1.5 gap-x-4 text-xs">
            <template v-if="displayField('location.geo_location', formatGeoLocation())">
            <!-- Geo Location -->
            <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.geo_location') }}</div>
            <div
              :class="['flex items-center text-[12px] text-base-content/70', hasLocation ? 'cursor-pointer hover:text-base-content' : '']"
              @click.stop="navigateLocation"
            >{{ formatGeoLocation() }}</div>
            </template>

            <template v-if="displayField('location.gps', hasCoordinates || hasAltitude ? 'gps' : '')">
              <div class="flex items-center text-[11px] text-base-content/30 h-6">GPS</div>
              <div class="text-[12px] text-base-content/70 wrap-break-word">
                <span v-if="hasCoordinates">{{ formatGpsCoordinates(fileInfo.gps_latitude, fileInfo.gps_longitude) }}</span>
                <span v-if="hasCoordinates && hasAltitude"> · </span>
                <span v-if="hasAltitude">{{ Number(Number(fileInfo.gps_altitude).toFixed(2)) }} m</span>
              </div>
            </template>
            <template v-for="row in locationDetailRows" :key="row.key">
              <div class="text-[11px] text-base-content/30 min-h-6 py-1">{{ row.label }}</div>
              <div class="text-[12px] text-base-content/70 wrap-break-word py-1">{{ row.value }}</div>
            </template>
            <template v-if="fieldVisible('location.map') && hasCoordinates">
              <div class="col-span-2 h-75 rounded-box overflow-hidden relative z-0 border border-base-content/5">
                <MapView :lat="Number(fileInfo.gps_latitude)" :lon="Number(fileInfo.gps_longitude)" :label="fileInfo.geo_name || fileInfo.name || 'Lap'" />
              </div>
            </template>
            <template v-else-if="displayField('location.map', '')">
              <div class="flex items-center text-[11px] text-base-content/30 h-6">{{ $t('file_info.map') }}</div>
              <div></div>
            </template>
        </div>
      </div>
      </div>

      <div class="shrink-0">
      <div v-if="hasSourceMetadata" class="border-t border-base-content/5 px-1 py-3">
        <button type="button" class="flex w-full items-center gap-1 cursor-pointer text-base-content/70 hover:text-base-content" :aria-expanded="showSourceMetadataPanel" @click="toggleSourceMetadata">
          <IconRight class="w-3 h-3 transition-transform duration-200" :class="{ 'rotate-90': showSourceMetadataPanel }" />
          <span class="font-bold uppercase text-xs tracking-wide text-base-content/30">{{ $t('file_info.source_metadata') }}</span>
        </button>
        <div v-if="showSourceMetadataPanel" class="pt-3 pl-4 grid grid-cols-[84px_minmax(0,1fr)] gap-y-1.5 gap-x-4 text-xs">
            <template v-for="row in sourceDetailRows" :key="row.key">
              <div class="text-[11px] text-base-content/30 min-h-6 py-1">{{ row.label }}</div>
              <div class="text-[12px] text-base-content/70 whitespace-pre-wrap wrap-break-word py-1">{{ row.value }}</div>
            </template>

        </div>
      </div>
      </div>

      <button v-if="detailsError" type="button" class="px-1 text-left text-xs text-warning" @click="loadMetadataDetails(true)">{{ $t('file_info.metadata_details_retry') }}</button>
      </div>
    </div>

    <div v-else-if="empty" class="mb-2 px-2 flex-1 overflow-y-auto overflow-x-hidden flex flex-col">
      <div class="p-4 flex-1 flex items-center justify-center">
        <div class="text-center text-base-content/30 space-y-3 max-w-65">
          <IconFile class="w-8 h-8 mx-auto text-base-content/30" />
          <p class="text-xs font-medium">{{ $t('file_info.empty_title') }}</p>
          <p class="text-xs text-base-content/30">{{ $t('file_info.empty_desc') }}</p>
        </div>
      </div>
    </div>

    <AssignFaceDialog
      v-if="assignFace"
      :face="assignFace"
      @cancel="assignFace = null"
      @changed="onFaceChanged"
    />
  </div>
</template>

<script setup lang="ts">
import AssignTagsPanel from './AssignTagsPanel.vue';
import FileInfoFieldsDialog from '@/components/FileInfoFieldsDialog.vue';
import AssignFaceDialog, { type AssignFaceTarget } from '@/components/AssignFaceDialog.vue';
import { PERSONS_CHANGED_EVENT } from '@/common/personContext';
import { getShortcutLabel } from '@/common/shortcuts';
import { editableMetadataFields, normalizeFileInfoFields } from '@/common/fileInfoFields';
import ImageNavigator from '@/components/ImageNavigator.vue';
import { invoke } from '@tauri-apps/api/core';
import { navigatorLayout } from '@/common/imageNavigator';
import { h, ref, nextTick, computed, watch, onBeforeUnmount, onMounted } from 'vue';
import { listen, emit as tauriEmit } from '@tauri-apps/api/event';
import { useI18n } from 'vue-i18n';
import { useToast } from '@/common/toast';
import { showFaceUndoToast } from '@/common/faceUndo';
import { useUIStore } from '@/stores/uiStore';
import { config, libConfig } from '@/common/config';
import { SIDEBAR } from '@/common/constants';
import { isWebViewVideoPlaybackDisabled, getGStreamerAvailability } from '@/common/video';
import { isOriginalUnavailable } from '@/common/availability';
import { getFileArtists, addArtistToFiles, removeArtistFromFiles, listArtists } from '@/common/api';
import { collectionKindIcon } from '@/common/collectionKinds';
import { getTagsForFile, editFileMetadata, renameFile, editImage, getAlbum, getFileCollections, getFileInfo, getMotionPhotoVideoPath, revealPath, getFacesForFile, getFaceThumbnail, getPersonThumbnail, scanFileFaces, isCloudOnlyFile } from '@/common/api';
import { 
  copyFilePaths,
  extractFileName, 
  getFileExtension,
  getFolderPath,
  buildFolderBreadcrumbs,
  formatDimensionText, 
  formatFileSize, 
  formatTimestamp,
  formatRelativeTime,
  formatVideoDurationBadge,
  formatCaptureSettings,
  formatTakenDate,
  formatCameraInfo,
  formatGpsCoordinates,
  getCountryName,
  combineFileName,
  isValidFileName,
  getAssetSrc,
} from '@/common/utils';
import {
  IconCopy,
  IconClose,
  IconCloud,
  IconRefresh,
  IconEdit,
  IconAdd,
  IconAdjustments,
  IconRight,
  IconFile,
  IconExclamation,
  IconFolder,
  IconPhoto,
  IconVideo,
  IconZoomIn,
  IconZoomOut,
  IconLivePhoto,
  IconMicrophone,
  IconPerson,
} from '@/common/icons';
import Breadcrumb from '@/components/Breadcrumb.vue';
import TButton from '@/components/TButton.vue';
import FavoriteControl from '@/components/FavoriteControl.vue';
import ImageHistogram from '@/components/ImageHistogram.vue';
import MapView from '@/components/MapView.vue';
import EditLocationDialog from '@/components/EditLocationDialog.vue';
import { fileInfoRevision } from '@/common/fileInfoRefresh';

const props = defineProps({
  empty: { type: Boolean, default: false },
  navigatorViewport: { type: Object, default: null },
  refreshFile: { type: Function, default: null },
  changeThumbnail: { type: Function, default: null },
  fileInfo: {
    type: Object,
    required: false
  },
});

const { locale, messages, t } = useI18n();
const localeMsg = computed(() => messages.value[locale.value] as any);
const uiStore = useUIStore();

const emit = defineEmits([
  'navigator-visible',
  'navigator-navigate',
  'navigator-zoom',
  'navigator-toggle-fit',
  'close',
  'success',
  'toggleFavorite',
  'rotate',
  'tagStatesChanged',
  'quickEditCollection',
  'artistsChanged',
  'editMetadata',
  'metadataSaved',
  'navigateFolder',
  'navigateMetadata',
  'navigatePerson',
]);

const showFieldSettings = ref(false);
const visibleFields = computed(() => new Set(normalizeFileInfoFields(config.infoPanel.fields)));
const fieldVisible = (key: string) => visibleFields.value.has(key);
const hideEmptyFields = computed(() => config.infoPanel.hideEmptyFields === true);
const displayField = (key: string, value: unknown) => fieldVisible(key)
  && (!hideEmptyFields.value || (value != null && String(value).trim() !== ''));
const hasVisibleFields = (section: string) => [...visibleFields.value].some(key => key.startsWith(`${section}.`));
const tagsExpanded = ref(false);
const focusTagId = ref(0);
function openTags(id = 0) {
  if (tagsExpanded.value && focusTagId.value === id) { tagsExpanded.value = false; return; }
  focusTagId.value = id;
  tagsExpanded.value = true;
}
const displayTags = ref<any[]>([]);
let tagsRequest = 0;
let tagsDisposed = false;
let stopTags: (() => void) | undefined;
async function refreshTags() {
  const id = props.fileInfo?.id; const library = libConfig._libraryId; const request = ++tagsRequest;
  if (!id) { displayTags.value = []; return; }
  const tags = await getTagsForFile(id);
  if (!tagsDisposed && request === tagsRequest && props.fileInfo?.id === id && libConfig._libraryId === library && tags) displayTags.value = tags;
}
watch(() => [props.fileInfo?.id, props.fileInfo?.tags, libConfig._libraryId], (current, previous, onCleanup) => {
  // Membership refreshes temporarily invalidate tags; keep the same file's badges
  // until replacement data arrives so the editor below them does not jump.
  if (!previous || current[0] !== previous[0] || current[2] !== previous[2]) {
    displayTags.value = props.fileInfo?.tags || [];
  } else if (Array.isArray(props.fileInfo?.tags)) {
    displayTags.value = props.fileInfo.tags;
  }
  if (Array.isArray(props.fileInfo?.tags) || !props.fileInfo?.id) return;
  const timer = setTimeout(() => void refreshTags(), 120);
  onCleanup(() => clearTimeout(timer));
}, { immediate: true });
onMounted(async () => { const stop = await listen('tags-changed', refreshTags); if (tagsDisposed) stop(); else stopTags = stop; });
onBeforeUnmount(() => { tagsDisposed = true; tagsRequest++; stopTags?.(); });

const toast = useToast();

const showPreviewPanel = computed(() => config.infoPanel.showPreview);
const previewScaleOptions = [1, 0.75, 0.5, 0.25];
const previewScale = computed({
  get: () => Number(config.infoPanel.previewScale || 1),
  set: (value: number | string) => {
    const numeric = Number(value);
    config.infoPanel.previewScale = previewScaleOptions.includes(numeric) ? numeric : 1;
  },
});
type MetadataDetail = { values: string[]; source: string };
const metadataDetails = ref<Record<string, MetadataDetail>>({});
const detailData = ref<Record<string, MetadataDetail>>({});
const infoReady = ref(false);
const hasDisplayedInfo = ref(false);
let displayedRevision = 0;
// Keep the last rendered panel intact until the next file is ready. The outer
// container disables interaction and hides it only after the loading delay.
function renderInfoRevision() {
  if (infoReady.value) displayedRevision++;
  return displayedRevision;
}
const skipDetailReads = computed(() => isOriginalUnavailable(props.fileInfo) || !!props.fileInfo?.cloud_only);
type DetailSection = 'source' | 'capture' | 'location';
const sectionNames: DetailSection[] = ['source', 'capture', 'location'];
function emptyDetailSections() {
  return Object.fromEntries(sectionNames.map(key => [key, { loaded: false, loading: false, error: false, stale: false, revalidate: false, token: null as string | null, request: 0 }])) as Record<DetailSection, { loaded: boolean; loading: boolean; error: boolean; stale: boolean; revalidate: boolean; token: string | null; request: number }>;
}
// Snapshots belong to the target file only; backend fingerprints still validate them.
const detailSnapshots = new Map<string, { data: Record<string, MetadataDetail>; loaded: DetailSection[]; bytes: number }>();
function detailSnapshotKey() {
  return JSON.stringify([libConfig._libraryId, props.fileInfo?.id, props.fileInfo?.file_path,
    props.fileInfo?.modified_at, props.fileInfo?.last_scan_time]);
}
function rememberDetailSnapshot() {
  const key = detailSnapshotKey();
  detailSnapshots.delete(key);
  detailSnapshots.set(key, { data: detailData.value, bytes: JSON.stringify(detailData.value).length * 2,
    loaded: sectionNames.filter(section => detailSections.value[section].loaded && !detailSections.value[section].error) });
  while (detailSnapshots.size > 16 || [...detailSnapshots.values()].reduce((bytes, snapshot) => bytes + snapshot.bytes, 0) > 4 * 1024 * 1024) {
    detailSnapshots.delete(detailSnapshots.keys().next().value!);
  }
}
const detailSections = ref(emptyDetailSections());
const detailsError = computed(() => sectionNames.some(section => sectionOpen(section) && detailSections.value[section].error));
const detailClientId = crypto.randomUUID();
let detailsRequest = 0;
function cancelPendingDetails(sections = sectionNames) {
  const requestIds = sections.flatMap(section => {
    const state = detailSections.value[section];
    const token = state.token;
    state.token = null;
    return token ? [token] : [];
  });
  if (requestIds.length) void invoke('cancel_file_metadata_requests', { requestIds }).catch(() => {});
}
const sourceKeys = ['software', 'credit', 'source', 'usageTerms', 'rightsUrl'];
const detailKeys: Record<DetailSection, string[]> = {
  source: sourceKeys,
  capture: ['flash', 'whiteBalance', 'exposureMode', 'exposureProgram', 'meteringMode', 'focalLength35mm', 'timeZone'],
  location: ['direction', 'directionRef'],
};
const sourceFallbacks: Record<string, string> = { title: 'e_title', headline: 'e_headline', creator: 'e_artist', copyright: 'e_copyright', software: 'e_software' };
function detailRows(section: DetailSection, keys = detailKeys[section]) {
  return keys.filter(key => fieldVisible(`${section}.${key}`)).map(key => {
    const detail = metadataDetails.value[key];
    const fallback = sourceFallbacks[key] ? props.fileInfo?.[sourceFallbacks[key]] : key === 'flash' ? props.fileInfo?.e_flash : null;
    let value = sourceFallbacks[key] ? fallback : detail ? detail.values.filter(v => v.trim()).join('\n') : fallback;
    if (key === 'direction' && value && Number.isFinite(Number(value))) {
      const degrees = Number(value);
      if (degrees < 0 || degrees > 360) value = '';
      else {
        const compass = ['N', 'NE', 'E', 'SE', 'S', 'SW', 'W', 'NW'][Math.round(degrees / 45) % 8];
        value = `${compass} ${Number(degrees.toFixed(2))}°`;
      }
    }
    if (key === 'directionRef' && value) {
      const reference = String(value).trim().toUpperCase();
      if (reference === 'T' || reference === 'TRUE NORTH') value = t('file_info.true_north');
      if (reference === 'M' || reference === 'MAGNETIC NORTH') value = t('file_info.magnetic_north');
    }
    return { key, value: value == null ? '' : String(value), label: t(`file_info.detail_fields.${key}`) };
  }).filter(row => displayField(`${section}.${row.key}`, row.value));
}
const organizationMetadata = computed(() => editableMetadataFields
  .map(field => ({ ...field, value: props.fileInfo?.[field.key] ?? '' }))
  .filter(field => displayField(`organization.${field.key}`, field.value)));
const sourceDetailRows = computed(() => detailRows('source'));
const captureDetailRows = computed(() => detailRows('capture'));
const imageDetailRows = computed(() => [
  { key: 'iccProfile', value: generalFileInfo.value?.icc_profile },
  { key: 'colorSpace', value: generalFileInfo.value?.color_space },
  { key: 'bitDepth', value: generalFileInfo.value?.bit_depth > 0 ? `${generalFileInfo.value.bit_depth} bit` : '' },
].filter(row => displayField(`file.${row.key}`, row.value))
  .map(row => ({ ...row, label: t(`file_info.detail_fields.${row.key}`) })));
const locationDetailRows = computed(() => detailRows('location'));
function sectionOpen(section: DetailSection) {
  const expanded = section === 'source' ? showSourceMetadataPanel.value : section === 'capture' ? showMetadataPanel.value : showMapPanel.value;
  return expanded && detailKeys[section].some(key => !sourceFallbacks[key] && fieldVisible(`${section}.${key}`));
}
async function loadDetailSection(section: DetailSection, force = false) {
  const fileId = Number(props.fileInfo?.id);
  const state = detailSections.value[section];
  if (skipDetailReads.value || !fileId || !sectionOpen(section) || state.loading || (state.loaded && !state.stale && !state.revalidate && !force)) return;
  force ||= state.stale;
  const generation = detailsRequest;
  const request = ++state.request;
  const libraryId = libConfig._libraryId;
  const requestId = crypto.randomUUID();
  state.token = requestId;
  state.loading = true;
  state.error = false;
  const current = () => generation === detailsRequest && request === state.request
    && fileId === Number(props.fileInfo?.id) && libraryId === libConfig._libraryId && sectionOpen(section);
  let timeout: ReturnType<typeof setTimeout> | undefined;
  try {
    const result = await Promise.race([
      invoke<Record<string, MetadataDetail>>('get_file_metadata_details', { fileId, section, requestId, force, refreshKey: force ? `${detailClientId}:${generation}` : null }),
      new Promise<never>((_, reject) => {
        timeout = setTimeout(() => {
          void invoke('cancel_file_metadata_requests', { requestIds: [requestId] }).catch(() => {});
          reject(new Error('Metadata read timed out'));
        }, 10000);
      }),
    ]);
    if (!current()) return;
    // Replace one complete section in a single assignment, including removed fields.
    const next = { ...detailData.value };
    for (const key of detailKeys[section]) delete next[key];
    for (const key of detailKeys[section]) if (result[key]) next[key] = result[key];
    detailData.value = next;
    state.loaded = true;
    state.stale = false;
    state.revalidate = false;
  } catch {
    if (current()) {
      state.error = true;
      const next = { ...detailData.value };
      for (const key of detailKeys[section]) delete next[key];
      detailData.value = next;
    }
  } finally {
    clearTimeout(timeout);
    if (generation === detailsRequest && request === state.request) {
      state.loading = false;
      state.token = null;
      publishFileInfo();
    }
  }
}
function invalidateDetailSections() {
  cancelPendingDetails();
  detailSnapshots.delete(detailSnapshotKey());
  detailsRequest++;
  for (const section of sectionNames) {
    const state = detailSections.value[section];
    state.request++;
    state.loading = false;
    state.error = false;
    state.stale = true;
  }
}
function publishFileInfo() {
  if (sectionNames.some(section => sectionOpen(section) && (detailSections.value[section].loading
    || (!detailSections.value[section].loaded && !detailSections.value[section].error)))) return;
  metadataDetails.value = { ...detailData.value };
  hasDisplayedInfo.value = true;
  infoReady.value = true;
  if (!skipDetailReads.value) rememberDetailSnapshot();
}
function useDbFieldsOnly() {
  detailData.value = {};
  metadataDetails.value = {};
  for (const section of sectionNames) Object.assign(detailSections.value[section], { loaded: true, loading: false, error: false });
  hasDisplayedInfo.value = true;
  infoReady.value = true;
}
function loadMetadataDetails(force = false) {
  if (skipDetailReads.value) { useDbFieldsOnly(); return; }
  for (const section of sectionNames) if (sectionOpen(section)) void loadDetailSection(section, force);
  publishFileInfo();
}
let selectionDetailsTimer: ReturnType<typeof setTimeout> | undefined;
const LoadingIcon = { render: () => h('span', { class: 'loading loading-spinner' }) };
const refreshingFile = ref<string | null>(null);
const activeInfoKey = computed(() => `${libConfig._libraryId}:${props.fileInfo?.id ?? ''}`);
const fileInfoBusy = computed(() => (!!props.fileInfo && !infoReady.value) || refreshingFile.value === activeInfoKey.value
  || sectionNames.some(section => detailSections.value[section].loading));
const showDelayedLoading = ref(false);
let loadingTimer: ReturnType<typeof setTimeout> | undefined;
watch(() => [fileInfoBusy.value, activeInfoKey.value], () => {
  clearTimeout(loadingTimer);
  showDelayedLoading.value = false;
  if (fileInfoBusy.value) loadingTimer = setTimeout(() => { showDelayedLoading.value = true; }, 200);
}, { immediate: true });
async function refreshInfo() {
  const file = props.fileInfo;
  if (!file || fileInfoBusy.value) return;
  const key = activeInfoKey.value;
  refreshingFile.value = key;
  invalidateDetailSections();
  try {
    if (props.refreshFile) await props.refreshFile(file);
    if (activeInfoKey.value !== key) return;
    await nextTick();
    if (skipDetailReads.value) useDbFieldsOnly();
    else await Promise.all(sectionNames.filter(sectionOpen).map(section => loadDetailSection(section, true)));
  } catch {
    if (activeInfoKey.value === key) toast.error(t('tooltip.update_image.failed'));
  } finally {
    if (refreshingFile.value === key) {
      refreshingFile.value = null;
      publishFileInfo();
    }
  }
}
const changingThumbnail = ref(false);
const canChangeThumbnail = computed(() => Number(props.fileInfo?.duration || 0) > 10);
async function changePreviewThumbnail() {
  if (!canChangeThumbnail.value || changingThumbnail.value || !props.changeThumbnail || !props.fileInfo) return;
  changingThumbnail.value = true;
  try {
    await props.changeThumbnail(props.fileInfo);
  } catch (error) {
    console.error('Failed to change video thumbnail:', error);
    toast.error(t('tooltip.update_image.failed'));
  } finally {
    changingThumbnail.value = false;
  }
}
onBeforeUnmount(() => clearTimeout(loadingTimer));
const showOrganizationPanel = computed(() => config.infoPanel.showOrganization ?? true);
const showSourceMetadataPanel = computed(() => config.infoPanel.showSourceMetadata ?? false);
const hasCoordinates = computed(() => {
  const lat = props.fileInfo?.gps_latitude;
  const lon = props.fileInfo?.gps_longitude;
  return lat != null && lon != null && lat !== '' && lon !== ''
    && Number.isFinite(Number(lat)) && Number.isFinite(Number(lon))
    && Math.abs(Number(lat)) <= 90 && Math.abs(Number(lon)) <= 180;
});
const hasAltitude = computed(() => {
  const altitude = props.fileInfo?.gps_altitude;
  return altitude != null && String(altitude).trim() !== '' && Number.isFinite(Number(altitude));
});
const cameraText = computed(() => formatCameraInfo(props.fileInfo?.e_make, props.fileInfo?.e_model) || '');
const exposureText = computed(() => formatCaptureSettings(props.fileInfo?.e_focal_length, props.fileInfo?.e_exposure_time,
  props.fileInfo?.e_f_number, props.fileInfo?.e_iso_speed, props.fileInfo?.e_exposure_bias) || '');
const captureTimeText = computed(() => formatTakenDate(props.fileInfo));
const hasFileInfo = computed(() => {
  const file = generalFileInfo.value;
  return ['name', 'album_name', 'size', 'created_at', 'modified_at'].some(key => displayField(`file.${key}`, file?.[key]))
    || displayField('file.folder', generalFolderBreadcrumbs.value.length ? 'folder' : '')
    || displayField('file.dimension', file?.width && file?.height ? 'dimension' : '')
    || displayField('file.last_scan_time', file?.last_scan_time > 0 ? file.last_scan_time : '')
    || imageDetailRows.value.length > 0;
});
const hasCaptureInfo = computed(() => hideEmptyFields.value
  ? displayField('capture.taken_at', captureTimeText.value) || displayField('capture.camera', cameraText.value)
    || displayField('capture.lens', props.fileInfo?.e_lens_model) || displayField('capture.capture_settings', exposureText.value)
    || captureDetailRows.value.length > 0
  : hasVisibleFields('capture'));
const hasLocationInfo = computed(() => hideEmptyFields.value
  ? displayField('location.geo_location', formatGeoLocation()) || displayField('location.gps', hasCoordinates.value || hasAltitude.value ? 'gps' : '')
    || (fieldVisible('location.map') && hasCoordinates.value) || locationDetailRows.value.length > 0
  : hasVisibleFields('location'));
const hasSourceMetadata = computed(() => sourceDetailRows.value.length > 0 || (!hideEmptyFields.value && hasVisibleFields('source')));
const showBasicInfoPanel = computed(() => config.infoPanel.showBasicInfo);
const showMetadataPanel = computed(() => config.infoPanel.showMetadata);
const showMapPanel = computed(() => config.infoPanel.showMap);
watch(() => [libConfig._libraryId, props.fileInfo?.id, props.fileInfo?.file_path, props.fileInfo?.last_scan_time, props.fileInfo?.modified_at, skipDetailReads.value], (values, previous) => {
  clearTimeout(selectionDetailsTimer);
  selectionDetailsTimer = undefined;
  const sameFile = previous && values[0] === previous[0] && values[1] === previous[1];
  if (sameFile) {
    invalidateDetailSections();
  } else {
    infoReady.value = false;
    cancelPendingDetails();
    detailsRequest++;
    const snapshot = detailSnapshots.get(detailSnapshotKey());
    detailData.value = snapshot ? { ...snapshot.data } : {};
    detailSections.value = emptyDetailSections();
    for (const section of snapshot?.loaded || []) {
      detailSections.value[section].loaded = true;
      detailSections.value[section].revalidate = true;
    }
  }
  if (skipDetailReads.value) { useDbFieldsOnly(); return; }
  publishFileInfo();
  // The explicit refresh waits for catalog updates before fetching open sections.
  if (sameFile) {
    if (refreshingFile.value !== activeInfoKey.value) loadMetadataDetails();
  } else {
    selectionDetailsTimer = setTimeout(() => {
      selectionDetailsTimer = undefined;
      if (refreshingFile.value !== activeInfoKey.value) loadMetadataDetails();
    }, 120);
  }
}, { immediate: true });
for (const section of sectionNames) {
  watch(() => sectionOpen(section), open => {
    const state = detailSections.value[section];
    if (open) loadMetadataDetails();
    else {
      cancelPendingDetails([section]);
      if (state.loading) state.stale = true;
      state.request++;
      state.loading = false;
      publishFileInfo();
    }
  });
}
watch(visibleFields, () => loadMetadataDetails());
watch(hideEmptyFields, () => publishFileInfo());
onBeforeUnmount(() => {
  clearTimeout(selectionDetailsTimer);
  cancelPendingDetails();
  detailsRequest++;
});
const isVideoFile = computed(() => Number(props.fileInfo?.file_type || 0) === 2);
const isLivePhoto = computed(() => (
  props.fileInfo?.media_subtype === 'live_photo' && !!props.fileInfo?.live_photo_video_path
));
const isMotionPhoto = computed(() => props.fileInfo?.media_subtype === 'motion_photo');
const isRawJpegPair = computed(() => (
  props.fileInfo?.media_subtype === 'raw_jpeg_pair' && !!props.fileInfo?.live_photo_video_id
));
const hasFileCompanion = computed(() => (
  (isLivePhoto.value || isRawJpegPair.value) && !!props.fileInfo?.live_photo_video_id
));
const primaryFileLabel = computed(() => {
  if (isRawJpegPair.value) return 'RAW';
  const extension = getFileExtension(props.fileInfo?.name || '').toUpperCase();
  return extension === 'JPG' ? 'JPEG' : extension || 'HEIC';
});
const fileCompanion = ref<any>(null);
const generalInfoTab = ref<'primary' | 'companion'>('primary');
let fileCompanionRequestSeq = 0;
async function selectFileCompanionTab() {
  if (!hasFileCompanion.value) return;
  generalInfoTab.value = 'companion';
  if (fileCompanion.value) return;
  const requestSeq = ++fileCompanionRequestSeq;
  const fileId = props.fileInfo?.id;
  const companionId = props.fileInfo?.live_photo_video_id;
  if (!fileId || !companionId) return;
  const companion = await getFileInfo(Number(companionId));
  if (requestSeq !== fileCompanionRequestSeq || Number(props.fileInfo?.id) !== Number(fileId)) return;
  fileCompanion.value = companion || null;
  if (!companion) generalInfoTab.value = 'primary';
}
const rawJpegCompanionLabel = computed(() => {
  const extension = getFileExtension(
    fileCompanion.value?.name || props.fileInfo?.live_photo_video_path || '',
  ).toLowerCase();
  return ['heic', 'heif', 'hif'].includes(extension) ? 'HEIC' : 'JPEG';
});
const generalFileInfo = computed(() => (
  generalInfoTab.value === 'companion' && fileCompanion.value
    ? fileCompanion.value
    : props.fileInfo
));
const videoDurationBadge = computed(() => formatVideoDurationBadge(generalFileInfo.value));
const generalFileUnavailable = computed(() => isOriginalUnavailable(generalFileInfo.value));
const canRenameGeneralFile = computed(() => generalInfoTab.value === 'primary' && !generalFileUnavailable.value);
const motionPhotoVideoPath = ref<string | null>(null);
let motionPhotoVideoRequestSeq = 0;
const previewVideoPath = computed(() => {
  if (isLivePhoto.value) return props.fileInfo?.live_photo_video_path;
  if (isMotionPhoto.value) return motionPhotoVideoPath.value;
  return props.fileInfo?.file_path;
});
const canPreviewVideo = computed(() => (
  (isVideoFile.value || isLivePhoto.value || isMotionPhoto.value)
  && !!previewVideoPath.value
  && !isWebViewVideoPlaybackDisabled(previewVideoPath.value)
));
const canShowHistogram = computed(() => !isVideoFile.value);
const activePreviewMode = computed(() => canShowHistogram.value ? config.infoPanel.previewMode : 'thumbnail');
const isHistogramPreview = computed(() => activePreviewMode.value === 'histogram');
const hasPreviewNavigator = computed(() => !!props.fileInfo?.thumbnail
  && !isVideoFile.value && !!props.navigatorViewport
  && props.navigatorViewport.fileId === props.fileInfo?.id);
const histogramChannelLabel = computed(() => {
  const storedMask = Number(config.infoPanel.histogramChannels);
  const mask = storedMask === 16 || !Number.isInteger(storedMask) || storedMask < 0 || storedMask > 15
    ? 15
    : storedMask;
  const labels = [
    { bit: 1, label: 'L' },
    { bit: 2, label: 'R' },
    { bit: 4, label: 'G' },
    { bit: 8, label: 'B' },
  ];
  return labels
    .filter((item) => Boolean(mask & item.bit))
    .map((item) => item.label)
    .join('');
});
const previewVideoRef = ref<HTMLVideoElement | null>(null);
const showVideoPreview = ref(false);
const isVideoPreviewReady = ref(false);
watch(() => showPreviewPanel.value && !isHistogramPreview.value && hasPreviewNavigator.value && !showVideoPreview.value,
  visible => emit('navigator-visible', visible), { immediate: true, flush: 'post' });
onBeforeUnmount(() => emit('navigator-visible', false));

const fileCollections = ref<Array<{ id: number; name: string }>>([]);
let fileCollectionsRequestSeq = 0;
const normalizedRotate = computed(() => {
  const rotate = Number(props.fileInfo?.rotate || 0) % 360;
  return rotate < 0 ? rotate + 360 : rotate;
});
const previewNaturalSize = ref<{ width: number; height: number } | null>(null);
watch(() => props.fileInfo?.thumbnail, () => { previewNaturalSize.value = null; });
function onPreviewImageLoad(event: Event) {
  const image = event.target as HTMLImageElement;
  if (image.naturalWidth > 0 && image.naturalHeight > 0) {
    previewNaturalSize.value = { width: image.naturalWidth, height: image.naturalHeight };
  }
}
const previewLayout = computed(() => navigatorLayout({
  sourceWidth: previewNaturalSize.value?.width || Number(props.fileInfo?.width) || 4,
  sourceHeight: previewNaturalSize.value?.height || Number(props.fileInfo?.height) || 3,
  rotate: normalizedRotate.value,
  scale: 1, normX: 0.5, normY: 0.5, viewportWidth: 0, viewportHeight: 0, pannable: false,
}, { width: 100, height: 75 * previewScale.value }));
const previewContentStyle = computed(() => {
  if (hasPreviewNavigator.value) return { inset: '0' };
  const layout = previewLayout.value;
  const height = 75 * previewScale.value;
  return { left: `${layout.left}%`, top: `${layout.top / height * 100}%`,
    width: `${layout.width}%`, height: `${layout.height / height * 100}%` };
});
const previewImageStyle = computed(() => {
  const layout = previewLayout.value;
  return {
    position: 'absolute' as const,
    left: `${(layout.width - layout.imageWidth) / 2 / layout.width * 100}%`,
    top: `${(layout.height - layout.imageHeight) / 2 / layout.height * 100}%`,
    width: `${layout.imageWidth / layout.width * 100}%`,
    height: `${layout.imageHeight / layout.height * 100}%`,
    maxWidth: 'none',
    transform: `rotate(${normalizedRotate.value}deg)`,
    transformOrigin: 'center center',
  };
});
const previewFormatLabel = computed(() => {
  if (props.fileInfo?.media_subtype === 'live_photo') {
    return t('image_viewer.live');
  }
  if (props.fileInfo?.media_subtype === 'motion_photo') {
    return t('image_viewer.motion');
  }

  if (isRawJpegPair.value) return `RAW+${rawJpegCompanionLabel.value}`;
  const isRaw = Number(props.fileInfo?.file_type || 0) === 3;
  if (isRaw) return 'RAW';
  const formatLabel = (props.fileInfo?.format_label || '').trim();
  if (formatLabel) {
    return formatLabel.toUpperCase();
  }

  const name = props.fileInfo?.name || '';
  const filePath = props.fileInfo?.file_path || '';
  const extension = getFileExtension(name || filePath).trim();
  if (!extension) return '';
  return extension.toUpperCase();
});
const previewTagLabel = computed(() => (
  isHistogramPreview.value ? histogramChannelLabel.value : previewFormatLabel.value
));
function togglePreview() {
  config.infoPanel.showPreview = !config.infoPanel.showPreview;
}

function setPreviewMode(mode: 'thumbnail' | 'histogram') {
  if (mode === 'histogram' && !canShowHistogram.value) return;
  config.infoPanel.previewMode = mode;
}

let videoPreviewRequest = 0;
async function playPreviewVideo() {
  const request = ++videoPreviewRequest;
  const available = await getGStreamerAvailability();
  if (request !== videoPreviewRequest || !available) return;
  if (!canPreviewVideo.value || !previewVideoPath.value || showVideoPreview.value) return;
  // Playing an online-only video would download it.
  if (await isCloudOnlyFile(previewVideoPath.value) || request !== videoPreviewRequest) return;
  isVideoPreviewReady.value = false;
  showVideoPreview.value = true;
  await nextTick();

  const video = previewVideoRef.value;
  if (!video || request !== videoPreviewRequest) return;

  video.src = getAssetSrc(previewVideoPath.value);
  video.muted = true;

  try {
    await video.play();
  } catch {
    stopPreviewVideo();
  }
}

function playVideoPreviewOnHover() {
  if (canPreviewVideo.value) {
    void playPreviewVideo();
  }
}

function stopPreviewVideo() {
  videoPreviewRequest++;
  const video = previewVideoRef.value;
  if (video) {
    video.pause();
    video.removeAttribute('src');
    video.load();
  }

  isVideoPreviewReady.value = false;
  showVideoPreview.value = false;
}

watch(
  () => [props.fileInfo?.id, props.fileInfo?.media_subtype, props.fileInfo?.modified_at] as const,
  async ([fileId, mediaSubtype]) => {
    const requestSeq = ++motionPhotoVideoRequestSeq;
    motionPhotoVideoPath.value = null;
    if (!fileId || mediaSubtype !== 'motion_photo') return;
    // Extracting the embedded video reads the file; an online-only one would download.
    if (await isCloudOnlyFile(props.fileInfo?.file_path || '') || requestSeq !== motionPhotoVideoRequestSeq) return;
    try {
      const path = await getMotionPhotoVideoPath(Number(fileId));
      if (requestSeq === motionPhotoVideoRequestSeq) {
        motionPhotoVideoPath.value = path;
      }
    } catch (error) {
      if (requestSeq === motionPhotoVideoRequestSeq) {
        console.error('Failed to prepare motion photo video:', error);
      }
    }
  },
  { immediate: true },
);

watch(
  () => [
    props.fileInfo?.id,
    props.fileInfo?.file_path,
    props.fileInfo?.live_photo_video_path,
    props.fileInfo?.media_subtype,
    showPreviewPanel.value,
    isHistogramPreview.value,
  ],
  stopPreviewVideo
);

onBeforeUnmount(stopPreviewVideo);

type FileArtist = { id: number; name: string; count: number };
const fileArtists = ref<FileArtist[]>([]);
const addingArtist = ref(false);
const artistDraft = ref('');
const artistSuggestions = ref<string[]>([]);
const artistInputRef = ref<HTMLInputElement | null>(null);
let fileArtistsRequestSeq = 0;

async function refreshFileArtists(fileId = Number(props.fileInfo?.id || 0)) {
  const requestSeq = ++fileArtistsRequestSeq;
  if (!fileId) { fileArtists.value = []; return; }
  const artists = await getFileArtists(fileId);
  if (requestSeq !== fileArtistsRequestSeq || Number(props.fileInfo?.id) !== fileId) return;
  fileArtists.value = Array.isArray(artists) ? artists : [];
}

watch(() => props.fileInfo?.id, (fileId, _previous, onCleanup) => {
  fileArtists.value = [];
  addingArtist.value = false;
  artistDraft.value = '';
  if (!fileId) return;
  const timer = setTimeout(() => void refreshFileArtists(Number(fileId)), 120);
  onCleanup(() => { clearTimeout(timer); fileArtistsRequestSeq++; });
}, { immediate: true });

async function startAddArtist() {
  addingArtist.value = true;
  artistDraft.value = '';
  await nextTick();
  artistInputRef.value?.focus();
  const artists = await listArtists();
  const current = new Set(fileArtists.value.map(artist => artist.name.toLocaleLowerCase()));
  artistSuggestions.value = Array.isArray(artists)
    ? artists.map((artist: FileArtist) => artist.name).filter((name: string) => !current.has(name.toLocaleLowerCase()))
    : [];
}

function cancelArtist() {
  addingArtist.value = false;
  artistDraft.value = '';
}

async function commitArtist() {
  if (!addingArtist.value) return;
  const name = artistDraft.value.trim();
  const fileId = Number(props.fileInfo?.id || 0);
  cancelArtist();
  if (!name || !fileId) return;
  const artist = await addArtistToFiles(name, [fileId]);
  if (!artist) { toast.error(t('artist.add_failed')); return; }
  await refreshFileArtists(fileId);
  emit('artistsChanged');
}

async function removeFileArtist(artist: FileArtist) {
  const fileId = Number(props.fileInfo?.id || 0);
  if (!fileId) return;
  const removed = await removeArtistFromFiles(artist.id, [fileId]);
  if (removed == null) { toast.error(t('artist.remove_failed')); return; }
  await refreshFileArtists(fileId);
  emit('artistsChanged');
}

watch(
  () => [props.fileInfo?.id, Boolean(props.fileInfo?.has_collections), props.fileInfo?.collectionVersion] as const,
  ([fileId, hasCollections], _previous, onCleanup) => {
    const requestSeq = ++fileCollectionsRequestSeq;
    fileCollections.value = [];
    if (!fileId || !hasCollections) return;
    const timer = setTimeout(async () => {
      const collections = await getFileCollections(Number(fileId));
      if (requestSeq !== fileCollectionsRequestSeq || Number(props.fileInfo?.id) !== Number(fileId)) return;
      fileCollections.value = Array.isArray(collections) ? collections : [];
    }, 120);
    onCleanup(() => {
      clearTimeout(timer);
      fileCollectionsRequestSeq++;
    });
  },
  { immediate: true }
);

function increasePreviewScale() {
  const index = previewScaleOptions.indexOf(previewScale.value);
  if (index > 0) {
    previewScale.value = previewScaleOptions[index - 1];
  }
}

function decreasePreviewScale() {
  const index = previewScaleOptions.indexOf(previewScale.value);
  if (index >= 0 && index < previewScaleOptions.length - 1) {
    previewScale.value = previewScaleOptions[index + 1];
  }
}

function toggleOrganization() {
  config.infoPanel.showOrganization = !showOrganizationPanel.value;
}

function toggleSourceMetadata() {
  config.infoPanel.showSourceMetadata = !showSourceMetadataPanel.value;
}

function toggleBasicInfo() {
  config.infoPanel.showBasicInfo = !config.infoPanel.showBasicInfo;
}

function toggleMetadata() {
  config.infoPanel.showMetadata = !config.infoPanel.showMetadata;
}

function toggleMapPanel() {
  config.infoPanel.showMap = !config.infoPanel.showMap;
}

const quickSave = async (): Promise<boolean> => {
  if (!props.fileInfo || isOriginalUnavailable(props.fileInfo)) return false;
  if (uiStore.activeAdjustments.filePath !== props.fileInfo.file_path) return true;

  const adj = uiStore.activeAdjustments as any;
  const ext = getFileExtension(props.fileInfo.name).toLowerCase();
  const outputFormat = ['jpg', 'jpeg', 'jfif'].includes(ext) ? 'jpg' : ext;

  const editParams = {
    sourceFilePath: props.fileInfo.file_path,
    destFilePath: props.fileInfo.file_path,
    outputFormat,
    quality: 80,
    orientation: props.fileInfo.e_orientation || 1,
    flipHorizontal: false,
    flipVertical: false,
    rotate: 0,
    crop: { x: 0, y: 0, width: 0, height: 0 },
    resize: {
      width: adj.resize?.width ?? props.fileInfo.width,
      height: adj.resize?.height ?? props.fileInfo.height,
    },
    filter: adj.filter || null,
    brightness: adj.brightness ? adj.brightness : null,
    contrast: adj.contrast ? adj.contrast : null,
    blur: adj.blur ? adj.blur : null,
    hue_rotate: adj.hue ? adj.hue : null,
    saturation: adj.saturation !== 100 ? adj.saturation / 100.0 : null,
  };

  try {
    const success = await editImage(editParams);
    if (!success) {
      toast.error(localeMsg.value.tooltip.save_image.failed);
      return false;
    }

    uiStore.updateFileVersion(props.fileInfo.file_path);
    uiStore.clearActiveAdjustments();
    emit('success');
    toast.success(localeMsg.value.tooltip.save_image.success);
    return true;
  } catch {
    toast.error(localeMsg.value.tooltip.save_image.failed);
    return false;
  }
};

// File path actions
async function copyInfoFilePath() {
  try {
    if (await copyFilePaths([generalFileInfo.value])) {
      toast.success(t('file_info.paths_copied', { count: 1 }));
    }
  } catch (error) {
    console.error('Failed to copy file path:', error);
    toast.error(t('file_info.copy_path_failed'));
  }
}

const metadataEdit = ref<{ key: string; file: Record<string, any>; library: string } | null>(null);
const metadataDraft = ref('');
const savingMetadata = ref(false);
let metadataInput: HTMLInputElement | HTMLTextAreaElement | null = null;
function setMetadataInput(el: any) { metadataInput = el; }
async function startInlineMetadata(key: string) {
  if (!props.fileInfo || savingMetadata.value || fileInfoBusy.value) return;
  metadataEdit.value = { key, file: props.fileInfo, library: libConfig._libraryId };
  metadataDraft.value = props.fileInfo[key] ?? '';
  uiStore.pushInputHandler('FileInfo-metadata');
  await nextTick();
  metadataInput?.focus();
  metadataInput?.select();
}
function handleInlineMetadataKeydown(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    cancelInlineMetadata();
  } else if (event.key === 'Enter' && !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey) {
    event.preventDefault();
    void saveInlineMetadata();
  }
}
function cancelInlineMetadata() {
  metadataEdit.value = null;
  uiStore.removeInputHandler('FileInfo-metadata');
}
async function saveInlineMetadata() {
  const edit = metadataEdit.value;
  if (!edit || savingMetadata.value) return;
  const draft = metadataDraft.value;
  const value = draft.trim();
  cancelInlineMetadata();
  if (edit.library !== libConfig._libraryId || value === (edit.file[edit.key] ?? '')) return;
  savingMetadata.value = true;
  try {
    await editFileMetadata(edit.library, [Number(edit.file.id)], { [edit.key]: value });
  } catch (error) {
    console.error('Inline metadata save failed', { libraryId: edit.library, fileId: edit.file.id, field: edit.key, error });
    const reason = error instanceof Error ? error.message : String(error);
    toast.error(`${t('file_info.metadata_save_failed')}: ${reason}`);
    if (!metadataDisposed && edit.library === libConfig._libraryId && props.fileInfo?.id === edit.file.id) {
      metadataEdit.value = edit;
      metadataDraft.value = draft;
      uiStore.pushInputHandler('FileInfo-metadata');
      await nextTick();
      metadataInput?.focus();
    }
    return;
  } finally { savingMetadata.value = false; }
  if (edit.library === libConfig._libraryId) emit('metadataSaved', [edit.file], { [edit.key]: value });
}
watch(() => [props.fileInfo?.id, libConfig._libraryId], cancelInlineMetadata);

// Location editing
const showLocationEditor = ref(false);
watch(() => [props.fileInfo?.id, libConfig._libraryId], () => { showLocationEditor.value = false; });
function onLocationSaved(files: Record<string, any>[], changes: Record<string, any>) {
  showLocationEditor.value = false;
  emit('metadataSaved', files, changes);
  // Location sidebar and globe reload their counts and markers.
  fileInfoRevision.value++;
}
let metadataDisposed = false;
onBeforeUnmount(() => { metadataDisposed = true; cancelInlineMetadata(); });

// Rename logic
const isRenaming = ref(false);
const renamingName = ref('');
const renamingExt = ref('');
const renameInputRef = ref<HTMLInputElement | null>(null);
const albumRootPath = ref('');
let albumRootRequestSeq = 0;

const generalFolderBreadcrumbs = computed(() => {
  const folderPath = getFolderPath(generalFileInfo.value?.file_path);
  if (!folderPath) return [];
  return buildFolderBreadcrumbs(folderPath, albumRootPath.value);
});
function revealFileInFolder() {
  if (props.fileInfo?.file_path && !isOriginalUnavailable(props.fileInfo)) {
    revealPath(props.fileInfo.file_path);
  }
}

watch(
  () => props.fileInfo?.album_id,
  (albumId, _previous, onCleanup) => {
    const requestSeq = ++albumRootRequestSeq;
    albumRootPath.value = '';
    if (!albumId) return;
    const timer = setTimeout(async () => {
      const album = await getAlbum(albumId);
      if (requestSeq !== albumRootRequestSeq || props.fileInfo?.album_id !== albumId) return;
      albumRootPath.value = album?.path || '';
    }, 120);
    onCleanup(() => {
      clearTimeout(timer);
      albumRootRequestSeq++;
    });
  },
  { immediate: true }
);

watch(
  () => [props.fileInfo?.id, hasFileCompanion.value, props.fileInfo?.live_photo_video_id] as const,
  () => {
    fileCompanionRequestSeq++;
    generalInfoTab.value = 'primary';
    fileCompanion.value = null;
  },
  { immediate: true },
);

const startRename = () => {
  if (!canRenameGeneralFile.value || !props.fileInfo) return;
  
  const { name, ext } = extractFileName(props.fileInfo.name);
  renamingName.value = name;
  renamingExt.value = ext;
  isRenaming.value = true;
  uiStore.pushInputHandler('FileInfo-rename');
  
  nextTick(() => {
    if (renameInputRef.value) {
      renameInputRef.value.focus();
      renameInputRef.value.select();
    }
  });
};

const cancelRename = () => {
  isRenaming.value = false;
  renamingExt.value = '';
  uiStore.removeInputHandler('FileInfo-rename');
};

watch(canRenameGeneralFile, (canRename) => {
  if (!canRename && isRenaming.value) cancelRename();
});

const finishRename = async () => {
  if (!isRenaming.value || !props.fileInfo) return;
  if (!canRenameGeneralFile.value) {
    cancelRename();
    return;
  }

  const newName = renamingName.value.trim();
  const { ext } = extractFileName(props.fileInfo.name);
  
  // Validation
  if (!newName || !isValidFileName(newName)) {
    // Optionally show error toast
    console.warn('Invalid filename');
    cancelRename();
    return;
  }

  const fullNewName = combineFileName(newName, ext);
  
  // If no change, just cancel
  if (fullNewName === props.fileInfo.name) {
    cancelRename();
    return;
  }

  // Call API
  let newPath;
  try {
    newPath = await renameFile(props.fileInfo.id, props.fileInfo.file_path, fullNewName);
  } catch (error) {
    toast.error(`${t('msgbox.rename_file.error')}: ${String(error)}`);
    cancelRename();
    return;
  }
  
  if (newPath) {
    // Update local props to reflect change immediately (assuming parent passes object ref)
    props.fileInfo.name = fullNewName;
    props.fileInfo.file_path = newPath;
  } else {
    // Optionally show error
    console.error('Rename failed');
  }

  cancelRename();
};

function formatGeoLocation() {
  const info = props.fileInfo;
  if (!info) return "";

  const fields = [
    info.geo_name,
    info.geo_admin2,
    info.geo_admin1,
    info.geo_cc ? getCountryName(info.geo_cc, locale.value) : info.geo_cc,
  ];

  return fields.filter(Boolean).join(", ");
}

// Clickable metadata values: jump to the corresponding sidebar view.
const hasCamera = computed(() => !!(props.fileInfo?.e_make || props.fileInfo?.e_model));
const hasLens = computed(() => !!props.fileInfo?.e_lens_model);
const hasLocation = computed(() => !!(props.fileInfo?.geo_cc || props.fileInfo?.geo_admin1 || props.fileInfo?.geo_name));

function navigateCamera() {
  if (!hasCamera.value) return;
  emit('navigateMetadata', { type: 'camera', make: props.fileInfo?.e_make || null, model: props.fileInfo?.e_model || null });
}

function navigateLens() {
  if (!hasLens.value) return;
  emit('navigateMetadata', { type: 'lens', lensMake: props.fileInfo?.e_lens_make || null, lensModel: props.fileInfo?.e_lens_model || null });
}

function navigateLocation() {
  if (!hasLocation.value) return;
  emit('navigateMetadata', { type: 'location', cc: props.fileInfo?.geo_cc || null, admin1: props.fileInfo?.geo_admin1 || null, name: props.fileInfo?.geo_name || null });
}

// Faces detected in this file, each with its own crop so wrong matches are easy to spot.
interface FileFace {
  id: number;
  file_id: number;
  person_id: number | null;
  person_name: string | null;
  person_face_count: number | null;
  confirmed: boolean;
  thumbnail: string;
  kind: string;
  manual: boolean;
}
const fileFaces = ref<FileFace[]>([]);
const isScanningFaces = ref(false);
let filePersonsRequestSeq = 0;
let unlistenFileInfoPersonsChanged: (() => void) | null = null;

async function loadFilePersons(fileId: number) {
  const seq = ++filePersonsRequestSeq;
  if (!fileId || fileId <= 0) {
    if (seq === filePersonsRequestSeq) fileFaces.value = [];
    return;
  }
  const faces = await getFacesForFile(fileId);
  if (seq !== filePersonsRequestSeq) return;
  const loaded = await Promise.all(
    (faces || []).map(async (face: any) => {
      let parsedBbox: any = null;
      try {
        parsedBbox = face.bbox ? JSON.parse(face.bbox) : null;
      } catch {
        parsedBbox = null;
      }
      const hasBox = Boolean(parsedBbox && Number(parsedBbox.width) > 0 && Number(parsedBbox.height) > 0);
      const personId = Number(face.person_id || 0) || null;
      let thumbnail = hasBox ? ((await getFaceThumbnail(Number(face.id))) || '') : '';
      if (!thumbnail && personId) {
        thumbnail = (await getPersonThumbnail(personId)) || '';
      }
      return {
        id: Number(face.id),
        file_id: fileId,
        person_id: personId,
        person_name: face.person_name || null,
        person_face_count: face.person_face_count != null ? Number(face.person_face_count) : null,
        confirmed: Boolean(face.confirmed),
        kind: face.kind || 'face',
        manual: Boolean(parsedBbox?.manual || !hasBox),
        thumbnail,
      };
    }),
  );
  if (seq !== filePersonsRequestSeq) return;
  // Named people first, unknown faces last.
  fileFaces.value = loaded.sort((a, b) => Number(!a.person_id) - Number(!b.person_id));
}

const assignFace = ref<AssignFaceTarget | null>(null);

function openAssignFace(face: FileFace) {
  assignFace.value = {
    id: face.id,
    file_id: face.file_id,
    person_id: face.person_id,
    person_name: face.person_name,
    person_face_count: face.person_face_count,
    thumbnail: face.thumbnail,
    kind: face.kind,
    manual: face.manual,
  };
}

const fileFacesSectionLabelKey = computed(() => {
  const hasPets = fileFaces.value.some((f: any) => f.kind === 'pet');
  const hasPeople = fileFaces.value.some((f: any) => f.kind !== 'pet');
  if (hasPets && hasPeople) return 'menu.person.people_and_pets';
  if (hasPets) return 'menu.person.kind_pets';
  if (!hasPeople && config.main.sidebarIndex === SIDEBAR.PERSON && config.settings.personKind === 'pet') {
    return 'menu.person.kind_pets';
  }
  return 'sidebar.people';
});

function openAddManualFace() {
  const fileId = Number(props.fileInfo?.id || 0);
  if (!fileId) return;
  assignFace.value = {
    id: null,
    file_id: fileId,
    person_id: null,
    person_name: null,
    thumbnail: '',
    kind: config.main.sidebarIndex === SIDEBAR.PERSON && config.settings.personKind === 'pet' ? 'pet' : 'person',
    manual: true,
    norm_bbox: null,
  };
}

async function handleScanFileFaces() {
  const fileId = Number(props.fileInfo?.id || 0);
  if (!fileId || isScanningFaces.value) return;
  isScanningFaces.value = true;
  try {
    const res: any = await scanFileFaces(fileId);
    const added = Number(res?.added || 0);
    const matched = Number(res?.matched || 0);
    if (added > 0) {
      void tauriEmit(PERSONS_CHANGED_EVENT, { fileId });
      await loadFilePersons(fileId);
      toast.success(
        matched > 0
          ? t('menu.person.scan_photo_found_matched', { count: added, matched })
          : t('menu.person.scan_photo_found', { count: added }),
      );
    } else {
      toast.info(t('menu.person.scan_photo_none'));
    }
  } catch (error) {
    console.error('Failed to scan media for faces:', error);
    toast.error(t(isVideoFile.value ? 'menu.person.scan_video_failed' : 'menu.person.scan_photo_failed'));
  } finally {
    isScanningFaces.value = false;
  }
}

function onFaceChanged(payload: { personId: number | null; message: string; undoId?: number | null }) {
  assignFace.value = null;
  showFaceUndoToast(t, payload.message, payload.undoId);
  void loadFilePersons(Number(props.fileInfo?.id || 0));
}

onMounted(async () => {
  try {
    unlistenFileInfoPersonsChanged = await listen(PERSONS_CHANGED_EVENT, () => {
      void loadFilePersons(Number(props.fileInfo?.id || 0));
    });
  } catch {
    // ignore in non-Tauri environments
  }
});

onBeforeUnmount(() => {
  unlistenFileInfoPersonsChanged?.();
  unlistenFileInfoPersonsChanged = null;
});

watch(() => props.fileInfo?.id, (id, _previous, onCleanup) => {
  fileFaces.value = [];
  if (!id) return;
  const timer = setTimeout(() => void loadFilePersons(Number(id)), 120);
  onCleanup(() => {
    clearTimeout(timer);
    filePersonsRequestSeq++;
  });
}, { immediate: true });

function navigatePerson(person: { id: number; name: string; kind?: 'person' | 'pet' }) {
  if (!person?.id) return;
  emit('navigatePerson', { personId: person.id, personName: person.name, personKind: person.kind || 'person' });
}

defineExpose({
  quickSave
});
</script>
