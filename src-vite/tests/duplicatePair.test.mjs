import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';
import { computed, reactive, ref } from 'vue';

const pair = await readFile(new URL('../src/components/DuplicatePair.vue', import.meta.url), 'utf8');
const pane = await readFile(new URL('../src/components/DedupPane.vue', import.meta.url), 'utf8');
const code = ts.transpile(
  pane.slice(pane.indexOf('function canMergePair('), pane.indexOf('function onMerged(')) +
  pair.slice(pair.indexOf('const toast ='), pair.indexOf('</script>')),
  { target: ts.ScriptTarget.ES2022 },
);

function fixture() {
  const calls = [];
  const props = reactive({
    scope: 'library|exact',
    group: { id: 7, items: [1, 2].map(id => ({
      file_id: id, is_keep: id === 1 ? 1 : 0, can_delete: false,
      file: { name: String(id), media_subtype: 'live_photo', live_photo_video_id: id + 2,
        file_path: '/.lap-apple-photos/1/' + id },
    })) },
    async setKeeper(group, id) {
      assert.equal(group, 7);
      for (const item of props.group.items) item.is_keep = Number(item.file_id === id);
      props.group.items.reverse();
    },
  });
  const values = {
    props, ref, computed, libConfig: { _libraryId: 'library' },
    useToast: () => ({ success() {}, error: assert.fail }), useI18n: () => ({ t: key => key }),
    isApplePhotosPath: path => path.startsWith('/.lap-apple-photos/'),
    isOriginalUnavailable: file => file.offline,
    dedupMergePair: async request => { calls.push(request); return [1, 3]; },
    emit: (...args) => calls.push(args),
  };
  const create = new Function(...Object.keys(values), code + ';return { choose, selectCard, merge, rows, canMergePair };');
  return { ...create(...Object.values(values)), props, calls };
}

test('a Photos Live pair uses one stable Keep choice even when bulk delete is prohibited', async () => {
  const { canMergePair, props, choose, rows, merge, calls } = fixture();
  assert.equal(canMergePair(props.group), true);
  const choosing = choose(2);
  await merge();
  assert.equal(calls.length, 0);
  await choosing;
  assert.deepEqual(rows.value.map(row => row.file_id), [1,2]);
  await Promise.all([merge(), merge()]);
  assert.deepEqual(calls[0], ['preview', 1, undefined]);
  assert.deepEqual(calls[1], {
    libraryId: 'library', groupId: 7, visualScope: 'library|exact',
    keepId: 2, otherId: 1, keepPath: '/.lap-apple-photos/1/2', otherPath: '/.lap-apple-photos/1/1',
  });
  assert.deepEqual(calls[2], ['merged', [1,3], rows.value[0].file, 2]);
  assert.equal(calls.length, 3);
});

test('offline originals and an unpreserved motion clip block merge', async () => {
  const { rows, merge, calls } = fixture();
  rows.value[0].file.offline = true;
  await merge();
  rows.value[0].file.offline = false;
  rows.value[0].file.media_subtype = null;
  await merge();
  assert.equal(calls.length, 0);
});

test('multi-item sets and linked local components retain their existing review controls', () => {
  const { canMergePair, props } = fixture();
  const group = props.group;
  group.items[0].file.file_path = '/local/file.heic';
  assert.equal(canMergePair(group), false);
  group.items[0].file.live_photo_video_id = null;
  group.items[0].file.media_subtype = 'raw_jpeg_pair';
  assert.equal(canMergePair(group), false);
  group.items[0].file.media_subtype = null;
  group.items.push(group.items[1]);
  assert.equal(canMergePair(group), false);
});

test('clicking either pair card previews that image and switches keep when needed', async () => {
  const { selectCard, rows, calls } = fixture();
  selectCard(rows.value[0]);
  assert.deepEqual(calls, [['preview', 1, undefined]]);
  selectCard(rows.value[1]);
  await Promise.resolve();
  assert.deepEqual(calls, [['preview', 1, undefined], ['preview', 2, undefined]]);
  assert.equal(rows.value.find(row => row.file_id === 2).is_keep, 1);
});
