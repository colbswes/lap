import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';

const source = await readFile(new URL('../src/components/AlbumList.vue', import.meta.url), 'utf8');
const content = await readFile(new URL('../src/components/Content.vue', import.meta.url), 'utf8');
const run = (code, bindings) => Function(...Object.keys(bindings), ts.transpile(code, {
  target: ts.ScriptTarget.ES2022,
}))(...Object.values(bindings));

test('album menu opens even when a disk probe never resolves', () => {
  const open = run(source.slice(source.indexOf('const getMoreMenuItems ='), source.indexOf('// Load cover thumbnail')) + '\nreturn getMoreMenuItems;', {
    isApplePhotosPath: () => false, refreshAlbumAccess: () => new Promise(() => {}),
    getAlbumStatus: () => "complete", isAlbumHidden: () => false, isAlbumQueued: () => false, t: k => k,
    localeMsg: { value: { menu: { album: { remove: 'Remove' } } } },
    IconEdit: {}, IconHide: {}, IconUnhide: {}, IconDownload: {}, IconUpdate: {}, IconRemove: {},
  });
  const items = open({ id: 42, is_accessible: false });
  assert.ok(Array.isArray(items));
  assert.ok(items.some(item => item.label === 'Remove' && !item.disabled));
  assert.ok(items.find(item => item.label === 'menu.album.import_folder').disabled);
});

test('album and subfolder catalog requests start before disk access checks', async () => {
  const branch = content.slice(content.indexOf('getAlbum(libConfig.album.id).then(async album =>'), content.indexOf('else if(newIndex === SIDEBAR.SMART_ALBUM)', content.indexOf('getAlbum(libConfig.album.id).then(async album =>')));
  for (const selected of [true, false]) {
    const calls = [];
    run(branch.slice(0, branch.lastIndexOf('});') + 3), {
      libConfig: { album: { id: 42, selected, folderPath: '/p/sub' } },
      requestId: 1, currentContentRequestId: 1, contentTitle: {}, isCurrentFolderMissing: {},
      getAlbum: async () => ({ id: 42, path: '/p', name: 'Pictures' }),
      config: { settings: { showSubfolderFiles: false } }, formatFolderBreadcrumb: () => 'sub',
      checkAlbumAccessibility: () => new Promise(() => {}),
      getFileList: params => calls.push(params),
    });
    await Promise.resolve();
    assert.deepEqual(calls, [selected ? { searchAllSubfolders: '/p' } : { searchFolder: '/p/sub' }]);
  }
});

test('root folder offers catalog removal without waiting on clipboard or filesystem', async () => {
  const folder = await readFile(new URL('../src/components/AlbumFolder.vue', import.meta.url), 'utf8');
  const events = [];
  const open = run(folder.slice(folder.indexOf('const getMenuItemsForFolder ='), folder.indexOf('/// click folder to select')) + '\nreturn getMenuItemsForFolder;', {
    props: { rootPath: '/Pictures', unavailable: false },
    isApplePhotosPath: () => false, isFolderUnavailable: () => false,
    hasImportableClipboard: () => new Promise(() => {}), isDirectoryAccessible: () => new Promise(() => {}),
    localeMsg: { value: { menu: { meta: {}, file: {}, album: { remove: 'Remove' } } } },
    t: k => k, getShortcutLabel: () => '', DEFAULT_PLATFORM: 'linux', isMac: false,
    refreshingSubfolderPaths: { value: new Set() }, emit: event => events.push(event),
    IconHeart: {}, IconNewFolder: {}, IconRename: {}, IconDownload: {}, IconClipboard: {},
    IconFolderArrowRight: {}, IconRefresh: {}, IconFolderOff: {}, IconTrash: {},
  });
  const items = open({ path: '/Pictures' });
  assert.ok(Array.isArray(items));
  items.at(-1).action();
  assert.deepEqual(events, ['removeAlbum']);
});

test('resume shows catalog rows even before discovery reports progress', async () => {
  const start = content.indexOf('function enterScanStreamingMode(');
  const end = content.indexOf('async function pullScanStreamingDelta(', start);
  const calls = [];
  const bindings = Object.fromEntries([
    'scanStreamAlbumId', 'totalFileCount', 'totalFileSize', 'selectedItemIndex', 'isLoading',
    'hasLoadedInitialResult', 'contentReady', 'currentQuerySource', 'currentSmartQueryParams',
    'currentCollectionId', 'currentSearchFileIds', 'currentQueryParams', 'timelineData',
  ].map(key => [key, { value: null }]));
  const enter = run(content.slice(start, end) + '\nreturn enterScanStreamingMode;', {
    ...bindings, currentContentRequestId: 1, visibleRangeSeqId: 0, lastVisibleRange: {},
    invalidateThumbnailRequests() {}, syncScanStreamingTitle() {}, clearSelectionForFileListUpdate() {},
    clearContentRows() {}, buildScanStreamQueryParams: () => ({}), isScanStreamingMode: { value: true },
    getQueryCountAndSum: async () => [16388, 0], pullScanStreamingDelta: (...args) => calls.push(args),
  });
  enter(42);
  await Promise.resolve();
  assert.equal(bindings.contentReady.value, false);
  assert.deepEqual(calls, [[42, 16388]]);
});
