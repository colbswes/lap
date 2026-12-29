<template>
  <div v-if="!isReady || (isMainWindow && !uiStore.startupReady)" class="fixed inset-0 z-[1000] flex items-center justify-center bg-base-300" role="status" aria-label="Loading" data-tauri-drag-region>
    <span class="loading loading-spinner loading-lg text-primary" aria-hidden="true"></span>
  </div>
  <template v-if="isReady">
    <router-view />
    <ToastContainer />
    <CoreModelDownloads v-if="isMainWindow" />
  </template>
</template>
 
<script setup>
import { ref, watch, onMounted, onUnmounted, nextTick } from 'vue';
import { useI18n } from 'vue-i18n';
import { emit, listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { useConfigStore } from '@/stores/configStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useUIStore } from '@/stores/uiStore';
import { clearIndexRecoveryInfo } from '@/common/api';
import { isMac, SCALE_VALUES } from '@/common/utils';
import { useAppTheme } from '@/composables/useAppearance';
import { matchesShortcut } from '@/common/shortcuts';
import CoreModelDownloads from '@/components/CoreModelDownloads.vue';
import ToastContainer from '@/components/ToastContainer.vue';
import { isTextEditable, selectAllInFocusedTextField } from '@/common/textSelectAll';
import { performFaceUndo } from '@/common/faceUndo';

const { t } = useI18n();
const libConfig = useLibraryStore();
const isReady = ref(false);
const config = useConfigStore();
useAppTheme();
const uiStore = useUIStore();
const isMainWindow = getCurrentWebviewWindow().label === 'main';
let unlistenMainCloseRequested = null;
let isHandlingMainClose = false;
let unlistenMenuSelectAll = null;
let unlistenMenuUndo = null;

// Auto-save library state when any config changes
watch(() => libConfig.$state, () => {
  if (libConfig._initialized) {
    libConfig.save();
  }
}, { deep: true });

watch(
  () => Number(config.settings.scale || 1),
  (newScale) => {
    const win = getCurrentWebviewWindow();
    if (win.label === 'main') {
      applyMainWindowScale(newScale);
    }
  }
);

watch(
  () => config.settings.importXmpSidecars,
  (importXmp) => {
    void invoke('set_xmp_import_settings', {
      importXmpSidecars: Boolean(importXmp ?? true),
    }).catch(console.error);
  },
  { immediate: true }
);

onMounted(async () => {
  const win = getCurrentWebviewWindow();
  // The native Edit > Select All item owns Cmd-A on macOS, so text fields in
  // every window need the menu event routed back to them.
  unlistenMenuSelectAll = await listen('menu-select-all', () => {
    if (document.hasFocus()) selectAllInFocusedTextField();
  });
  unlistenMenuUndo = await listen('menu-undo', () => {
    if (!document.hasFocus()) return;
    if (isTextEditable(document.activeElement)) {
      document.execCommand('undo');
      return;
    }
    if (uiStore.isInputActive('EditImage') || uiStore.isInputActive('AssignFaceDialog')) return;
    void performFaceUndo(t, { silentWhenEmpty: true });
  });
  window.addEventListener('keydown', handleUndoShortcut);
  if (win.label === 'main') {
    window.addEventListener('keydown', handleKeyDown, { capture: true });
    applyMainWindowScale(Number(config.settings.scale || 1));
    if (import.meta.env.PROD) {
      window.addEventListener('contextmenu', handleContextMenu);
    }
    if (typeof win.onCloseRequested === 'function') {
      unlistenMainCloseRequested = await win.onCloseRequested(async (event) => {
        if (isHandlingMainClose) return;
        isHandlingMainClose = true;

        try {
          event.preventDefault();

          if (isMac) {
            // macOS convention: close hides the window; the app stays alive and
            // can be reopened from the Dock. Quitting still uses the native menu.
            await win.hide();
            return;
          }

          try {
            if (libConfig._initialized) {
              // Mark scanning as paused so it won't auto-resume on restart
              if (libConfig.index.status === 1) {
                libConfig.index.status = 2;
              }
              // Normal close → clear recovery trace (crash leaves it intact)
              await clearIndexRecoveryInfo();
              await libConfig.save();
            }
          } finally {
            await win.close();
          }
        } finally {
          isHandlingMainClose = false;
        }
      });
    } else {
      unlistenMainCloseRequested = await win.listen('tauri://close-requested', async () => {
        if (isMac) {
          await win.hide();
        } else if (libConfig._initialized) {
          // Mark scanning as paused so it won't auto-resume on restart
          if (libConfig.index.status === 1) {
            libConfig.index.status = 2;
          }
          await clearIndexRecoveryInfo();
          await libConfig.save();
        }
      });
    }
  }

  // Show the themed loading screen while library and first-content loading run.
  if (isMainWindow) {
    await nextTick();
    await win.show();
    performance.mark('startup-window-shown');
    void invoke('record_startup_stage', { stage: 'window-shown' }).catch(console.error);
  }

  // Initialize library state from backend
  try {
    await libConfig.init();
  } catch (error) {
    console.error('[App] Library initialization failed:', error);
    // Continue anyway - user can retry from UI
  } finally {
    isReady.value = true;
    if (win.label === 'main') {
      performance.mark('startup-library-state-ready');
      void invoke('record_startup_stage', { stage: 'library-state-ready' }).catch(console.error);
    }
  }
});

onUnmounted(async () => {
  const win = getCurrentWebviewWindow();
  window.removeEventListener('keydown', handleUndoShortcut);
  if (win.label === 'main') {
    window.removeEventListener('keydown', handleKeyDown, { capture: true });
    document.documentElement.style.fontSize = '';
    if (import.meta.env.PROD) {
      window.removeEventListener('contextmenu', handleContextMenu);
    }
  }
  unlistenMainCloseRequested?.();
  unlistenMainCloseRequested = null;
  unlistenMenuSelectAll?.();
  unlistenMenuSelectAll = null;
  unlistenMenuUndo?.();
  unlistenMenuUndo = null;
});

const handleUndoShortcut = (event) => {
  if (event.defaultPrevented || event.altKey || event.shiftKey) return;
  const modPressed = isMac ? (event.metaKey && !event.ctrlKey) : (event.ctrlKey && !event.metaKey);
  if (!modPressed) return;
  if (event.key?.toLowerCase() !== 'z' && event.code !== 'KeyZ') return;
  if (isTextEditable(document.activeElement)) return;
  if (uiStore.isInputActive('EditImage') || uiStore.isInputActive('AssignFaceDialog')) return;
  event.preventDefault();
  void performFaceUndo(t, { silentWhenEmpty: true });
};

const handleKeyDown = (event) => {
  if (handleMainWindowScaleShortcut(event)) {
    return;
  }

  if (!isMac && matchesShortcut('app.preferences', event)) {
    event.preventDefault();
    event.stopPropagation();
    emit('app-open-preferences');
    return;
  }

  // Inputs that handle their own keys must not trigger global shortcuts (Enter is file.rename on
  // macOS). SearchBox/MoveTo/ImportOrganize are deliberately excluded — they rely on this channel.
  const uiStore = useUIStore();
  // MoveTo buttons activate locally; forwarding Enter would also confirm the move.
  if (
    event.key === 'Enter' && uiStore.isInputActive('MoveTo') &&
    event.target instanceof Element && event.target.closest('button, [role="button"]')
  ) return;
  if (
    uiStore.isInputActive('MessageBox') ||
    uiStore.isInputActive('FileInfo-rename') ||
    uiStore.isInputActive('FileInfo-metadata') ||
    uiStore.isInputActive('AlbumFolder-new') ||
    uiStore.isInputActive('AlbumFolder-rename')
  ) return;

  emit('global-keydown', {
    key: event.key,
    code: event.code,
    repeat: event.repeat,
    altKey: event.altKey,
    ctrlKey: event.ctrlKey,
    metaKey: event.metaKey,
    shiftKey: event.shiftKey,
  });
};

function normalizeScale(value) {
  return SCALE_VALUES.find((item) => item === Number(value)) ?? 1;
}

function applyMainWindowScale(scale) {
  const normalizedScale = normalizeScale(scale);
  document.documentElement.style.fontSize = `${normalizedScale * 16}px`;
}

function handleMainWindowScaleShortcut(event) {
  const win = getCurrentWebviewWindow();
  if (win.label !== 'main') return false;

  const isScaleUp = matchesShortcut('app.scale.increase', event);
  const isScaleDown = matchesShortcut('app.scale.decrease', event);
  const isScaleReset = matchesShortcut('app.scale.reset', event);

  if (!isScaleUp && !isScaleDown && !isScaleReset) return false;

  event.preventDefault();
  event.stopPropagation();

  const currentScale = normalizeScale(config.settings.scale || 1);
  const currentIndex = SCALE_VALUES.indexOf(currentScale);
  let nextScale = currentScale;

  if (isScaleReset) {
    nextScale = 1;
  } else if (isScaleUp) {
    nextScale = SCALE_VALUES[Math.min(currentIndex + 1, SCALE_VALUES.length - 1)];
  } else if (isScaleDown) {
    nextScale = SCALE_VALUES[Math.max(currentIndex - 1, 0)];
  }

  if (nextScale !== currentScale) {
    config.setScale(nextScale);
  }
  applyMainWindowScale(nextScale);
  return true;
}

const handleContextMenu = (e) => {
  e.preventDefault();
};

</script>
