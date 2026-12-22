export type PreviewHideRect = {
    left: number;
    top: number;
    width: number;
    height: number;
};

export type PreviewHidePoint = { x: number; y: number };

const isCursorInside = (rect: PreviewHideRect | null, cursor: PreviewHidePoint) =>
    !!rect
    && cursor.x >= rect.left
    && cursor.x < rect.left + rect.width
    && cursor.y >= rect.top
    && cursor.y < rect.top + rect.height;

export const shouldKeepCompactPreviewVisible = async ({
    cursor,
    panelRect,
    getMainRect
}: {
    cursor: PreviewHidePoint;
    panelRect: PreviewHideRect | null;
    getMainRect: () => Promise<PreviewHideRect | null>;
}): Promise<boolean> => {
    if (isCursorInside(panelRect, cursor)) return true;
    return isCursorInside(await getMainRect(), cursor);
};
