import { useCallback, useEffect, useRef, useState } from "react";
import type { ComponentType, ReactNode, CSSProperties, PointerEvent as ReactPointerEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, message } from "@tauri-apps/plugin-dialog";
import {
    ArchiveRestore,
    ChevronDown,
    ChevronRight,
    GripVertical,
    MessageSquare,
    Pin,
    RotateCcw,
    Settings as SettingsIcon,
    Smile,
    Tag,
    Trash2,
    X
} from "lucide-react";
import {
    ALWAYS_VISIBLE_HEADER_BUTTONS,
    DEFAULT_HEADER_BUTTON_ORDER,
    HEADER_BUTTON_LABEL_KEYS,
    HEADER_HIDDEN_KEY,
    HEADER_ORDER_KEY,
    parseHeaderButtonHidden,
    parseHeaderButtonOrder,
    serializeHeaderButtonHidden,
    serializeHeaderButtonOrder,
    type HeaderButtonId
} from "../../../../shared/config/headerButtons";
import {
    THEMES,
    getThemeLabel,
    supportsCustomBackground,
    supportsSurfaceOpacity
} from "../../../../shared/config/themes";
import type { Locale } from "../../../../shared/types";
import type { SettingsSubpage } from "../../../app/types";
import { applySettingsFontFamily, applySettingsZoom } from "../../../../shared/hooks/useSettingsWindowFont";

interface LabelWithHintProps {
    label: string;
    hint?: string | ReactNode;
    hintKey: string;
}

interface AppearanceSettingsGroupProps {
    t: (key: string) => string;
    collapsed: boolean;
    onToggle: () => void;
    LabelWithHint: ComponentType<LabelWithHintProps>;
    theme: string;
    setTheme: (val: string) => void;
    colorMode: string;
    setColorMode: (val: string) => void;
    language: Locale;
    setLanguage: (val: Locale) => void;
    showSourceAppIcon: boolean;
    setShowSourceAppIcon: (val: boolean) => void;

    compactMode: boolean;
    setCompactMode: (val: boolean) => void;
    clipboardItemFontSize: number;
    setClipboardItemFontSize: (val: number) => void;
    clipboardTagFontSize: number;
    setClipboardTagFontSize: (val: number) => void;
    customBackground: string;
    setCustomBackground: (val: string) => void;
    customBackgroundOpacity: number;
    setCustomBackgroundOpacity: (val: number) => void;
    surfaceOpacity: number;
    setSurfaceOpacity: (val: number) => void;
    saveAppSetting: (key: string, val: string) => void;
    setSettingsSubpage: (val: SettingsSubpage) => void;
    appSettings: Record<string, string>;
}

const HEADER_BUTTON_ICONS: Record<HeaderButtonId, typeof Pin> = {
    pin: Pin,
    clear: Trash2,
    tag: Tag,
    emoji: Smile,
    recycle: ArchiveRestore,
    settings: SettingsIcon,
    chat: MessageSquare,
    hide: X
};

const clampProgress = (value: number, min: number, max: number) => {
    if (max <= min) return "0%";
    const pct = ((value - min) / (max - min)) * 100;
    return `${Math.min(100, Math.max(0, pct))}%`;
};

const buildRangeStyle = (value: number, min: number, max: number) =>
    ({
        width: '100%',
        cursor: 'pointer',
        accentColor: 'var(--accent-color)',
        "--range-progress": clampProgress(value, min, max)
    }) as CSSProperties;

const AppearanceSettingsGroup = ({
    t,
    collapsed,
    onToggle,
    LabelWithHint,
    theme,
    setTheme,
    colorMode,
    setColorMode,
    language,
    setLanguage,
    showSourceAppIcon,
    setShowSourceAppIcon,

    compactMode,
    setCompactMode,
    clipboardItemFontSize,
    setClipboardItemFontSize,
    clipboardTagFontSize,
    setClipboardTagFontSize,
    customBackground,
    setCustomBackground,
    customBackgroundOpacity,
    setCustomBackgroundOpacity,
    surfaceOpacity,
    setSurfaceOpacity,
    saveAppSetting,
    setSettingsSubpage,
    appSettings
}: AppearanceSettingsGroupProps) => {
    const showCustomBackgroundControls = supportsCustomBackground(theme);
    const showSurfaceOpacityControls = supportsSurfaceOpacity(theme);

    // --- 顶栏按钮自定义（排序 + 显隐），拖拽用 pointer 事件自实现 ---
    const headerOrder = parseHeaderButtonOrder(appSettings[HEADER_ORDER_KEY]);
    const headerHidden = parseHeaderButtonHidden(appSettings[HEADER_HIDDEN_KEY]);
    const [draftHeaderOrder, setDraftHeaderOrder] = useState<HeaderButtonId[] | null>(null);
    const [draggingHeaderId, setDraggingHeaderId] = useState<HeaderButtonId | null>(null);
    const headerDragRef = useRef<{ id: HeaderButtonId; startY: number; active: boolean } | null>(null);
    const draftRef = useRef<HeaderButtonId[] | null>(null);
    const headerOrderRef = useRef(headerOrder);
    headerOrderRef.current = headerOrder;
    const headerHiddenRef = useRef(headerHidden);
    headerHiddenRef.current = headerHidden;
    const displayHeaderOrder = draftHeaderOrder ?? headerOrder;

    const saveHeaderButtons = useCallback((order: HeaderButtonId[], hidden: HeaderButtonId[]) => {
        saveAppSetting('header_button_order', serializeHeaderButtonOrder(order));
        saveAppSetting('header_button_hidden', serializeHeaderButtonHidden(hidden));
    }, [saveAppSetting]);
    const saveHeaderButtonsRef = useRef(saveHeaderButtons);
    saveHeaderButtonsRef.current = saveHeaderButtons;

    const moveHeaderButton = (from: number, to: number) => {
        if (from === to || to < 0 || to >= headerOrder.length) return;
        const next = [...headerOrder];
        const [moved] = next.splice(from, 1);
        next.splice(to, 0, moved);
        saveHeaderButtons(next, headerHidden);
    };

    const beginHeaderDrag = (e: ReactPointerEvent<HTMLElement>, id: HeaderButtonId) => {
        if (e.button !== 0) return;
        if ((e.target as HTMLElement).closest('button, label, input, select, a')) return;
        headerDragRef.current = { id, startY: e.clientY, active: false };
    };

    useEffect(() => {
        const onMove = (e: PointerEvent) => {
            const drag = headerDragRef.current;
            if (!drag) return;
            if (!drag.active) {
                if (Math.abs(e.clientY - drag.startY) < 4) return;
                drag.active = true;
                const base = [...headerOrderRef.current];
                draftRef.current = base;
                setDraftHeaderOrder(base);
                setDraggingHeaderId(drag.id);
            }
            const rows = Array.from(document.querySelectorAll<HTMLElement>('[data-header-row]'));
            let targetId: HeaderButtonId | null = null;
            for (const row of rows) {
                const rect = row.getBoundingClientRect();
                if (e.clientY >= rect.top && e.clientY <= rect.bottom) {
                    targetId = (row.dataset.headerRow || null) as HeaderButtonId | null;
                    break;
                }
            }
            if (!targetId || targetId === drag.id) return;
            const cur = draftRef.current;
            if (!cur) return;
            const from = cur.indexOf(drag.id);
            const to = cur.indexOf(targetId);
            if (from < 0 || to < 0 || from === to) return;
            const next = [...cur];
            next.splice(from, 1);
            next.splice(to, 0, drag.id);
            draftRef.current = next;
            setDraftHeaderOrder(next);
        };
        const onUp = () => {
            const drag = headerDragRef.current;
            if (!drag) return;
            const wasActive = drag.active;
            headerDragRef.current = null;
            setDraggingHeaderId(null);
            if (wasActive && draftRef.current) {
                saveHeaderButtonsRef.current(draftRef.current, headerHiddenRef.current);
            }
            draftRef.current = null;
            setDraftHeaderOrder(null);
        };
        window.addEventListener('pointermove', onMove);
        window.addEventListener('pointerup', onUp);
        window.addEventListener('pointercancel', onUp);
        return () => {
            window.removeEventListener('pointermove', onMove);
            window.removeEventListener('pointerup', onUp);
            window.removeEventListener('pointercancel', onUp);
        };
    }, []);

    // 预览字号/字体由预览窗自己在悬停时读库，设置窗字号/字体由本窗口自己应用，
    // 所以这里只是编辑入口，自己拉一次当前值即可，不必挤进 AppState 的跨窗口链路。
    const [previewFontSize, setPreviewFontSize] = useState(14);
    const [previewFontFamily, setPreviewFontFamily] = useState("default");
    const [settingsZoomPercent, setSettingsZoomPercent] = useState(100);
    const [settingsFontFamily, setSettingsFontFamily] = useState("default");
    useEffect(() => {
        invoke<Record<string, string>>("get_settings")
            .then((settings) => {
                const size = parseInt(settings?.["app.preview_font_size"] || "", 10);
                if (Number.isFinite(size)) setPreviewFontSize(size);
                if (settings?.["app.preview_font_family"]) {
                    setPreviewFontFamily(settings["app.preview_font_family"]);
                }
                const zoom = parseFloat(settings?.["app.settings_zoom"] || "");
                if (Number.isFinite(zoom)) setSettingsZoomPercent(Math.round(zoom * 100));
                if (settings?.["app.settings_font_family"]) {
                    setSettingsFontFamily(settings["app.settings_font_family"]);
                }
            })
            .catch(() => { });
    }, []);

    const fontFamilyOptions = [
        { value: "default", label: t('font_follow_theme') || '跟随主题' },
        { value: "sans", label: t('font_sans') || '无衬线（雅黑/系统）' },
        { value: "serif", label: t('font_serif') || '衬线（Times/宋体）' },
        { value: "songti", label: t('font_songti') || '宋体' },
        { value: "kaiti", label: t('font_kaiti') || '楷体' },
        { value: "mono", label: t('font_mono') || '等宽（代码）' },
    ];

    return (
    <div className={`settings-group ${collapsed ? 'collapsed' : ''}`}>
        <div className="group-header" onClick={onToggle}>
            <h3 style={{ margin: 0 }}>{t('appearance_settings')}</h3>
            {collapsed ? <ChevronRight size={16} /> : <ChevronDown size={16} />}
        </div>
        {!collapsed && (
            <div className="group-content">
                <div className="setting-item column">
                    <div className="item-label-group" style={{ marginBottom: '8px' }}>
                        <span className="item-label">{t('visual_theme')}</span>
                    </div>
                    <div className="settings-choice-grid theme-choice-grid">
                        {THEMES.map(themeItem => (
                            <button
                                key={themeItem.id}
                                onClick={() => {
                                    setTheme(themeItem.id);
                                    saveAppSetting('theme', themeItem.id);
                                }}
                                className={`btn-icon theme-choice-btn ${theme === themeItem.id ? 'active' : ''}`}
                                type="button"
                            >
                                <span className="theme-choice-title">
                                    {getThemeLabel(themeItem.id, language)}
                                </span>
                            </button>
                        ))}
                        <button
                            onClick={() => setSettingsSubpage("theme-store")}
                            className="btn-icon theme-choice-btn"
                            type="button"
                            style={{ gridColumn: "span 3", fontSize: "11px", opacity: 0.85 }}
                        >
                            <span className="theme-choice-title">
                                {t("theme_store") || "🎨 主题商店"}
                            </span>
                        </button>
                    </div>
                </div>

                <div className="setting-item column">
                    <div className="item-label-group" style={{ marginBottom: '8px' }}>
                        <span className="item-label">{t('color_mode')}</span>
                    </div>
                    <div className="settings-inline-choice-row">
                        {[
                            { id: 'system', name: t('mode_system') },
                            { id: 'light', name: t('mode_light') },
                            { id: 'dark', name: t('mode_dark') }
                        ].map(modeItem => (
                            <button
                                key={modeItem.id}
                                onClick={() => {
                                    console.log('[THEME DEBUG] Saving color_mode:', modeItem.id);
                                    setColorMode(modeItem.id);
                                    saveAppSetting('color_mode', modeItem.id);
                                }}
                                className={`btn-icon settings-inline-choice-btn ${colorMode === modeItem.id ? 'active' : ''}`}
                            >
                                {modeItem.name}
                            </button>
                        ))}
                    </div>
                </div>

                <div className="setting-item column no-border">
                    <div className="item-label-group" style={{ marginBottom: '8px' }}>
                        <span className="item-label">{t('language')}</span>
                    </div>
                    <div className="settings-inline-choice-row">
                        {[
                            { id: 'zh', name: '简体' },
                            { id: 'tw', name: '繁體' },
                            { id: 'en', name: 'English' }
                        ].map(lang => (
                            <button
                                key={lang.id}
                                onClick={() => {
                                    setLanguage(lang.id as Locale);
                                    saveAppSetting('language', lang.id);
                                }}
                                className={`btn-icon settings-inline-choice-btn ${language === lang.id ? 'active' : ''}`}
                            >
                                {lang.name}
                            </button>
                        ))}
                    </div>
                </div>



                <div className="setting-item">
                    <LabelWithHint
                        label={t('show_source_app_icon') || '显示来源应用图标'}
                        hint={t('show_source_app_icon_hint') || '关闭后不显示来源应用图标，改为显示剪贴板条目类型图标'}
                        hintKey="show_source_app_icon"
                    />
                    <label className="switch">
                        <input
                            className="cb"
                            type="checkbox"
                            checked={showSourceAppIcon}
                            onChange={(e) => {
                                const val = e.target.checked;
                                setShowSourceAppIcon(val);
                                saveAppSetting('show_source_app_icon', String(val));
                            }}
                        />
                        <div className="toggle"><div className="left" /><div className="right" /></div>
                    </label>
                </div>

                <div className="setting-item column header-button-customizer">
                    <LabelWithHint
                        label={t('header_buttons_customize') || '顶栏按钮自定义'}
                        hint={t('header_buttons_customize_hint') || '拖动或点箭头调整右上角按钮顺序，可按需隐藏'}
                        hintKey="header_buttons_customize"
                    />
                    <div className="header-button-order-list" style={{ width: '100%', marginTop: '10px', display: 'flex', flexDirection: 'column', gap: '6px' }}>
                        {displayHeaderOrder.map((id, index) => {
                            const Icon = HEADER_BUTTON_ICONS[id];
                            const alwaysVisible = ALWAYS_VISIBLE_HEADER_BUTTONS.includes(id);
                            const visible = !headerHidden.includes(id);
                            const isDragging = draggingHeaderId === id;
                            return (
                                <div
                                    key={id}
                                    data-header-row={id}
                                    onPointerDown={(e) => beginHeaderDrag(e, id)}
                                    className={`header-button-order-row${isDragging ? ' dragging' : ''}`}
                                    style={{
                                        display: 'flex', alignItems: 'center', gap: '8px',
                                        padding: '6px 8px', border: '1px solid var(--border-dark)',
                                        background: 'var(--bg-input)', color: 'var(--text-primary)',
                                        opacity: visible ? 1 : 0.55, cursor: 'grab',
                                        touchAction: 'none',
                                        ...(isDragging ? { boxShadow: '0 4px 12px rgba(0,0,0,0.18)' } : {})
                                    }}
                                >
                                    <GripVertical size={14} style={{ opacity: 0.6, flexShrink: 0 }} />
                                    <Icon size={15} style={{ flexShrink: 0 }} />
                                    <span style={{ flex: 1, fontSize: '12px' }}>
                                        {t(HEADER_BUTTON_LABEL_KEYS[id]) || id}
                                        {alwaysVisible ? ` (${t('header_buttons_locked') || '常驻'})` : ''}
                                    </span>
                                    <button
                                        type="button"
                                        className="btn-icon"
                                        title={t('move_up') || '上移'}
                                        disabled={index === 0}
                                        onClick={() => moveHeaderButton(index, index - 1)}
                                        style={{ width: '24px', height: '24px' }}
                                    >▲</button>
                                    <button
                                        type="button"
                                        className="btn-icon"
                                        title={t('move_down') || '下移'}
                                        disabled={index === headerOrder.length - 1}
                                        onClick={() => moveHeaderButton(index, index + 1)}
                                        style={{ width: '24px', height: '24px' }}
                                    >▼</button>
                                    <label className="switch" title={alwaysVisible ? (t('header_buttons_locked') || '常驻') : undefined}>
                                        <input
                                            className="cb"
                                            type="checkbox"
                                            checked={visible}
                                            disabled={alwaysVisible}
                                            onChange={(e) => {
                                                const enabled = e.target.checked;
                                                const nextHidden = enabled
                                                    ? headerHidden.filter(item => item !== id)
                                                    : [...headerHidden, id];
                                                saveHeaderButtons(headerOrder, nextHidden);
                                            }}
                                        />
                                        <div className="toggle"><div className="left" /><div className="right" /></div>
                                    </label>
                                </div>
                            );
                        })}
                    </div>
                    <button
                        type="button"
                        className="setting-reset-btn"
                        style={{
                            marginTop: '10px', alignSelf: 'flex-end', display: 'inline-flex',
                            alignItems: 'center', gap: '6px', padding: '4px 10px',
                            border: '1px solid var(--border-dark)', background: 'var(--bg-input)',
                            color: 'var(--text-primary)', cursor: 'pointer', fontSize: '12px'
                        }}
                        onClick={() => {
                            setDraggingHeaderId(null);
                            setDraftHeaderOrder(null);
                            draftRef.current = null;
                            headerDragRef.current = null;
                            saveHeaderButtons([...DEFAULT_HEADER_BUTTON_ORDER], []);
                        }}
                    >
                        <RotateCcw size={13} />
                        {t('header_buttons_reset') || '恢复默认'}
                    </button>
                </div>

                <div className="setting-item">
                    <LabelWithHint
                        label={t('compact_mode') || 'Compact Mode'}
                        hint={t('compact_mode_hint') || 'When enabled, clipboard list displays more densely with more entries visible. Hover to preview.'}
                        hintKey="compact_mode"
                    />
                    <label className="switch">
                        <input
                            className="cb"
                            type="checkbox"
                            checked={compactMode}
                            onChange={(e) => {
                                const val = e.target.checked;
                                setCompactMode(val);
                                saveAppSetting('compact_mode', String(val));
                            }}
                        />
                        <div className="toggle"><div className="left" /><div className="right" /></div>
                    </label>
                </div>

                <div className="setting-item column">
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
                        <LabelWithHint
                            label={t('clipboard_item_font_size') || '条目字体大小'}
                            hint={t('clipboard_item_font_size_hint') || '调整剪贴板首页条目内容的字体大小'}
                            hintKey="clipboard_item_font_size"
                        />
                        <span className="hint" style={{ fontSize: '10px', color: 'var(--text-secondary)', whiteSpace: 'nowrap' }}>
                            {clipboardItemFontSize}px
                        </span>
                    </div>
                    <input
                        type="range"
                        min="11"
                        max="18"
                        step="1"
                        value={clipboardItemFontSize}
                        onChange={(e) => {
                            const val = parseInt(e.target.value);
                            setClipboardItemFontSize(val);
                            saveAppSetting('clipboard_item_font_size', String(val));
                        }}
                        style={buildRangeStyle(clipboardItemFontSize, 11, 18)}
                    />
                </div>

                <div className="setting-item column">
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
                        <LabelWithHint
                            label={t('clipboard_tag_font_size') || '标签字体大小'}
                            hint={t('clipboard_tag_font_size_hint') || '调整剪贴板条目标签的字体大小'}
                            hintKey="clipboard_tag_font_size"
                        />
                        <span className="hint" style={{ fontSize: '10px', color: 'var(--text-secondary)', whiteSpace: 'nowrap' }}>
                            {clipboardTagFontSize}px
                        </span>
                    </div>
                    <input
                        type="range"
                        min="8"
                        max="14"
                        step="1"
                        value={clipboardTagFontSize}
                        onChange={(e) => {
                            const val = parseInt(e.target.value);
                            setClipboardTagFontSize(val);
                            saveAppSetting('clipboard_tag_font_size', String(val));
                        }}
                        style={buildRangeStyle(clipboardTagFontSize, 8, 14)}
                    />
                </div>

                <div className="setting-item column">
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
                        <LabelWithHint
                            label={t('preview_font_size') || '预览字号'}
                            hint={t('preview_font_size_hint') || '悬停预览面板正文的字号；在预览窗里按住 Ctrl 滚轮也能直接调'}
                            hintKey="preview_font_size"
                        />
                        <span className="hint" style={{ fontSize: '10px', color: 'var(--text-secondary)', whiteSpace: 'nowrap' }}>
                            {previewFontSize}px
                        </span>
                    </div>
                    <input
                        type="range"
                        min="11"
                        max="28"
                        step="1"
                        value={previewFontSize}
                        onChange={(e) => {
                            const val = parseInt(e.target.value);
                            setPreviewFontSize(val);
                            saveAppSetting('preview_font_size', String(val));
                        }}
                        style={buildRangeStyle(previewFontSize, 11, 28)}
                    />
                </div>

                <div className="setting-item column">
                    <LabelWithHint
                        label={t('preview_font_family') || '预览字体'}
                        hint={t('preview_font_family_hint') || '悬停预览面板正文使用的字体'}
                        hintKey="preview_font_family"
                    />
                    <select
                        value={previewFontFamily}
                        onChange={(e) => {
                            setPreviewFontFamily(e.target.value);
                            saveAppSetting('preview_font_family', e.target.value);
                        }}
                        style={{
                            padding: '4px 8px',
                            borderRadius: '4px',
                            border: '1px solid var(--border-color)',
                            background: 'var(--input-bg)',
                            color: 'var(--text-color)',
                            fontSize: '14px'
                        }}
                    >
                        {fontFamilyOptions.map((o) => (
                            <option key={o.value} value={o.value}>{o.label}</option>
                        ))}
                    </select>
                </div>

                <div className="setting-item column">
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
                        <LabelWithHint
                            label={t('settings_font_size') || '设置窗口字号'}
                            hint={t('settings_font_size_hint') || '整窗一起缩放（含图标与间距），改完立刻生效'}
                            hintKey="settings_font_size"
                        />
                        <span className="hint" style={{ fontSize: '10px', color: 'var(--text-secondary)', whiteSpace: 'nowrap' }}>
                            {settingsZoomPercent}%
                        </span>
                    </div>
                    <input
                        type="range"
                        min="80"
                        max="160"
                        step="5"
                        value={settingsZoomPercent}
                        onChange={(e) => {
                            const percent = parseInt(e.target.value);
                            const zoom = percent / 100;
                            setSettingsZoomPercent(percent);
                            saveAppSetting('settings_zoom', String(zoom));
                            applySettingsZoom(zoom);
                        }}
                        style={buildRangeStyle(settingsZoomPercent, 80, 160)}
                    />
                </div>

                <div className="setting-item column">
                    <LabelWithHint
                        label={t('settings_font_family') || '设置窗口字体'}
                        hint={t('settings_font_family_hint') || '设置窗口全部文字使用的字体'}
                        hintKey="settings_font_family"
                    />
                    <select
                        value={settingsFontFamily}
                        onChange={(e) => {
                            setSettingsFontFamily(e.target.value);
                            saveAppSetting('settings_font_family', e.target.value);
                            applySettingsFontFamily(e.target.value);
                        }}
                        style={{
                            padding: '4px 8px',
                            borderRadius: '4px',
                            border: '1px solid var(--border-color)',
                            background: 'var(--input-bg)',
                            color: 'var(--text-color)',
                            fontSize: '14px'
                        }}
                    >
                        {fontFamilyOptions.map((o) => (
                            <option key={o.value} value={o.value}>{o.label}</option>
                        ))}
                    </select>
                </div>

                {(showCustomBackgroundControls || showSurfaceOpacityControls) && (
                    <>
                        {showCustomBackgroundControls && (
                        <div className="setting-item column no-border">
                            <div className="item-label-group" style={{ marginBottom: '8px' }}>
                                <span className="item-label">{t('custom_background') || '自定义背景'}</span>
                            </div>
                            <div style={{ display: 'flex', gap: '8px', width: '100%', alignItems: 'center' }}>
                                <button
                                    onClick={async () => {
                                        try {
                                            const selected = await open({
                                                multiple: false,
                                                filters: [{
                                                    name: 'Image',
                                                    extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif']
                                                }]
                                            });
                                            if (selected && typeof selected === 'string') {
                                                try {
                                                    const stats = await invoke<{ size: number }>('get_file_size', { path: selected });
                                                    const maxSize = 10 * 1024 * 1024;
                                                    if (stats.size > maxSize) {
                                                        await message(
                                                            t('background_size_error') || `图片文件过大！请选择小于 ${Math.round(maxSize / 1024 / 1024)}MB 的图片。`,
                                                            { title: t('error') || '错误', kind: 'error' }
                                                        );
                                                        return;
                                                    }
                                                } catch (e) { console.warn(e); }
                                                setCustomBackground(selected);
                                                saveAppSetting('custom_background', selected);
                                            }
                                        } catch (err) { console.error(err); }
                                    }}
                                    className="btn-icon"
                                    style={{ flex: 1, height: '36px', fontSize: '12px', fontWeight: 'bold' }}
                                >
                                    {customBackground ? (t('change_background') || '更换背景') : (t('choose_background') || '选择背景')}
                                </button>
                                {customBackground && (
                                    <button
                                        onClick={() => {
                                            setCustomBackground('');
                                            saveAppSetting('custom_background', '');
                                        }}
                                        className="btn-icon"
                                        style={{ height: '36px', fontSize: '12px', fontWeight: 'bold', padding: '0 12px' }}
                                        title={t('clear_background') || '清除背景'}
                                    >
                                        <X size={16} />
                                    </button>
                                )}
                            </div>
                            {customBackground && (
                                <div style={{ fontSize: '11px', color: 'var(--text-secondary)', marginTop: '4px', wordBreak: 'break-all' }}>
                                    {customBackground.split(/[/\\]/).pop()}
                                </div>
                            )}

                            {customBackground && (
                                <div className="setting-item column no-border" style={{ marginTop: '12px' }}>
                                    <div className="item-label-group" style={{ marginBottom: '4px', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' }}>
                                        <span className="item-label">{t('background_opacity')}</span>
                                        <span className="hint" style={{ fontSize: '10px', color: 'var(--text-secondary)' }}>{customBackgroundOpacity}%</span>
                                    </div>
                                    <input
                                        type="range"
                                        min="0"
                                        max="100"
                                        value={customBackgroundOpacity}
                                        onChange={(e) => {
                                            const val = parseInt(e.target.value);
                                            setCustomBackgroundOpacity(val);
                                            saveAppSetting('custom_background_opacity', String(val));
                                        }}
                                        style={buildRangeStyle(customBackgroundOpacity, 0, 100)}
                                    />
                                </div>
                            )}
                        </div>
                        )}

                        {showSurfaceOpacityControls && (
                        <div className="setting-item column">
                            <div className="item-label-group" style={{ marginBottom: '4px', flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' }}>
                                <span className="item-label">{t('surface_opacity') || '界面底板透明度'}</span>
                                <span className="hint" style={{ fontSize: '10px', color: 'var(--text-secondary)' }}>{surfaceOpacity}%</span>
                            </div>
                            <input
                                type="range"
                                min="0"
                                max="100"
                                value={surfaceOpacity}
                                onChange={(e) => {
                                    const val = parseInt(e.target.value);
                                    setSurfaceOpacity(val);
                                    saveAppSetting('surface_opacity', String(val));
                                }}
                                style={buildRangeStyle(surfaceOpacity, 0, 100)}
                            />
                        </div>
                        )}
                    </>
                )}
            </div>
        )}
    </div>
    );
};

export default AppearanceSettingsGroup;
