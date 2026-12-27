import { readFile } from 'node:fs/promises';
import { computed, nextTick, reactive, ref, watch } from 'vue';
import ts from 'typescript';
import assert from 'node:assert/strict';
import test from 'node:test';
import { duplicateSync } from '../src/common/duplicateSync.js';

test('imports during analysis coalesce and only the latest pass publishes results', async () => {
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  let revision = 1;
  const started = [], published = [];
  const sync = duplicateSync(async current => {
    const batch = revision;
    started.push(batch);
    await gate;
    if (current()) published.push(batch);
  }, assert.fail);
  const first = sync.refresh();
  revision++;
  sync.refresh();
  revision++;
  sync.refresh();
  assert.deepEqual(started, [1]);
  release();
  await first;
  assert.deepEqual(started, [1, 3]);
  assert.deepEqual(published, [3]);
});

test('switching libraries drops queued analysis and stale results', async () => {
  const calls = [];
  const sync = duplicateSync(async current => {
    calls.push('start');
    await Promise.resolve();
    if (current()) calls.push('publish');
  }, assert.fail);
  const pending = sync.refresh();
  sync.refresh();
  sync.stop();
  await pending;
  await sync.refresh();
  assert.deepEqual(calls, ['start']);
});

test('a new import retries after an analysis error', async () => {
  let tries = 0;
  const errors = [];
  const sync = duplicateSync(async () => {
    if (++tries === 1) throw new Error('offline');
  }, error => errors.push(error.message));
  await sync.refresh();
  await sync.refresh();
  assert.equal(tries, 2);
  assert.deepEqual(errors, ['offline']);
});

test('stored results load without rescanning, imports rescan in background, and merges do not rescan', async () => {
  const source = await readFile(new URL('../src/components/DedupPane.vue', import.meta.url), 'utf8');
  const script = source.slice(source.indexOf('const props = defineProps'), source.indexOf('defineExpose('));
  const query = { searchFileType: 0, isFavorite: false };
  const props = reactive({
    panelOpen: false,
    dedupScanKey: 'library:1|raw-pairs:false',
    similarScanKey: 'library:1|raw-pairs:false|threshold:0.93',
    refreshTick: 0,
    similarityThreshold: 0.93,
    dedupQueryParams: query,
  });
  const calls = [];
  let hasStored = true;
  let scanned;
  const listeners = new Map();
  const bindings = {
    computed, nextTick, ref, watch, duplicateSync, defineProps: () => props, defineEmits: () => () => {},
    config: { dedup: {}, settings: { groupRawJpegPairs: false, thumbnailSize: 256 } },
    libConfig: { _libraryId: '1' },
    DEDUP_THUMBNAIL_PAGE_SIZE: 100,
    SIMILAR_SCAN: { PAGE_SIZE: 100 },
    listen: async (name, cb) => { listeners.set(name, cb); return () => listeners.delete(name); },
    onMounted: () => {},
    onUnmounted: () => {},
    similarHasScan: async key => { calls.push(['hasScan', key]); return hasStored; },
    dedupGetOverview: async () => {
      calls.push(['overview']);
      return { total_groups: 1, total_files: 1, total_reclaimable_bytes: 10, pair_match_ids: [] };
    },
    dedupListGroups: async () => { calls.push(['listExact']); return []; },
    dedupGetScanStatus: async () => ({ state: 'finished', groups: 1 }),
    dedupStartScan: async params => calls.push(['hash', params]),
    similarGetScanStatus: async () => ({ state: 'finished', scopeKey: scanned }),
    similarStartScan: async (key, version, threshold, params) => {
      scanned = key;
      calls.push(['scan', key, threshold, params]);
    },
    similarListGroups: async (key, limit) => {
      calls.push(['list', key, limit]);
      return {
        items: [{ id: 10, file_count: 2, representative: { id: 1, file_path: '/a.jpg' } }],
        total: 1,
      };
    },
    similarGetGroup: async (id, key) => {
      calls.push(['getGroup', id, key]);
      return {
        id,
        items: [
          { file_id: 1, is_keep: 1, can_delete: false, file: { id: 1, file_path: '/a.jpg' } },
          { file_id: 2, is_keep: 0, can_delete: true, file: { id: 2, file_path: '/b.jpg' } },
        ],
      };
    },
    similarGetOverview: async () => ({ total_files: 2, total_size: 100 }),
    checkFileAccessibility: async () => true,
    setFileAccessibility: () => {},
    isOriginalUnavailable: () => false,
    getFileThumb: async () => null,
    getThumbUrl: () => '',
    getThumbnailDataUrl: () => '',
    getAlbum: async () => null,
    getMediaItemSize: () => 10,
    thumbnailPlaceholder: '',
  };
  const create = new Function(
    ...Object.keys(bindings),
    ts.transpile(script, { target: ts.ScriptTarget.ES2022 })
      + '; return { ensureLoaded, rescan, onMerged, handleDuplicatesDeleted, activeTab, isDedupLoading, similarLoading, isBackgroundScanning, similarGroups };',
  );
  const pane = create(...Object.values(bindings));

  // 1. Opening the app with stored results hydrates from SQLite with ZERO scan calls.
  pane.ensureLoaded();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(pane.isDedupLoading.value, false);
  assert.equal(calls.some(([op]) => op === 'hash' || op === 'scan'), false);
  assert.deepEqual(calls[0], ['hasScan', 'library:1|raw-pairs:false|threshold:0.93']);

  // 2. Opening the panel reads stored copies and switching tabs reads similar without scanning.
  props.panelOpen = true;
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(calls.some(([op]) => op === 'hash' || op === 'scan'), false);
  assert.equal(pane.similarGroups.value.length, 1);

  // 3. Merging a pair removes it in-place and does NOT trigger a rescan.
  const scanCountBeforeMerge = calls.filter(([op]) => op === 'hash' || op === 'scan').length;
  pane.onMerged([2], { id: 2, file_path: '/b.jpg' }, 1);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(calls.filter(([op]) => op === 'hash' || op === 'scan').length, scanCountBeforeMerge);
  assert.equal(pane.similarGroups.value.length, 0);

  // 4. An import triggers a background rescan without blocking the panel with a loading spinner.
  let loadingDuringBackgroundScan = false;
  const origStartScan = bindings.dedupStartScan;
  calls.length = 0;
  props.refreshTick++;
  await nextTick();
  loadingDuringBackgroundScan = pane.isDedupLoading.value || pane.similarLoading.value;
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(loadingDuringBackgroundScan, false);
  assert.equal(calls.some(([op]) => op === 'hash'), true);
  assert.equal(calls.some(([op]) => op === 'scan'), true);
  void origStartScan;

  // 5. Deleting a non-matched photo has no effect; deleting a matched photo refreshes stored groups without rescanning.
  calls.length = 0;
  await pane.handleDuplicatesDeleted({ libraryId: '1', affectedExact: false, affectedSimilar: false });
  assert.equal(calls.length, 0);
  await pane.handleDuplicatesDeleted({ libraryId: '1', affectedExact: false, affectedSimilar: true });
  assert.equal(calls.some(([op]) => op === 'hash' || op === 'scan'), false);
  assert.equal(calls.some(([op]) => op === 'list'), true);

  // 6. Switching to an unscanned scope runs an initial scan.
  hasStored = false;
  calls.length = 0;
  props.similarScanKey = 'library:1|raw-pairs:true|threshold:0.93';
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(calls.some(([op]) => op === 'hash'), true);
  assert.equal(calls.some(([op]) => op === 'scan'), true);
});
