import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { reactive, ref, computed, watch, nextTick, effectScope } from 'vue';
import ts from 'typescript';

function loadTsModule(relativePath, bindings = {}) {
  const source = readFileSync(new URL(relativePath, import.meta.url), 'utf8')
    .replace(/^import[\s\S]*?;\n/gm, '')
    .replace(/^export\s+(?=(?:async\s+)?function|const|let|var|class)/gm, '')
    .replace(/^export\s+interface[\s\S]*?\n\}\n/gm, '')
    .replace(/^export\s+type[\s\S]*?;\n/gm, '');
  const transpiled = ts.transpile(source, { target: ts.ScriptTarget.ES2022 });
  const exportNames = [...readFileSync(new URL(relativePath, import.meta.url), 'utf8')
    .matchAll(/^export\s+(?:async\s+)?(?:function|const)\s+(\w+)/gm)].map(m => m[1]);
  return new Function(...Object.keys(bindings), `${transpiled}\nreturn { ${exportNames.join(', ')} };`)(...Object.values(bindings));
}

const constants = loadTsModule('../src/common/constants.ts');
const initialScroll = loadTsModule('../src/common/initialScroll.ts', {
  DATE_SORT: constants.DATE_SORT,
  GROUP: constants.GROUP,
  LIB_ITEM: constants.LIB_ITEM,
  SIDEBAR: constants.SIDEBAR,
});

const { isNewestAtBottomSort, defaultInitialItemIndex } = initialScroll;
const { GROUP, LIB_ITEM, SIDEBAR } = constants;

test('isNewestAtBottomSort matches ungrouped date ascending sorts only', () => {
  const base = {
    isScanStreaming: false,
    querySource: 'query',
    grouped: false,
    groupBy: GROUP.NONE,
    sortType: 0,
    sortOrder: 0,
    calendarSort: 0,
    isEventContent: false,
    sidebarIndex: SIDEBAR.ALBUM,
    libraryItem: LIB_ITEM.ALL,
  };

  // Taken Date (0), Created Date (1), Modified Date (2) ascending -> newest at bottom
  for (const sortType of [0, 1, 2]) {
    assert.equal(isNewestAtBottomSort({ ...base, sortType, sortOrder: 0 }), true);
    assert.equal(isNewestAtBottomSort({ ...base, sortType, sortOrder: 1 }), false);
  }

  // Non-date sorts: Name (3), Size (4), Dimension (5), Duration (6), Random (7), Added (8)
  for (const sortType of [3, 4, 5, 6, 7, 8]) {
    assert.equal(isNewestAtBottomSort({ ...base, sortType, sortOrder: 0 }), false);
    assert.equal(isNewestAtBottomSort({ ...base, sortType, sortOrder: 1 }), false);
  }

  // Collections and custom smart albums respect their active sort
  assert.equal(isNewestAtBottomSort({ ...base, querySource: 'collection', sortType: 0, sortOrder: 0 }), true);
  assert.equal(isNewestAtBottomSort({ ...base, querySource: 'smart', sortType: 1, sortOrder: 0 }), true);
  assert.equal(isNewestAtBottomSort({ ...base, querySource: 'smart', sortType: 0, sortOrder: 1 }), false);

  // Search and scan streaming never default to bottom
  assert.equal(isNewestAtBottomSort({ ...base, querySource: 'search', sortType: 0, sortOrder: 0 }), false);
  assert.equal(isNewestAtBottomSort({ ...base, isScanStreaming: true, sortType: 0, sortOrder: 0 }), false);
});

test('isNewestAtBottomSort matches date groupings only when ordered chronologically ascending', () => {
  const base = {
    isScanStreaming: false,
    querySource: 'query',
    grouped: true,
    groupBy: GROUP.DAY,
    sortType: 0,
    sortOrder: 0,
    calendarSort: 0,
    isEventContent: false,
    sidebarIndex: SIDEBAR.ALBUM,
    libraryItem: LIB_ITEM.ALL,
  };

  // Day / Month / Year groupings follow calendarSort parity (even = ASC, odd = DESC)
  for (const groupBy of [GROUP.DAY, GROUP.MONTH, GROUP.YEAR]) {
    for (const calendarSort of [0, 2, 4]) {
      assert.equal(isNewestAtBottomSort({ ...base, groupBy, calendarSort }), true);
    }
    for (const calendarSort of [1, 3, 5]) {
      assert.equal(isNewestAtBottomSort({ ...base, groupBy, calendarSort }), false);
    }
  }

  // Events and On This Day force descending date grouping (newest at top)
  assert.equal(isNewestAtBottomSort({ ...base, groupBy: GROUP.DAY, calendarSort: 0, isEventContent: true }), false);
  assert.equal(isNewestAtBottomSort({ ...base, groupBy: GROUP.YEAR, calendarSort: 0, sidebarIndex: SIDEBAR.LIBRARY, libraryItem: LIB_ITEM.TODAY }), false);

  // Non-date groupings never default to bottom even if items within groups sort by date asc
  for (const groupBy of [GROUP.FOLDER, GROUP.LOCATION, GROUP.CAMERA, GROUP.LENS, GROUP.FILE_TYPE]) {
    assert.equal(isNewestAtBottomSort({ ...base, groupBy, calendarSort: 0, sortType: 0, sortOrder: 0 }), false);
  }
});

test('defaultInitialItemIndex selects the last item when newest is at the bottom', () => {
  assert.equal(defaultInitialItemIndex(0, true), -1);
  assert.equal(defaultInitialItemIndex(0, false), -1);
  assert.equal(defaultInitialItemIndex(5, true), 4);
  assert.equal(defaultInitialItemIndex(5, false), 0);
});

test('VirtualScroll mounts at the bottom, stays pinned during geometry hydration, and releases on user scroll', async () => {
  const virtualSource = readFileSync(new URL('../src/components/VirtualScroll.vue', import.meta.url), 'utf8');
  const scriptStart = virtualSource.indexOf('<script setup lang="ts">') + '<script setup lang="ts">'.length;
  const scriptEnd = virtualSource.indexOf('</script>');
  const scriptBody = virtualSource.slice(scriptStart, scriptEnd)
    .replace(/^import[\s\S]*?;\n/gm, '')
    .replace(/const props = withDefaults\(defineProps<[\s\S]*?>\(\), \{[\s\S]*?\}\);/, '')
    .replace(/const emit = defineEmits\([\s\S]*?\);/, '')
    .replace(/defineExpose\([\s\S]*?\);/, '');

  const props = reactive({
    items: Array.from({ length: 100 }, (_, id) => ({ id })),
    itemSize: 100,
    itemSecondarySize: 100,
    gridItems: 1,
    direction: 'vertical',
    keyField: 'id',
    pinnedIndex: -1,
    buffer: 2,
    emitUpdate: true,
    geometry: undefined,
    contentHeight: 10000,
    transition: false,
    initialScrollToBottom: true,
  });

  const events = [];
  const emitted = (name, ...args) => events.push([name, ...args]);

  let scrollTop = 0;
  let scrollHeight = 10000;
  const scrollerEl = {
    get scrollTop() { return scrollTop; },
    set scrollTop(v) { scrollTop = Math.max(0, Math.min(v, Math.max(0, scrollHeight - this.clientHeight))); },
    scrollLeft: 0,
    clientHeight: 500,
    clientWidth: 800,
    get scrollHeight() { return scrollHeight; },
    scrollWidth: 800,
  };

  let mountedHook = null;
  class FakeResizeObserver {
    observe() {}
    disconnect() {}
  }

  const scope = effectScope();
  const api = scope.run(() => new Function(
    'ref', 'computed', 'watch', 'onMounted', 'onBeforeUnmount', 'nextTick', 'props', 'emit', 'ResizeObserver',
    ts.transpile(scriptBody + '\nreturn { scrollerRef, scrollOffset, onScroll, scrollToPosition, scrollToBottom };', {
      target: ts.ScriptTarget.ES2022,
    }),
  )(
    ref, computed, watch, fn => { mountedHook = fn; }, () => {}, nextTick, props, emitted, FakeResizeObserver,
  ));

  api.scrollerRef.value = scrollerEl;
  mountedHook();

  // Mounts directly at the bottom, emits initial-scroll-applied, and emits bottom visible range
  assert.equal(scrollerEl.scrollTop, 9500);
  assert.equal(api.scrollOffset.value, 9500);
  assert.ok(events.some(([name]) => name === 'initial-scroll-applied'));
  const firstUpdate = events.find(([name]) => name === 'update');
  assert.ok(firstUpdate && firstUpdate[1] >= 90 && firstUpdate[2] === 100);

  // Parent consumes initialScrollToBottom prop; stick-to-bottom stays active during hydration
  props.initialScrollToBottom = false;
  await nextTick();

  // Simulate Justified/Masonry height growth when bottom items hydrate with real aspect ratios
  scrollHeight = 10400;
  props.contentHeight = 10400;
  await nextTick();
  assert.equal(scrollerEl.scrollTop, 9900);
  assert.equal(api.scrollOffset.value, 9900);

  // Simulate user scrolling up: sticky-bottom releases and later height changes do not snap back
  scrollerEl.scrollTop = 7000;
  api.onScroll({ target: scrollerEl });
  await nextTick();
  assert.equal(api.scrollOffset.value, 7000);

  scrollHeight = 10800;
  props.contentHeight = 10800;
  await nextTick();
  assert.equal(scrollerEl.scrollTop, 7000);

  // Re-arming initialScrollToBottom on an already mounted scroller jumps back to the bottom
  props.initialScrollToBottom = true;
  await nextTick();
  assert.equal(scrollerEl.scrollTop, 10300);

  scope.stop();
});

test('Content.vue initializeGroupedFileList fetches tail rows and starts at the bottom when newest is at the bottom', async () => {
  const contentSource = readFileSync(new URL('../src/components/Content.vue', import.meta.url), 'utf8');
  const start = contentSource.indexOf('async function initializeGroupedFileList(');
  const end = contentSource.indexOf('\nasync function hydrateRangeForSelection(', start);
  assert.ok(start >= 0 && end > start);
  const fnSource = contentSource.slice(start, end);

  const calls = [];
  const totalRowCount = 520;
  const totalItemCount = 500;
  const deps = {
    isGroupingSupportedForCurrentView: () => true,
    effectiveGroupBy: ref(GROUP.DAY),
    GROUP,
    ensureFolderGroupRoots: async () => {},
    shouldUseDefaultBottomScroll: () => true,
    lastVisibleRange: { start: -1, end: -1 },
    selectionChunkSize: ref(200),
    getCurrentGroupedQueryRows: async (offset, limit) => {
      calls.push({ offset, limit });
      return {
        totalRowCount,
        totalItemCount,
        totalSize: 1000,
        groups: [{ groupId: '1', label: '1', count: 500, size: 1000, rowIndex: 0 }],
        rows: limit > 0 ? [{ type: 'item', fileIndex: 499, file: { id: 999 } }] : [],
      };
    },
    currentContentRequestId: 1,
    resetGroupingState() {},
    normalizeGroupedRowsResult: result => ({ ...result }),
    visibleRangeSeqId: 0,
    clearSelectionForFileListUpdate() {},
    groupedModeActive: ref(false),
    groupedTimelineGroups: ref([]),
    totalFileCount: ref(0),
    countedFolderRequestId: ref(0),
    totalRowCount: ref(0),
    totalFileSize: ref(0),
    contentCountIsAuthoritative: ref(false),
    initialScrollToBottom: ref(false),
    scrollPosition: ref(0),
    scrollbarTotal: ref(totalRowCount),
    scrollbarPageSize: ref(40),
    timelineData: ref([]),
    groupedRows: ref([]),
    createGroupHeaderRow: group => ({ id: `hdr-${group.groupId}`, ...group }),
    groupMetaMap: new Map(),
    updateGroupSelectedCount() {},
    updateGroupSelectedSize() {},
    fileList: ref([]),
    isItemRow: row => row.type === 'item',
    applyGroupedRows: rows => rows.map(r => r.file),
    selectedItemIndex: ref(0),
    getFileListThumb: async () => {},
    nextTick,
    gridViewRef: ref({ refreshLayout() {} }),
    restoreInitialSelectionIfNeeded() {},
    restoreScrollAfterRefresh() {},
    openImageViewer() {},
  };

  const initializeGroupedFileList = new Function(
    ...Object.keys(deps),
    ts.transpile(fnSource + '\nreturn initializeGroupedFileList;', { target: ts.ScriptTarget.ES2022 }),
  )(...Object.values(deps));

  const handled = await initializeGroupedFileList(1);
  assert.equal(handled, true);
  assert.deepEqual(calls, [
    { offset: 0, limit: 0 },
    { offset: 320, limit: 200 },
  ]);
  assert.equal(deps.initialScrollToBottom.value, true);
  assert.equal(deps.selectedItemIndex.value, 499);
  assert.equal(deps.scrollPosition.value, 480);
});
