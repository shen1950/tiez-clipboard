/** 右上角顶栏按钮的持久化顺序与显隐配置。 */

export const HEADER_BUTTON_IDS = [
  "pin",
  "clear",
  "tag",
  "emoji",
  "recycle",
  "settings",
  "chat",
  "hide"
] as const;

export type HeaderButtonId = (typeof HEADER_BUTTON_IDS)[number];

/** 与改造前 AppHeader 的按钮顺序完全一致。 */
export const DEFAULT_HEADER_BUTTON_ORDER: HeaderButtonId[] = [...HEADER_BUTTON_IDS];

/** 关闭按钮必须常驻，保证窗口任何时候都能收起。 */
export const ALWAYS_VISIBLE_HEADER_BUTTONS: readonly HeaderButtonId[] = ["hide"];

/** 在主界面才出现的按钮；其余（pin/chat/hide）在子页面也保留。 */
export const MAIN_VIEW_ONLY_HEADER_BUTTONS: readonly HeaderButtonId[] = [
  "clear",
  "tag",
  "emoji",
  "recycle",
  "settings"
];

export const HEADER_ORDER_KEY = "app.header_button_order";
export const HEADER_HIDDEN_KEY = "app.header_button_hidden";

const ID_SET = new Set<string>(HEADER_BUTTON_IDS);

export const HEADER_BUTTON_LABEL_KEYS: Record<HeaderButtonId, string> = {
  pin: "pin",
  clear: "clear_history",
  tag: "tag_manager",
  emoji: "emoji_panel",
  recycle: "recycle_bin",
  settings: "settings",
  chat: "open_chat",
  hide: "hide"
};

/** 容错解析：去重、过滤非法 ID、补全缺失按钮，保证 8 个按钮永远各出现一次。 */
export function parseHeaderButtonOrder(raw?: string | null): HeaderButtonId[] {
  const seen = new Set<HeaderButtonId>();
  const result: HeaderButtonId[] = [];
  for (const part of (raw || "").split(",")) {
    const id = part.trim();
    if (ID_SET.has(id) && !seen.has(id as HeaderButtonId)) {
      const typed = id as HeaderButtonId;
      seen.add(typed);
      result.push(typed);
    }
  }
  for (const id of DEFAULT_HEADER_BUTTON_ORDER) {
    if (!seen.has(id)) result.push(id);
  }
  return result;
}

export function parseHeaderButtonHidden(raw?: string | null): HeaderButtonId[] {
  const hidden = new Set<HeaderButtonId>();
  for (const part of (raw || "").split(",")) {
    const id = part.trim();
    if (ID_SET.has(id) && !ALWAYS_VISIBLE_HEADER_BUTTONS.includes(id as HeaderButtonId)) {
      hidden.add(id as HeaderButtonId);
    }
  }
  return DEFAULT_HEADER_BUTTON_ORDER.filter((id) => hidden.has(id));
}

export function serializeHeaderButtonOrder(order: HeaderButtonId[]): string {
  return parseHeaderButtonOrder(order.join(",")).join(",");
}

export function serializeHeaderButtonHidden(hidden: HeaderButtonId[]): string {
  return parseHeaderButtonHidden(hidden.join(",")).join(",");
}
