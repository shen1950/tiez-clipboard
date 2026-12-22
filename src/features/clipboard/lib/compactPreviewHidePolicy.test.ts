import { describe, expect, it } from "vitest";
import { shouldKeepCompactPreviewVisible } from "./compactPreviewHidePolicy";

const cursor = { x: 100, y: 100 };
const oldMainRect = { left: 0, top: 0, width: 200, height: 200 };
const movedMainRect = { left: 500, top: 0, width: 200, height: 200 };

describe("shouldKeepCompactPreviewVisible", () => {
  it("uses the current main window rect on every poll instead of a cached rect", async () => {
    let reads = 0;
    const getMainRect = async () => {
      reads += 1;
      return reads === 1 ? oldMainRect : movedMainRect;
    };

    await expect(
      shouldKeepCompactPreviewVisible({ cursor, panelRect: null, getMainRect })
    ).resolves.toBe(true);
    await expect(
      shouldKeepCompactPreviewVisible({ cursor, panelRect: null, getMainRect })
    ).resolves.toBe(false);
    expect(reads).toBe(2);
  });

  it("keeps the preview visible while the cursor is over the panel even after the main window moves", async () => {
    const panelRect = { left: 80, top: 80, width: 300, height: 300 };

    await expect(
      shouldKeepCompactPreviewVisible({
        cursor,
        panelRect,
        getMainRect: async () => movedMainRect
      })
    ).resolves.toBe(true);
  });

  it("hides when the cursor is outside both the panel and the current main window", async () => {
    await expect(
      shouldKeepCompactPreviewVisible({
        cursor,
        panelRect: { left: 500, top: 500, width: 100, height: 100 },
        getMainRect: async () => movedMainRect
      })
    ).resolves.toBe(false);
  });

  it("hides when there is no visible main window and the cursor is outside the panel", async () => {
    await expect(
      shouldKeepCompactPreviewVisible({
        cursor,
        panelRect: null,
        getMainRect: async () => null
      })
    ).resolves.toBe(false);
  });
});
