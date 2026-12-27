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

test('the hidden pane scans the whole library and the two tabs read separate result sets', async () => {
  const source = await readFile(new URL('../src/components/DedupPane.vue', import.meta.url), 'utf8');
  const script = source.slice(source.indexOf('const props = defineProps'), source.indexOf('defineExpose('));
  const query = { searchFileType: 0, isFavorite: false };
  const props = reactive({ panelOpen: false, similarScanKey: 'first', similarityThreshold: 0.93, dedupQueryParams: query });
  const calls = [];
  let scanned;
  const bindings = {
    computed, nextTick, ref, watch, duplicateSync, defineProps: () => props, defineEmits: () => () => {},
    config: { dedup: {} }, libConfig: {}, DEDUP_THUMBNAIL_PAGE_SIZE: 100, SIMILAR_SCAN: { PAGE_SIZE: 100 },
    onMounted() {}, onUnmounted() {},
    dedupGetScanStatus: async () => ({ state: 'finished', groups: 1 }),
    dedupStartScan: async params => calls.push(['hash', params]),
    similarGetScanStatus: async () => ({ state: 'finished', scopeKey: scanned }),
    similarStartScan: async (key, version, threshold, params) => {
      scanned = key;
      calls.push(['scan', key, threshold, params]);
    },
    similarListGroups: async (key, limit) => {
      calls.push(['list', key, limit]);
      return { items: [], total: 1 };
    },
    similarGetOverview: async () => ({}),
  };
  const create = new Function(...Object.keys(bindings),
    ts.transpile(script, { target: ts.ScriptTarget.ES2022 }) + '; return { sync, activeTab };');
  const pane = create(...Object.values(bindings));
  await pane.sync.refresh();
  assert.deepEqual(calls, [['hash', query], ['scan', 'first', 0.93, query], ['list', 'first|exact', 1]]);
  props.panelOpen = true;
  await nextTick();
  assert.deepEqual(calls.at(-1), ['list', 'first|exact', 100]);
  pane.activeTab.value = 'similar';
  await nextTick();
  assert.deepEqual(calls.at(-1), ['list', 'first', 100]);
  props.panelOpen = false;
  props.similarScanKey = 'import';
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls.slice(-3), [['hash', query], ['scan', 'import', 0.93, query], ['list', 'import|exact', 1]]);
});
