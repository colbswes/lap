<template>
  <div class="flex flex-col space-y-2 select-text">
    <section aria-labelledby="phone-import-heading" class="rounded-box p-3 space-y-3 bg-base-300/30 border border-base-content/5 shadow-sm">
      <h2 id="phone-import-heading" class="font-bold uppercase text-[10px] tracking-widest text-base-content/50">{{ $t('settings.phone_import.section_receiver') }}</h2>
      <div v-if="info && !info.supported" class="text-sm">{{ $t('settings.phone_import.unsupported') }}</div>
      <template v-else-if="info">
        <div class="flex items-center justify-between gap-4">
          <label for="phone-import-enabled" class="min-w-0 flex flex-col gap-1 text-sm leading-5">
            <span>{{ $t('settings.phone_import.enable') }}</span>
            <span id="phone-import-hint" class="text-xs text-base-content/60">{{ $t('settings.phone_import.enable_hint') }}</span>
          </label>
          <div class="flex items-center gap-2 shrink-0">
            <span class="text-xs" :class="info.running ? 'text-success' : 'text-base-content/40'">
              {{ $t(info.running ? 'settings.phone_import.status_running' : 'settings.phone_import.status_stopped') }}
            </span>
            <input
              id="phone-import-enabled"
              type="checkbox"
              class="toggle toggle-primary toggle-sm"
              :checked="info.enabled"
              :disabled="busy"
              aria-describedby="phone-import-hint"
              @change="setEnabled(($event.target as HTMLInputElement).checked)"
            />
          </div>
        </div>

        <div class="flex flex-col gap-1 text-sm">
          <span>{{ $t('settings.phone_import.address') }}</span>
          <div v-for="url in info.urls" :key="url" class="flex items-center gap-2">
            <code class="flex-1 min-w-0 truncate rounded bg-base-100/40 px-2 py-1 text-xs">{{ url }}</code>
            <button type="button" class="btn btn-xs" @click="copy(url)">{{ copied === url ? $t('settings.phone_import.copied') : $t('settings.phone_import.copy') }}</button>
          </div>
          <span class="text-xs text-base-content/60">{{ $t('settings.phone_import.address_hint') }}</span>
        </div>

        <div class="flex flex-col gap-1 text-sm">
          <span>{{ $t('settings.phone_import.token') }}</span>
          <div class="flex items-center gap-2">
            <code class="flex-1 min-w-0 truncate rounded bg-base-100/40 px-2 py-1 text-xs">{{ info.token }}</code>
            <button type="button" class="btn btn-xs" @click="copy(info.token)">{{ copied === info.token ? $t('settings.phone_import.copied') : $t('settings.phone_import.copy') }}</button>
            <button type="button" class="btn btn-xs" :disabled="busy" @click="regenerate">{{ $t('settings.phone_import.regenerate') }}</button>
          </div>
          <span class="text-xs text-base-content/60">{{ $t('settings.phone_import.token_hint') }}</span>
        </div>
        <div v-if="error" class="text-xs text-error">{{ error }}</div>
      </template>
    </section>

    <section v-if="info?.supported" aria-labelledby="phone-pair-heading" class="rounded-box p-3 space-y-2 bg-base-300/30 border border-base-content/5 shadow-sm">
      <h2 id="phone-pair-heading" class="font-bold uppercase text-[10px] tracking-widest text-base-content/50">{{ $t('settings.phone_import.section_pair') }}</h2>
      <div class="flex items-start gap-4">
        <svg
          v-if="qr"
          :viewBox="`0 0 ${qr.size} ${qr.size}`"
          class="w-44 h-44 shrink-0 rounded-box bg-white"
          shape-rendering="crispEdges"
          role="img"
          :aria-label="$t('settings.phone_import.qr_label')"
        >
          <path :d="qr.path" fill="#000" />
        </svg>
        <div class="flex flex-col gap-2 min-w-0">
          <p class="text-sm">{{ $t('settings.phone_import.qr_hint') }}</p>
          <p class="text-xs text-base-content/60">{{ $t('settings.phone_import.pair_hint') }}</p>
          <button type="button" class="btn btn-sm self-start" :disabled="!pairingLink" @click="copy(pairingLink)">
            {{ copied === pairingLink ? $t('settings.phone_import.copied') : $t('settings.phone_import.copy_pair') }}
          </button>
        </div>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import qrcode from 'qrcode-generator';

interface PhoneImportInfo {
  enabled: boolean;
  running: boolean;
  supported: boolean;
  port: number;
  token: string;
  urls: string[];
}

const info = ref<PhoneImportInfo | null>(null);
const busy = ref(false);
const error = ref('');
const copied = ref('');
// Read by the iOS app from the clipboard; every address is included so it can fall back from .local to the IP.
const pairingLink = computed(() => {
  if (!info.value?.urls.length) return '';
  const params = new URLSearchParams({ token: info.value.token });
  info.value.urls.forEach(url => params.append('url', url));
  return `lap://pair?${params}`;
});

// Scanning with the iPhone Camera opens the Lap app via its lap:// URL scheme.
const qr = computed(() => {
  if (!pairingLink.value) return null;
  const code = qrcode(0, 'M');
  code.addData(pairingLink.value);
  code.make();
  const count = code.getModuleCount();
  const margin = 2;
  let path = '';
  for (let row = 0; row < count; row++) {
    for (let col = 0; col < count; col++) {
      if (code.isDark(row, col)) path += `M${col + margin} ${row + margin}h1v1h-1z`;
    }
  }
  return { size: count + margin * 2, path };
});

async function run(command: string, args?: Record<string, unknown>) {
  busy.value = true;
  error.value = '';
  try {
    info.value = await invoke<PhoneImportInfo>(command, args);
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

const setEnabled = (enabled: boolean) => run('set_phone_import_enabled', { enabled });
const regenerate = () => run('regenerate_phone_import_token');

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    copied.value = text;
    window.setTimeout(() => { if (copied.value === text) copied.value = ''; }, 1500);
  } catch (e) {
    error.value = String(e);
  }
}

onMounted(() => run('get_phone_import_info'));
</script>
