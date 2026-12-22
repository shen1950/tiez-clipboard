import type { Locale } from "../types";

const SENSITIVE_MASK = "...";
const URL_PROTOCOL_RE = /^([a-zA-Z][a-zA-Z0-9+\-.]*:\/\/)/;
const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

interface MaskOptions {
  prefixVisible: number;
  suffixVisible: number;
  maskEmailDomain: boolean;
}

const DEFAULT_MASK_OPTIONS: MaskOptions = {
  prefixVisible: 3,
  suffixVisible: 3,
  maskEmailDomain: false,
};

const MIN_MASKED_CHARS = 2;

const maskMiddleChars = (value: string, prefixVisibleCount: number, suffixVisibleCount: number) => {
  const chars = Array.from(value);
  if (chars.length <= MIN_MASKED_CHARS) {
    return SENSITIVE_MASK;
  }

  const available = chars.length - MIN_MASKED_CHARS;
  const totalRequested = prefixVisibleCount + suffixVisibleCount;
  let prefix: number, suffix: number;
  if (totalRequested <= available) {
    prefix = prefixVisibleCount;
    suffix = suffixVisibleCount;
  } else {
    prefix = totalRequested > 0 ? Math.floor(available * prefixVisibleCount / totalRequested) : 0;
    suffix = Math.min(suffixVisibleCount, available - prefix);
  }

  return `${chars.slice(0, prefix).join("")}${SENSITIVE_MASK}${chars.slice(chars.length - suffix).join("")}`;
};

// Helper function to generate a consistent color from a string based on theme
export const getTagColor = (tag: string, theme: string) => {
  let hash = 0;
  for (let i = 0; i < tag.length; i++) {
    hash = tag.charCodeAt(i) + ((hash << 5) - hash);
  }

  // Use a larger prime and multiple rotations to ensure strings that are similar
  // (like "tag1" and "tag2") produce very different hues.
  const hue = Math.abs((hash * 137.508 + (hash >> 3)) % 360);

  if (theme === "retro") {
    // Retro: Keep mechanical saturation, but avoid overly dark chips.
    return `hsl(${hue}, 58%, 48%)`;
  } else {
    // Modern: Slightly lighter to keep tag chips readable.
    return `hsl(${hue}, 76%, 62%)`;
  }
};

export const getTagTextColor = (backgroundColor: string) => {
  void backgroundColor;
  return "#ffffff";
};

export const getConciseTime = (timestamp: number, language: Locale) => {
  const diff = Date.now() - timestamp;
  const seconds = Math.floor(diff / 1000);

  if (language === "zh") {
    if (seconds < 60) return "< 1分钟";
    if (seconds < 3600) return `${Math.floor(seconds / 60)}分钟前`;
    if (seconds < 86400) return `${Math.floor(seconds / 3600)}小时前`;
    return `${Math.floor(seconds / 86400)}天前`;
  } else {
    if (seconds < 60) return "< 1m";
    if (seconds < 3600) return `${Math.floor(seconds / 60)}m ago`;
    if (seconds < 86400) return `${Math.floor(seconds / 3600)}h ago`;
    return `${Math.floor(seconds / 86400)}d ago`;
  }
};

/**
 * 时间列的占位文案：getConciseTime 在该语言下最宽的形态（四位数天数）。
 * 列表每条的时间列都按它撑开、实际文案右对齐，前面的按钮组才不会随
 * “7小时前 / 26天前”的宽窄左右挪动。
 */
export const getConciseTimeReserveLabel = (language: Locale) =>
    getConciseTime(Date.now() - 8888 * 86400000, language);

export const formatSensitivePreview = (
  content: string,
  contentType: string,
  options?: Partial<MaskOptions>
) => {
  if (!content) return "";

  const opts = { ...DEFAULT_MASK_OPTIONS, ...options };

  if (contentType === "url") {
    const protocolMatch = content.match(URL_PROTOCOL_RE);
    if (!protocolMatch) {
      return maskMiddleChars(content, opts.prefixVisible, opts.suffixVisible);
    }

    const protocol = protocolMatch[0];
    const rest = content.slice(protocol.length);
    const maskedRest = maskMiddleChars(rest, opts.prefixVisible, opts.suffixVisible);
    return `${protocol}${maskedRest}`;
  }

  if (EMAIL_RE.test(content.trim())) {
    const email = content.trim();
    const atIndex = email.indexOf("@");
    const localPart = email.slice(0, atIndex);
    const domainPart = email.slice(atIndex + 1);

    const maskedLocal = maskMiddleChars(localPart, opts.prefixVisible, opts.suffixVisible);
    if (opts.maskEmailDomain) {
      const maskedDomain = maskMiddleChars(domainPart, opts.prefixVisible, opts.suffixVisible);
      return `${maskedLocal}@${maskedDomain}`;
    }
    return `${maskedLocal}@${domainPart}`;
  }

  return maskMiddleChars(content, opts.prefixVisible, opts.suffixVisible);
};

const BYTES_PER_UNIT = 1024;

/**
 * Format a byte count the way clipboard previews usually show it:
 * `923 KB`, `1.5 MB`, `2 GB`. Values under 1 KB stay in bytes.
 */
export const formatFileSize = (bytes: number): string => {
  if (!Number.isFinite(bytes) || bytes < 0) return "";
  if (bytes < BYTES_PER_UNIT) return `${bytes} B`;

  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / BYTES_PER_UNIT;
  let unitIndex = 0;
  while (value >= BYTES_PER_UNIT && unitIndex < units.length - 1) {
    value /= BYTES_PER_UNIT;
    unitIndex += 1;
  }
  const rounded = unitIndex === 0 ? Math.round(value) : Math.round(value * 10) / 10;
  return `${rounded} ${units[unitIndex]}`;
};

/**
 * 条目有没有可定位的本地文件：只看内容本身是不是绝对路径，不看 content_type。
 * 图片/视频/文件条目都是路径；文本、代码里存的路径同样能定位；url 与富文本没有落盘位置。
 * 多文件条目取第一个（它们通常在同一目录里）。
 */
export const resolveEntryFilePath = (content?: string): string | null => {
  const first = (content || "").trim().split(/\r?\n/)[0]?.trim() ?? "";
  if (!first || /^data:/i.test(first) || /^https?:/i.test(first)) return null;
  const is_drive_path = /^[a-zA-Z]:[\\/]/.test(first);
  const is_unc_path = /^\\\\[^\\]+\\/.test(first);
  return is_drive_path || is_unc_path ? first : null;
};
