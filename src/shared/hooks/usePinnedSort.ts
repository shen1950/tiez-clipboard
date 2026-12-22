import { useCallback, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Dispatch, SetStateAction } from "react";
import { compareClipboardEntries, entrySortOrder } from "../lib/entryOrder";
import type { ClipboardEntry } from "../types";

interface UsePinnedSortOptions {
  filteredHistory: ClipboardEntry[];
  history: ClipboardEntry[];
  setHistory: Dispatch<SetStateAction<ClipboardEntry[]>>;
}

export const usePinnedSort = ({
  filteredHistory,
  history,
  setHistory
}: UsePinnedSortOptions) => {
  const { pinnedItems, unpinnedItems } = useMemo(() => {
    return {
      pinnedItems: filteredHistory.filter((item) => item.is_pinned),
      unpinnedItems: filteredHistory.filter((item) => !item.is_pinned)
    };
  }, [filteredHistory]);

  const handlePinnedReorder = useCallback(
    async (newOrderIds: number[]) => {
      const orderMap = new Map<number, number>();
      newOrderIds.forEach((id, index) => {
        orderMap.set(id, newOrderIds.length - index);
      });

      const nextHistory = history.map((item) => {
        const nextOrder = orderMap.get(item.id);
        if (nextOrder !== undefined) {
          return { ...item, pinned_order: nextOrder };
        }
        return item;
      });

      nextHistory.sort(compareClipboardEntries);

      setHistory(nextHistory);

      const dbOrders = newOrderIds.map((id, index) => [id, newOrderIds.length - index]);
      invoke("update_pinned_order", { orders: dbOrders }).catch(console.error);
    },
    [history, setHistory]
  );

  const handleUnpinnedReorder = useCallback(
    async (newOrderIds: number[]) => {
      const movableIds = newOrderIds.filter((id) => id > 0);
      if (movableIds.length === 0) return;

      // Permute the loaded entries' existing sort_order values, mirroring the
      // backend: new entries keep their larger rank and stay on top.
      const idSet = new Set(movableIds);
      const values = history
        .filter((item) => idSet.has(item.id) && !item.is_pinned)
        .map((item) => entrySortOrder(item))
        .sort((a, b) => b - a);
      const valueById = new Map<number, number>();
      movableIds.forEach((id, index) => {
        if (index < values.length) valueById.set(id, values[index]);
      });

      const nextHistory = history.map((item) => {
        const nextSort = valueById.get(item.id);
        return nextSort !== undefined ? { ...item, sort_order: nextSort } : item;
      });
      nextHistory.sort(compareClipboardEntries);
      setHistory(nextHistory);

      invoke("update_unpinned_order", { ids: movableIds }).catch(console.error);
    },
    [history, setHistory]
  );

  return {
    pinnedItems,
    unpinnedItems,
    handlePinnedReorder,
    handleUnpinnedReorder
  };
};


