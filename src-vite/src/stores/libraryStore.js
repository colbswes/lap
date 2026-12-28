/**
 * Library Store - Per-library configuration
 */
import { defineStore } from 'pinia';
import { getCurrentLibraryState, saveLibraryState, setHiddenFilters, getAppConfig } from '@/common/api';
import { LIB_ITEM } from '@/common/constants';
import { setThumbLibraryId } from '@/common/utils';
import { resetLibraryAccessibility } from '@/common/availability';
import {
  normalizeHiddenIds,
  normalizeHiddenStringIds,
  withHiddenIds,
  withToggledHiddenId,
  withToggledHiddenStringId,
  withoutHiddenId,
  withoutHiddenIds,
  withoutHiddenStringId,
} from '@/common/hiddenAlbums';
import { remapSmartAlbumPersonIds } from '@/common/personMerge';

// The app-level deep watcher calls save() for every store mutation. Keep the
// last actual payload per library so runtime-only count refreshes do not turn
// into redundant backend writes.
const lastSavedPayloads = new Map();

export const createEmptyLibraryCounts = () => ({
  all: 0,
  favorite: 0,
  today: 0,
});

export const useLibraryStore = defineStore('libraryStore', {
  state: () => ({
    // Current library ID (for saving)
    _libraryId: null,
    _initialized: false,


    // Per-library state
    /** @type {'main' | 'collection'} */
    activePane: 'main',

    /** @type {{ item: 'all-files' | 'favorites' | 'subjects' | 'on-this-day', smartId: string | null, subjectsExpanded: boolean, subjectCounts: Record<string, number>, counts: { all: number, favorite: number, today: number } }} */
    library: {
      item: LIB_ITEM.ALL,
      smartId: null,
      subjectsExpanded: true,
      activateTick: 0,
      subjectCounts: {},
      counts: createEmptyLibraryCounts(),
    },

    /** @type {number[]} */
    hiddenAlbumIds: [],
    /** @type {number[]} */
    hiddenCollectionIds: [],
    /** @type {number[]} */
    hiddenTagIds: [],
    /** @type {number[]} */
    hiddenPersonIds: [],
    /** @type {string[]} */
    hiddenSmartAlbumIds: [],

    /** @type {{ id: number, folderId: number | null, folderPath: string, selected: boolean, activateTick: number, counts: Record<string, number> }} */
    album: {
      id: 0,                  // current album id (0: show all files)
      folderId: null,         // current folder id
      folderPath: '',         // current folder path
      selected: false,        // album is selected
      activateTick: 0,        // increments on each album/folder click (even same target)
      counts: {},
    },

    /** @type {{ type: 'system' | 'custom', id: string | number | null }} */
    smartAlbum: {
      type: 'system',         // selected smart album type
      id: null,               // selected smart album id
    },

    /** @type {Array<{ id: string, name: string, description: string, source: 'rules', query: { version: number, match: 'all' | 'any', rules: Array<{ id: string, field: string, operator: string, value: any }> }, group: { type: number }, sort: { type: number, order: number }, coverFileId: number | null, count: number | null, createdAt: number, updatedAt: number }>} */
    smartAlbums: [],          // custom smart albums
    dedupPreferredFolderIds: [],

    /** @type {{ selectedId: number | null, activateTick: number, counts: Record<string, number> }} */
    collection: {
      selectedId: null,      // selected collection id
      activateTick: 0,
      counts: {},
    },

    /** @type {{ selectedId: number | null, artistId: number, artistName: string, activateTick: number }} */
    event: {
      artistId: 0,
      artistName: '',
      selectedId: null,      // selected event (a concert/festival collection) id
      activateTick: 0,
    },

    /** @type {{ id: number | null, multi: boolean, previousId: number | null, selectedIds: number[], matchAny: boolean, collapsedTagIds: number[], assignCollapsedTagIds: number[], activateTick: number, counts: Record<string, number> }} */
    tag: {
      id: null,
      multi: false,
      previousId: null,
      selectedIds: [],
      matchAny: false,
      collapsedTagIds: [],
      assignCollapsedTagIds: [],
      activateTick: 0,
      counts: {},
    },

    /** @type {{ year: number | null, month: number | null, date: number | null }} */
    calendar: {
      year: null,             // selected year
      month: null,            // selected month (1-12)
      date: null,             // selected date (1-31), -1 means selecting a month
    },

    /** @type {{ make: string | null, model: string | null, lensMake: string | null, lensModel: string | null }} */
    camera: {
      make: null,             // selected camera make
      model: null,            // selected camera model
      lensMake: null,         // selected lens make
      lensModel: null,        // selected lens model
    },

    /** @type {{ cc: string | null, admin1: string | null, name: string | null }} */
    location: {
      cc: null,               // country code
      admin1: null,           // admin1 (state/province)
      name: null,             // location name
    },

    /** @type {{ id: number | null, name: string | null, activateTick: number }} */
    person: {
      id: null,               // selected person id
      name: null,             // selected person name
      activateTick: 0,        // increments when person content/name changes without id changing
    },

    /** @type {{ searchText: string, searchHistory: (string | { text: string, count: number | null })[], searchHistoryIndex: number }} */
    search: {
      searchText: '',         // AI search text
      searchHistory: [],      // AI search history
      searchHistoryIndex: -1, // current AI search history index
    },

    /** @type {{ albumId: number | null, folderId: number | null, folderPath: string | null, selected: boolean }} */
    destFolder: {
      albumId: null,          // destination album id
      folderId: null,         // destination folder id
      folderPath: null,       // destination folder path
      selected: false,        // destination album is selected
    },

    index: {
      status: 0,              // 0: idle, 1: indexing, 2: paused
      /** @type {number[]} */
      albumQueue: [],         // indexing album queue
      /** @type {number[]} */
      pausedAlbumIds: [],     // paused albums
      albumName: '',          // current album name
      phase: 'discovering',   // current scan phase
      discovered: 0,          // current album's discovered count
      processed: 0,           // current album's processed count
      searchReady: 0,         // current album's embedding-ready count
      indexed: 0,             // current album's indexed count
      total: 0,               // current album's total count
      searchTotal: 0,         // current album's searchable total
      failed: 0,              // current album's failed count
    },
  }),

  actions: {
    async init() {
      try {
        // Get current library ID
        const appConfig = await getAppConfig();
        if (appConfig) {
          this._libraryId = appConfig.current_library_id;
          setThumbLibraryId(appConfig.current_library_id);
        }

        // Load library state from backend
        const backendState = await getCurrentLibraryState();
        Object.assign(this.event, { selectedId: null, artistId: 0, artistName: '' });
        if (backendState) {
          Object.keys(backendState).forEach(key => {
            if (this[key] !== undefined) {
              // Deep merge for objects (like album, search, etc) to preserve structure
              Object.assign(this[key], backendState[key]);
            }
          });
        }
        // Drop state left over from the removed ratings/culling library items.
        delete this.library.ratingsExpanded;
        delete this.library.cullingExpanded;
        if (!Object.values(LIB_ITEM).includes(this.library.item)) {
          this.library.item = LIB_ITEM.ALL;
        }
        this.hiddenAlbumIds = normalizeHiddenIds(backendState?.hiddenAlbumIds);
        this.hiddenCollectionIds = normalizeHiddenIds(backendState?.hiddenCollectionIds);
        this.hiddenTagIds = normalizeHiddenIds(backendState?.hiddenTagIds);
        this.hiddenPersonIds = normalizeHiddenIds(backendState?.hiddenPersonIds);
        this.hiddenSmartAlbumIds = normalizeHiddenStringIds(backendState?.hiddenSmartAlbumIds);
        this.index.status = Number(this.index.status || 0);
        this.index.phase = this.index.phase || 'discovering';
        this.index.pausedAlbumIds = Array.isArray(this.index.pausedAlbumIds)
          ? Array.from(new Set(this.index.pausedAlbumIds.map(id => Number(id)).filter(id => id > 0)))
          : [];
        this.collection.selectedId = Number(this.collection.selectedId || 0) > 0
          ? Number(this.collection.selectedId)
          : null;
        this.event.selectedId = Number(this.event.selectedId || 0) > 0
          ? Number(this.event.selectedId)
          : null;

        this._initialized = true;


        // Always pause on restart — never auto-resume scanning
        if (this.index.status === 1) {
          this.index.status = 2;
          await this.save();
        }
      } catch (error) {
        console.error('Failed to initialize library state:', error);
        this._initialized = true;
      }
    },

    /**
     * Reset all per-library state to defaults and re-initialize from the
     * backend.  Called after `switchLibrary()` so the UI picks up the new
     * library's persisted state without a full page reload.
     */
    async reload() {
      resetLibraryAccessibility();
      this._initialized = false;
      this.$reset();              // Pinia built-in: restore every field to its initial value
      await this.init();          // re-read current library id + state from backend
    },

    /**
     * Invalidate counts after album exclusions change. Real-time
     * aggregates are runtime-only; delayed counts are also cleared here before
     * their next explicit item activation. Folder file counts are ephemeral
     * and cleared separately via clearFolderFileCounts().
     */
    clearLazySidebarCounts() {
      this.library.counts = createEmptyLibraryCounts();
      this.library.subjectCounts = {};
      this.album.counts = {};
      this.tag.counts = {};
      this.collection.counts = {};
      if (Array.isArray(this.smartAlbums) && this.smartAlbums.some((album) => album?.count != null)) {
        this.smartAlbums = this.smartAlbums.map((album) => ({ ...album, count: null }));
      }
      const history = this.search.searchHistory;
      if (Array.isArray(history) && history.some((item) => typeof item !== 'string' && item?.count != null)) {
        this.search.searchHistory = history.map((item) =>
          typeof item === 'string' ? item : { ...item, count: null },
        );
      }
    },

    async save() {
      const libraryId = this._libraryId;
      if (libraryId && this._initialized) {
        try {
          // These panels now obtain their counts from live grouped aggregates.
          // Keep the values in memory for rendering, but never persist them.
          const {
            counts: _libraryCounts,
            activateTick: _libraryActivateTick,
            ...libraryState
          } = this.library;
          const {
            counts: _albumCounts,
            activateTick: _albumActivateTick,
            ...albumState
          } = this.album;
          const {
            counts: _collectionCounts,
            activateTick: _collectionActivateTick,
            ...collectionState
          } = this.collection;
          const {
            counts: _tagCounts,
            activateTick: _tagActivateTick,
            ...tagState
          } = this.tag;
          const {
            activateTick: _personActivateTick,
            ...personState
          } = this.person;
          const stateToSave = {
            library: libraryState,
            hiddenAlbumIds: normalizeHiddenIds(this.hiddenAlbumIds),
            hiddenCollectionIds: normalizeHiddenIds(this.hiddenCollectionIds),
            hiddenTagIds: normalizeHiddenIds(this.hiddenTagIds),
            hiddenPersonIds: normalizeHiddenIds(this.hiddenPersonIds),
            hiddenSmartAlbumIds: normalizeHiddenStringIds(this.hiddenSmartAlbumIds),
            album: albumState,
            smartAlbum: this.smartAlbum,
            smartAlbums: this.smartAlbums,
            dedupPreferredFolderIds: this.dedupPreferredFolderIds,
            collection: collectionState,
            event: { selectedId: this.event.selectedId, artistId: this.event.artistId, artistName: this.event.artistName },
            tag: tagState,
            calendar: this.calendar,
            camera: this.camera,
            location: this.location,
            search: this.search,
            destFolder: this.destFolder,
            index: {
              status: this.index.status,
              albumQueue: this.index.albumQueue,
              pausedAlbumIds: this.index.pausedAlbumIds,
              albumName: this.index.albumName,
              phase: this.index.phase,
              discovered: this.index.discovered,
              processed: this.index.processed,
              searchReady: this.index.searchReady,
              indexed: this.index.indexed,
              total: this.index.total,
              searchTotal: this.index.searchTotal,
              failed: this.index.failed,
            },
              person: personState,
            };

          const payload = JSON.stringify(stateToSave);
          if (lastSavedPayloads.get(libraryId) === payload) return;
          await saveLibraryState(libraryId, stateToSave);
          lastSavedPayloads.set(libraryId, payload);
        } catch (error) {
          console.error('Failed to save library state:', error);
        }
      }
    },

    async applyHiddenFilters(next = {}) {
      const payload = {
        albumIds: normalizeHiddenIds(next.albumIds ?? this.hiddenAlbumIds),
        collectionIds: normalizeHiddenIds(next.collectionIds ?? this.hiddenCollectionIds),
        tagIds: normalizeHiddenIds(next.tagIds ?? this.hiddenTagIds),
        personIds: normalizeHiddenIds(next.personIds ?? this.hiddenPersonIds),
        smartAlbumIds: normalizeHiddenStringIds(next.smartAlbumIds ?? this.hiddenSmartAlbumIds),
      };
      const previous = JSON.stringify({
        albumIds: this.hiddenAlbumIds,
        collectionIds: this.hiddenCollectionIds,
        tagIds: this.hiddenTagIds,
        personIds: this.hiddenPersonIds,
        smartAlbumIds: this.hiddenSmartAlbumIds,
      });
      this.hiddenAlbumIds = payload.albumIds;
      this.hiddenCollectionIds = payload.collectionIds;
      this.hiddenTagIds = payload.tagIds;
      this.hiddenPersonIds = payload.personIds;
      this.hiddenSmartAlbumIds = payload.smartAlbumIds;
      const libraryId = this._libraryId;
      if (libraryId) {
        const persisted = await setHiddenFilters(libraryId, payload);
        if (persisted) {
          this.hiddenAlbumIds = normalizeHiddenIds(persisted.albumIds);
          this.hiddenCollectionIds = normalizeHiddenIds(persisted.collectionIds);
          this.hiddenTagIds = normalizeHiddenIds(persisted.tagIds);
          this.hiddenPersonIds = normalizeHiddenIds(persisted.personIds);
          this.hiddenSmartAlbumIds = normalizeHiddenStringIds(persisted.smartAlbumIds);
        }
      }
      const current = JSON.stringify({
        albumIds: this.hiddenAlbumIds,
        collectionIds: this.hiddenCollectionIds,
        tagIds: this.hiddenTagIds,
        personIds: this.hiddenPersonIds,
        smartAlbumIds: this.hiddenSmartAlbumIds,
      });
      if (current !== previous) {
        this.clearLazySidebarCounts();
      }
      return {
        albumIds: this.hiddenAlbumIds,
        collectionIds: this.hiddenCollectionIds,
        tagIds: this.hiddenTagIds,
        personIds: this.hiddenPersonIds,
        smartAlbumIds: this.hiddenSmartAlbumIds,
      };
    },

    async toggleAlbumHidden(albumId) {
      return await this.applyHiddenFilters({
        albumIds: withToggledHiddenId(this.hiddenAlbumIds, albumId),
      });
    },

    async setAlbumHidden(albumId, hidden) {
      return await this.applyHiddenFilters({
        albumIds: hidden
          ? withHiddenIds(this.hiddenAlbumIds, [albumId])
          : withoutHiddenId(this.hiddenAlbumIds, albumId),
      });
    },

    async showAllAlbums() {
      return await this.applyHiddenFilters({ albumIds: [] });
    },

    async removeHiddenAlbum(albumId) {
      return await this.applyHiddenFilters({
        albumIds: withoutHiddenId(this.hiddenAlbumIds, albumId),
      });
    },

    async toggleCollectionHidden(collectionId) {
      return await this.applyHiddenFilters({
        collectionIds: withToggledHiddenId(this.hiddenCollectionIds, collectionId),
      });
    },

    async showAllCollections() {
      return await this.applyHiddenFilters({ collectionIds: [] });
    },

    async removeHiddenCollection(collectionId) {
      return await this.applyHiddenFilters({
        collectionIds: withoutHiddenId(this.hiddenCollectionIds, collectionId),
      });
    },

    async toggleTagHidden(tagId) {
      return await this.applyHiddenFilters({
        tagIds: withToggledHiddenId(this.hiddenTagIds, tagId),
      });
    },

    async showAllTags() {
      return await this.applyHiddenFilters({ tagIds: [] });
    },

    async removeHiddenTag(tagId) {
      return await this.applyHiddenFilters({
        tagIds: withoutHiddenId(this.hiddenTagIds, tagId),
      });
    },

    async toggleSmartAlbumHidden(smartAlbumId) {
      return await this.applyHiddenFilters({
        smartAlbumIds: withToggledHiddenStringId(this.hiddenSmartAlbumIds, smartAlbumId),
      });
    },

    async showAllSmartAlbums() {
      return await this.applyHiddenFilters({ smartAlbumIds: [] });
    },

    async removeHiddenSmartAlbum(smartAlbumId) {
      return await this.applyHiddenFilters({
        smartAlbumIds: withoutHiddenStringId(this.hiddenSmartAlbumIds, smartAlbumId),
      });
    },

    async togglePersonHidden(personId) {
      return await this.applyHiddenFilters({
        personIds: withToggledHiddenId(this.hiddenPersonIds, personId),
      });
    },

    async setPersonsHidden(personIds, hidden) {
      return await this.applyHiddenFilters({
        personIds: hidden
          ? withHiddenIds(this.hiddenPersonIds, personIds)
          : withoutHiddenIds(this.hiddenPersonIds, personIds),
      });
    },

    async showAllPersons(personIds = null) {
      if (Array.isArray(personIds)) {
        return await this.applyHiddenFilters({
          personIds: withoutHiddenIds(this.hiddenPersonIds, personIds),
        });
      }
      return await this.applyHiddenFilters({ personIds: [] });
    },

    async removeHiddenPerson(personId) {
      return await this.applyHiddenFilters({
        personIds: withoutHiddenId(this.hiddenPersonIds, personId),
      });
    },

    async removeHiddenPersons(personIds) {
      return await this.applyHiddenFilters({
        personIds: withoutHiddenIds(this.hiddenPersonIds, personIds),
      });
    },

    async remapMergedPersonIds(sourceIds, targetId) {
      const { albums, changed } = remapSmartAlbumPersonIds(this.smartAlbums, sourceIds, targetId);
      if (changed) {
        this.smartAlbums = albums;
        await this.save();
      }
      const removedSourceIds = normalizeHiddenIds(sourceIds).filter((id) => id !== Number(targetId));
      const nextHidden = withoutHiddenIds(this.hiddenPersonIds, removedSourceIds);
      if (nextHidden.length !== this.hiddenPersonIds.length) {
        await this.applyHiddenFilters({ personIds: nextHidden });
      }
    },
  },
});
