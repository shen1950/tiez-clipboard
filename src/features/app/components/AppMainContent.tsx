import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent, RefObject, ReactNode } from "react";
import { motion, Reorder, useDragControls } from "framer-motion";
import type { DragControls } from "framer-motion";
import { ArrowUp, Clipboard } from "lucide-react";
import TagManager from "../../tag/components/TagManager";
import EmojiPanel from "../../emoji/components/EmojiPanel";
import RecycleBinPanel from "../../recycle-bin/components/RecycleBinPanel";
import { VirtualClipboardList } from "../../clipboard/components/VirtualClipboardList";
import type { ClipboardEntry } from "../../../shared/types";
import type { VirtualClipboardListHandle } from "../../clipboard/types";

type RenderItem = (
  item: ClipboardEntry,
  index: number,
  dragControls?: DragControls,
  disableLayout?: boolean,
  onUnpinnedDragStart?: (e: ReactPointerEvent<HTMLDivElement>) => void
) => ReactNode;

type UnpinnedDragState = {
  id: number;
  pointerId: number;
  grabOffsetY: number;
  lastY: number;
  translateY: number;
  initialIds: number[];
};

interface AppMainContentProps {
  t: (key: string) => string;
  theme: string;
  showTagManager: boolean;
  tagManagerEnabled: boolean;
  showEmojiPanel: boolean;
  showRecycleBin: boolean;
  recycleBinRetentionDays: number;
  onCloseRecycleBin: () => void;
  tagColors: Record<string, string>;
  emojiFavorites: string[];
  setEmojiFavorites: (val: string[] | ((prev: string[]) => string[])) => void;
  emojiPanelTab: "emoji" | "favorites";
  setEmojiPanelTab: (val: "emoji" | "favorites") => void;
  saveSetting: (key: string, val: string) => void;
  filteredHistory: ClipboardEntry[];
  search: string;
  pinnedItems: ClipboardEntry[];
  unpinnedItems: ClipboardEntry[];
  compactMode: boolean;
  selectedIndex: number;
  isKeyboardMode: boolean;
  virtualListRef: RefObject<VirtualClipboardListHandle | null>;
  handlePinnedReorder: (newOrderIds: number[]) => void;
  handleUnpinnedReorder: (newOrderIds: number[]) => void;
  unpinnedDragEnabled: boolean;
  renderItemContent: RenderItem;
  loadMoreHistory: () => void;
  handleListScroll: (offset: number) => void;
  hasMore: boolean;
  isLoadingMore: boolean;
  showScrollTop: boolean;
  onScrollTop: () => void;
}

const SortableItem = ({
  item,
  index,
  renderItem,
  isFirst,
  compactMode,
  onDragStart,
  onDragEnd
}: {
  item: ClipboardEntry;
  index: number;
  renderItem: RenderItem;
  isFirst?: boolean;
  compactMode: boolean;
  onDragStart?: () => void;
  onDragEnd?: () => void;
}) => {
  const controls = useDragControls();
  return (
    <Reorder.Item
      value={item.id}
      dragListener={false}
      dragControls={controls}
      onDragStart={onDragStart}
      onDragEnd={onDragEnd}
      className={isFirst ? "first-virtual-item" : undefined}
      style={{
        listStyle: "none",
        overflow: "visible",
        paddingTop: isFirst ? "4px" : undefined
      }}
    >
      <div style={{ paddingBottom: compactMode ? "2px" : "4px" }}>
        {renderItem(item, index, controls, true)}
      </div>
    </Reorder.Item>
  );
};

const AppMainContent = ({
  t,
  theme,
  showTagManager,
  tagManagerEnabled,
  showEmojiPanel,
  showRecycleBin,
  recycleBinRetentionDays,
  onCloseRecycleBin,
  tagColors,
  emojiFavorites,
  setEmojiFavorites,
  emojiPanelTab,
  setEmojiPanelTab,
  saveSetting,
  filteredHistory,
  search,
  pinnedItems,
  unpinnedItems,
  compactMode,
  selectedIndex,
  isKeyboardMode,
  virtualListRef,
  handlePinnedReorder,
  handleUnpinnedReorder,
  unpinnedDragEnabled,
  renderItemContent,
  loadMoreHistory,
  handleListScroll,
  hasMore,
  isLoadingMore,
  showScrollTop,
  onScrollTop
}: AppMainContentProps) => {
  const [pinnedOrderIds, setPinnedOrderIds] = useState<number[]>(
    () => pinnedItems.map((item) => item.id)
  );
  const pinnedOrderRef = useRef<number[]>(pinnedItems.map((item) => item.id));
  const [isDraggingPinned, setIsDraggingPinned] = useState(false);

  useEffect(() => {
    if (isDraggingPinned) return;
    const next = pinnedItems.map((item) => item.id);
    setPinnedOrderIds(next);
    pinnedOrderRef.current = next;
  }, [pinnedItems, isDraggingPinned]);

  const orderedPinnedItems = useMemo(() => {
    if (pinnedItems.length === 0) return [];
    const map = new Map<number, ClipboardEntry>();
    pinnedItems.forEach((item) => map.set(item.id, item));

    const ordered: ClipboardEntry[] = [];
    const seen = new Set<number>();

    pinnedOrderIds.forEach((id) => {
      const item = map.get(id);
      if (!item) return;
      ordered.push(item);
      seen.add(id);
    });

    pinnedItems.forEach((item) => {
      if (!seen.has(item.id)) {
        ordered.push(item);
      }
    });

    return ordered;
  }, [pinnedItems, pinnedOrderIds]);

  const orderedPinnedIds = useMemo(
    () => orderedPinnedItems.map((item) => item.id),
    [orderedPinnedItems]
  );

  const handlePinnedIdsReorder = useCallback((nextIds: number[]) => {
    setPinnedOrderIds(nextIds);
    pinnedOrderRef.current = nextIds;
  }, []);

  const handlePinnedDragStart = useCallback(() => {
    setIsDraggingPinned(true);
  }, []);

  const handlePinnedDragEnd = useCallback(() => {
    setIsDraggingPinned(false);
    const finalIds = pinnedOrderRef.current;
    const currentIds = pinnedItems.map((item) => item.id);
    if (
      finalIds.length === currentIds.length &&
      finalIds.every((id, idx) => id === currentIds[idx])
    ) {
      return;
    }
    handlePinnedReorder(finalIds);
  }, [handlePinnedReorder, pinnedItems]);

  const [unpinnedOrderIds, setUnpinnedOrderIds] = useState<number[]>(
    () => unpinnedItems.map((item) => item.id)
  );
  const unpinnedOrderRef = useRef<number[]>(unpinnedItems.map((item) => item.id));
  const [isDraggingUnpinned, setIsDraggingUnpinned] = useState(false);
  const listContainerRef = useRef<HTMLDivElement | null>(null);
  const unpinnedDragRef = useRef<UnpinnedDragState | null>(null);
  const dragFrameRef = useRef<number | null>(null);
  const handleUnpinnedReorderRef = useRef(handleUnpinnedReorder);
  handleUnpinnedReorderRef.current = handleUnpinnedReorder;

  useEffect(() => {
    if (isDraggingUnpinned) return;
    const next = unpinnedItems.map((item) => item.id);
    setUnpinnedOrderIds(next);
    unpinnedOrderRef.current = next;
  }, [unpinnedItems, isDraggingUnpinned]);

  useEffect(() => () => {
    if (dragFrameRef.current !== null) {
      cancelAnimationFrame(dragFrameRef.current);
      dragFrameRef.current = null;
    }
    document.body.classList.remove("unpinned-reordering");
  }, []);

  const orderedUnpinnedItems = useMemo(() => {
    if (unpinnedItems.length === 0) return [];
    const map = new Map<number, ClipboardEntry>();
    unpinnedItems.forEach((item) => map.set(item.id, item));

    const ordered: ClipboardEntry[] = [];
    const seen = new Set<number>();

    unpinnedOrderIds.forEach((id) => {
      const item = map.get(id);
      if (!item) return;
      ordered.push(item);
      seen.add(id);
    });

    unpinnedItems.forEach((item) => {
      if (!seen.has(item.id)) {
        ordered.push(item);
      }
    });

    return ordered;
  }, [unpinnedItems, unpinnedOrderIds]);

  const getUnpinnedRows = () => {
    const root = listContainerRef.current;
    if (!root) return [] as HTMLElement[];
    return Array.from(root.querySelectorAll<HTMLElement>("[data-list-item-id]"));
  };

  const updateUnpinnedDrag = (clientY: number) => {
    const drag = unpinnedDragRef.current;
    if (!drag) return;
    drag.lastY = clientY;

    const rows = getUnpinnedRows();
    let draggedEl: HTMLElement | null = null;
    const entries: { id: number; mid: number }[] = [];
    for (const el of rows) {
      const id = Number(el.dataset.listItemId);
      if (!Number.isFinite(id)) continue;
      if (id === drag.id) {
        draggedEl = el;
        continue;
      }
      const rect = el.getBoundingClientRect();
      entries.push({ id, mid: rect.top + rect.height / 2 });
    }
    if (!draggedEl) return;

    const currentIds = unpinnedOrderRef.current;
    entries.sort((a, b) => currentIds.indexOf(a.id) - currentIds.indexOf(b.id));

    let aboveCount = 0;
    while (aboveCount < entries.length && entries[aboveCount].mid < clientY) {
      aboveCount++;
    }

    const draggedIndex = currentIds.indexOf(drag.id);
    if (draggedIndex !== -1) {
      const reduced = currentIds.filter((id) => id !== drag.id);
      let targetIndex: number;
      if (entries.length === 0) {
        targetIndex = reduced.length;
      } else if (aboveCount <= 0) {
        targetIndex = reduced.indexOf(entries[0].id);
      } else if (aboveCount >= entries.length) {
        targetIndex = reduced.indexOf(entries[entries.length - 1].id) + 1;
      } else {
        targetIndex = reduced.indexOf(entries[aboveCount].id);
      }
      if (targetIndex < 0) targetIndex = reduced.length;
      if (targetIndex !== draggedIndex) {
        const next = reduced.slice();
        next.splice(targetIndex, 0, drag.id);
        unpinnedOrderRef.current = next;
        setUnpinnedOrderIds(next);
      }
    }

    const rect = draggedEl.getBoundingClientRect();
    const layoutTop = rect.top - drag.translateY;
    const nextTranslate = clientY - drag.grabOffsetY - layoutTop;
    drag.translateY = nextTranslate;
    draggedEl.style.transform = `translate3d(0, ${nextTranslate}px, 0)`;
    draggedEl.style.zIndex = "30";
    draggedEl.style.position = "relative";
  };

  const stepUnpinnedDrag = () => {
    const drag = unpinnedDragRef.current;
    if (!drag) {
      dragFrameRef.current = null;
      return;
    }
    const scroller = listContainerRef.current?.querySelector<HTMLElement>(
      '[data-virtuoso-scroller="true"]'
    );
    if (scroller) {
      const rect = scroller.getBoundingClientRect();
      const edge = 44;
      let delta = 0;
      if (drag.lastY < rect.top + edge) {
        delta = -Math.min(18, Math.max(2, Math.ceil((rect.top + edge - drag.lastY) / 3)));
      } else if (drag.lastY > rect.bottom - edge) {
        delta = Math.min(18, Math.max(2, Math.ceil((drag.lastY - (rect.bottom - edge)) / 3)));
      }
      if (delta !== 0) {
        virtualListRef.current?.scrollBy(delta);
      }
    }
    updateUnpinnedDrag(drag.lastY);
    dragFrameRef.current = requestAnimationFrame(stepUnpinnedDrag);
  };

  const finishUnpinnedDrag = () => {
    const drag = unpinnedDragRef.current;
    if (!drag) return;
    unpinnedDragRef.current = null;
    if (dragFrameRef.current !== null) {
      cancelAnimationFrame(dragFrameRef.current);
      dragFrameRef.current = null;
    }
    document.body.classList.remove("unpinned-reordering");
    for (const el of getUnpinnedRows()) {
      if (Number(el.dataset.listItemId) === drag.id) {
        el.style.transform = "";
        el.style.zIndex = "";
        el.style.position = "";
        el.classList.remove("unpinned-drag-source");
      }
    }
    const finalIds = unpinnedOrderRef.current;
    const changed = finalIds.length !== drag.initialIds.length
      || finalIds.some((id, index) => id !== drag.initialIds[index]);
    setIsDraggingUnpinned(false);
    if (changed) {
      handleUnpinnedReorderRef.current(finalIds);
    }
  };

  const startUnpinnedDrag = (id: number, e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || !unpinnedDragEnabled || unpinnedDragRef.current) return;
    e.preventDefault();
    e.stopPropagation();
    const row = (e.currentTarget as HTMLElement).closest<HTMLElement>("[data-list-item-id]");
    if (!row) return;
    const rect = row.getBoundingClientRect();
    unpinnedDragRef.current = {
      id,
      pointerId: e.pointerId,
      grabOffsetY: e.clientY - rect.top,
      lastY: e.clientY,
      translateY: 0,
      initialIds: unpinnedOrderRef.current.slice()
    };
    row.classList.add("unpinned-drag-source");
    document.body.classList.add("unpinned-reordering");
    setIsDraggingUnpinned(true);
    updateUnpinnedDrag(e.clientY);
    dragFrameRef.current = requestAnimationFrame(stepUnpinnedDrag);

    const onMove = (ev: PointerEvent) => {
      const drag = unpinnedDragRef.current;
      if (!drag || ev.pointerId !== drag.pointerId) return;
      ev.preventDefault();
      updateUnpinnedDrag(ev.clientY);
    };
    const onEnd = (ev: PointerEvent) => {
      const drag = unpinnedDragRef.current;
      if (!drag || ev.pointerId !== drag.pointerId) return;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onEnd);
      window.removeEventListener("pointercancel", onEnd);
      finishUnpinnedDrag();
    };
    window.addEventListener("pointermove", onMove, { passive: false });
    window.addEventListener("pointerup", onEnd);
    window.addEventListener("pointercancel", onEnd);
  };

  if (showTagManager && tagManagerEnabled) {
    return (
      <motion.div
        initial={{ opacity: 0, x: 20 }}
        animate={{ opacity: 1, x: 0 }}
        style={{ height: "100%" }}
      >
        <TagManager t={t} theme={theme} />
      </motion.div>
    );
  }

  if (showEmojiPanel) {
    return (
      <motion.div
        initial={{ opacity: 0, x: 20 }}
        animate={{ opacity: 1, x: 0 }}
        style={{ height: "100%", overflow: "hidden" }}
      >
        <EmojiPanel
          t={t}
          favorites={emojiFavorites}
          setFavorites={setEmojiFavorites}
          activeTab={emojiPanelTab}
          setActiveTab={setEmojiPanelTab}
          saveSetting={saveSetting}
        />
      </motion.div>
    );
  }

  if (showRecycleBin) {
    return (
      <motion.div
        initial={{ opacity: 0, x: 20 }}
        animate={{ opacity: 1, x: 0 }}
        style={{ height: "100%", overflow: "hidden" }}
      >
        <RecycleBinPanel
          t={t}
          retentionDays={recycleBinRetentionDays}
          theme={theme}
          tagColors={tagColors}
          onClose={onCloseRecycleBin}
        />
      </motion.div>
    );
  }

  if (filteredHistory.length === 0) {
    return (
      <div className="empty-state">
        <Clipboard size={40} opacity={0.2} style={{ marginBottom: "12px" }} />
        {search ? (
          <p>{t("no_records")}</p>
        ) : (
          <>
            <p
              style={{
                fontSize: "15px",
                fontWeight: "bold",
                color: "var(--text-primary)",
                marginBottom: "4px"
              }}
            >
              {t("empty_title")}
            </p>
            <p style={{ fontSize: "12px", opacity: 0.6 }}>{t("empty_desc")}</p>
          </>
        )}
      </div>
    );
  }

  return (
    <>
      {filteredHistory.length > 0 && (
        <div className="history-list-container" ref={listContainerRef}>
          <VirtualClipboardList
            ref={virtualListRef}
            items={orderedUnpinnedItems}
            compactMode={compactMode}
            selectedIndex={selectedIndex - pinnedItems.length}
            isKeyboardMode={isKeyboardMode}
            header={
              pinnedItems.length > 0 ? (
                <Reorder.Group
                  axis="y"
                  values={orderedPinnedIds}
                  onReorder={handlePinnedIdsReorder}
                  className={isDraggingPinned ? "pinned-reorder dragging" : "pinned-reorder"}
                  style={{ listStyle: "none", padding: 0 }}
                >
                  {orderedPinnedItems.map((item, index) => (
                    <SortableItem
                      key={item.id}
                      item={item}
                      index={index}
                      renderItem={renderItemContent}
                      isFirst={index === 0}
                      compactMode={compactMode}
                      onDragStart={handlePinnedDragStart}
                      onDragEnd={handlePinnedDragEnd}
                    />
                  ))}
                </Reorder.Group>
              ) : null
            }
            renderItem={(item, index, isFirst?: boolean) => {
              const onUnpinnedDragStart = unpinnedDragEnabled && item.id > 0
                ? (e: ReactPointerEvent<HTMLDivElement>) => startUnpinnedDrag(item.id, e)
                : undefined;
              const el = renderItemContent(
                item,
                pinnedItems.length + index,
                undefined,
                true,
                onUnpinnedDragStart
              );
              if (isFirst && pinnedItems.length === 0) {
                return (
                  <div className="first-virtual-item" style={{ height: "100%", paddingTop: "4px" }}>
                    {el}
                  </div>
                );
              }
              return el;
            }}
            onLoadMore={loadMoreHistory}
            onScroll={handleListScroll}
            hasMore={hasMore}
            isLoading={isLoadingMore}
          />
          {showScrollTop && (
            <button
              type="button"
              className="btn-icon scroll-top-button"
              onClick={onScrollTop}
              aria-label={t("scroll_to_top")}
              title={t("scroll_to_top")}
            >
              <ArrowUp size={16} />
            </button>
          )}
        </div>
      )}
    </>
  );
};

export default AppMainContent;

