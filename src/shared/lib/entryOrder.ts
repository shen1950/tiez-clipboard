import type { ClipboardEntry } from "../types";

/** sort_order is 0 only on entries that never went through migration/insert seeding; fall back to timestamp. */
export const entrySortOrder = (entry: ClipboardEntry): number =>
  entry.sort_order && entry.sort_order > 0 ? entry.sort_order : entry.timestamp;

export const compareClipboardEntries = (a: ClipboardEntry, b: ClipboardEntry): number => {
  if (a.is_pinned !== b.is_pinned) return a.is_pinned ? -1 : 1;
  if (a.is_pinned) {
    const pinnedDiff = (b.pinned_order || 0) - (a.pinned_order || 0);
    if (pinnedDiff !== 0) return pinnedDiff;
    return b.timestamp - a.timestamp;
  }
  const sortDiff = entrySortOrder(b) - entrySortOrder(a);
  if (sortDiff !== 0) return sortDiff;
  if (b.timestamp !== a.timestamp) return b.timestamp - a.timestamp;
  return b.id - a.id;
};
