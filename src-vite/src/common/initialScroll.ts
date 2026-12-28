import { DATE_SORT, GROUP, LIB_ITEM, SIDEBAR } from './constants';

export interface InitialScrollSortContext {
  isScanStreaming: boolean;
  querySource: string;
  grouped: boolean;
  groupBy: number;
  sortType: number;
  sortOrder: number;
  calendarSort: number;
  isEventContent?: boolean;
  sidebarIndex?: number;
  libraryItem?: string;
}

export function isDateSortType(sortType: number): boolean {
  const normalized = Number(sortType);
  return Number.isInteger(normalized) && normalized >= 0 && normalized <= 2;
}

export function isDateGroupBy(groupBy: number): boolean {
  const normalized = Number(groupBy);
  return normalized === GROUP.DAY || normalized === GROUP.MONTH || normalized === GROUP.YEAR;
}

/**
 * Returns true when the active view orders photos chronologically with the
 * newest items at the bottom, so the default initial scroll position should
 * start at the bottom where the most recent items are.
 */
export function isNewestAtBottomSort(ctx: InitialScrollSortContext): boolean {
  if (ctx.isScanStreaming) return false;
  if (ctx.querySource === 'search') return false;

  if (ctx.grouped) {
    if (!isDateGroupBy(ctx.groupBy)) return false;
    const effectiveCalendarSort = ctx.isEventContent
      || (ctx.sidebarIndex === SIDEBAR.LIBRARY && ctx.libraryItem === LIB_ITEM.TODAY)
      ? DATE_SORT.TAKEN_DESC
      : Number(ctx.calendarSort || 0);
    return effectiveCalendarSort % 2 === 0;
  }

  return isDateSortType(ctx.sortType) && Number(ctx.sortOrder || 0) === 0;
}

export function defaultInitialItemIndex(count: number, newestAtBottom: boolean): number {
  if (count <= 0) return -1;
  return newestAtBottom ? count - 1 : 0;
}
