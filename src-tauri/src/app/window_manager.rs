use crate::app_state::SettingsState;
use crate::global_state::*;
#[cfg(target_os = "windows")]
use crate::infrastructure::windows_ext::WindowExt;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};

#[cfg(windows)]
use windows::Win32::Foundation::{HWND, POINT};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WS_EX_NOACTIVATE,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MonitorBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

fn monitor_bounds(monitor: &tauri::Monitor) -> MonitorBounds {
    let position = monitor.position();
    let size = monitor.size();

    MonitorBounds {
        x: position.x,
        y: position.y,
        width: size.width as i32,
        height: size.height as i32,
    }
}

fn same_monitor(a: &tauri::Monitor, b: &tauri::Monitor) -> bool {
    monitor_bounds(a) == monitor_bounds(b)
}

fn remap_fixed_window_position(
    window_pos: (i32, i32),
    window_size: (i32, i32),
    source_monitor: MonitorBounds,
    target_monitor: MonitorBounds,
) -> (i32, i32) {
    let (window_width, window_height) = window_size;
    let source_span_x = (source_monitor.width - window_width).max(0);
    let source_span_y = (source_monitor.height - window_height).max(0);
    let target_span_x = (target_monitor.width - window_width).max(0);
    let target_span_y = (target_monitor.height - window_height).max(0);

    let source_offset_x = (window_pos.0 - source_monitor.x).clamp(0, source_span_x);
    let source_offset_y = (window_pos.1 - source_monitor.y).clamp(0, source_span_y);

    let ratio_x = if source_span_x == 0 {
        0.0
    } else {
        source_offset_x as f64 / source_span_x as f64
    };
    let ratio_y = if source_span_y == 0 {
        0.0
    } else {
        source_offset_y as f64 / source_span_y as f64
    };

    let mapped_x = target_monitor.x + (ratio_x * target_span_x as f64).round() as i32;
    let mapped_y = target_monitor.y + (ratio_y * target_span_y as f64).round() as i32;

    (
        mapped_x.clamp(target_monitor.x, target_monitor.x + target_span_x),
        mapped_y.clamp(target_monitor.y, target_monitor.y + target_span_y),
    )
}

pub fn toggle_window(app: &AppHandle) {
    // Debounce rapid duplicate dispatches (e.g. global shortcut handler and
    // webview keydown both firing for the same Win+V press).
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let last_toggle = LAST_TOGGLE_TIMESTAMP.load(Ordering::Relaxed);
    if now_ms.saturating_sub(last_toggle) < 180 {
        return;
    }
    LAST_TOGGLE_TIMESTAMP.store(now_ms, Ordering::Relaxed);

    if let Some(window) = app.get_webview_window("main") {
        #[cfg(windows)]
        let mut active_center: Option<(i32, i32)> = None;
        let is_visible = window.is_visible().unwrap_or(false);
        let is_hidden_by_edge = IS_HIDDEN.load(Ordering::Relaxed);

        if is_visible && !is_hidden_by_edge {
            #[cfg(target_os = "windows")]
            WindowExt::release_win_keys();
            // A panel revealed from an edge retracts into its edge slot instead
            // of hiding and dropping the dock relationship.
            let retracted = collapse_to_edge_if_docked(app);
            if !retracted {
                let _ = window.set_focusable(false);
                let _ = window.hide();
                IS_HIDDEN.store(false, Ordering::Relaxed);
                CURRENT_DOCK.store(0, Ordering::Relaxed);
            }

            let _ = restore_last_focus(app.clone());

            NAVIGATION_ENABLED.store(false, Ordering::SeqCst);
            NAVIGATION_MODE_ACTIVE.store(false, Ordering::SeqCst);
            return;
        }

        IS_HIDDEN.store(false, Ordering::Relaxed);
        NAVIGATION_ENABLED.store(true, Ordering::SeqCst);
        let was_docked = is_hidden_by_edge;
        let current_dock_val = CURRENT_DOCK.load(Ordering::Relaxed);
        let edge_docking_enabled = app
            .state::<SettingsState>()
            .edge_docking
            .load(Ordering::Relaxed);
        let remembered_dock = LAST_DOCK_EDGE.load(Ordering::Relaxed);
        // Hotkey summon on a docked panel behaves like a hover reveal: keep the
        // dock slot and slide out flush against its edge. After an explicit close
        // via the header X button, CURRENT_DOCK is 0 but LAST_DOCK_EDGE remembers
        // the slot so the next hotkey summon restores it to that edge in docked
        // state instead of popping up as a detached floating window.
        let reopen_from_closed =
            !was_docked && !is_visible && current_dock_val == 0 && remembered_dock != 0;
        let dock_target = if current_dock_val != 0 {
            current_dock_val
        } else if reopen_from_closed {
            remembered_dock
        } else {
            0
        };
        let docking_mode = (was_docked || reopen_from_closed)
            && dock_target != 0
            && edge_docking_enabled
            && !WINDOW_PINNED.load(Ordering::Relaxed);
        if docking_mode {
            CURRENT_DOCK.store(dock_target, Ordering::Relaxed);
            LAST_DOCK_EDGE.store(dock_target, Ordering::Relaxed);
        } else {
            CURRENT_DOCK.store(0, Ordering::Relaxed);
        }
        DOCK_SUMMONED.store(docking_mode, Ordering::Relaxed);

        #[cfg(windows)]
        {
            let hwnd = WindowExt::get_foreground_window();
            let current_hwnd_val = hwnd.0 as isize;
            if current_hwnd_val != 0 {
                let mut main_hwnd_val = 0isize;
                if let Ok(h) = window.hwnd() {
                    main_hwnd_val = h.0 as isize;
                }
                if current_hwnd_val != main_hwnd_val {
                    LAST_ACTIVE_HWND.store(current_hwnd_val as usize, Ordering::Relaxed);
                    if let Some(rect) = WindowExt::get_window_rect(hwnd) {
                        let cx = (rect.left + rect.right) / 2;
                        let cy = (rect.top + rect.bottom) / 2;
                        active_center = Some((cx, cy));
                    }
                }
            }
        }

        if let Ok(size) = window.outer_size() {
            let settings = app.state::<SettingsState>();
            if docking_mode {
                // Slide out of the edge slot flush against the docked edge,
                // keeping the along-edge coordinate. Takes precedence over
                // follow_mouse so hotkey summon never detaches from the dock.
                let monitor = window
                    .current_monitor()
                    .ok()
                    .flatten()
                    .or_else(|| window.primary_monitor().ok().flatten());
                if let (Ok(position), Some(monitor)) = (window.outer_position(), monitor) {
                    let m_pos = monitor.position();
                    let m_size = monitor.size();
                    let w = size.width as i32;
                    let mx = m_pos.x;
                    let my = m_pos.y;
                    let mw = m_size.width as i32;
                    let (x, y) = match dock_target {
                        1 => (position.x, my),
                        2 => (mx, position.y),
                        3 => (mx + mw - w, position.y),
                        _ => (position.x, position.y),
                    };
                    let _ = window.set_position(tauri::Position::Physical(
                        tauri::PhysicalPosition { x, y },
                    ));
                }
            } else if settings.follow_mouse.load(Ordering::Relaxed) {
                let w = size.width as i32;
                let h = size.height as i32;

                #[cfg(windows)]
                {
                    let mut point = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut point);
                    }
                    let mut target_x = point.x - (w / 2);
                    let mut target_y = point.y + 12;

                    let mut target_monitor: Option<tauri::Monitor> = None;
                    if let Ok(monitors) = window.available_monitors() {
                        for m in &monitors {
                            let m_pos = m.position();
                            let m_size = m.size();
                            let mx = m_pos.x;
                            let my = m_pos.y;
                            let mw = m_size.width as i32;
                            let mh = m_size.height as i32;
                            if point.x >= mx
                                && point.x < mx + mw
                                && point.y >= my
                                && point.y < my + mh
                            {
                                target_monitor = Some(m.clone());
                                break;
                            }
                        }
                        if target_monitor.is_none() && !monitors.is_empty() {
                            target_monitor = Some(monitors[0].clone());
                        }
                    }

                    if let Some(m) = target_monitor.as_ref() {
                        let m_pos = m.position();
                        let m_size = m.size();
                        let mx = m_pos.x;
                        let my = m_pos.y;
                        let mw = m_size.width as i32;
                        let mh = m_size.height as i32;
                        if target_x < mx {
                            target_x = mx + 5;
                        }
                        if target_x + w > mx + mw {
                            target_x = mx + mw - w - 5;
                        }
                        if target_y + h > my + mh {
                            let above_y = point.y - h - 12;
                            if above_y >= my {
                                target_y = above_y;
                            } else {
                                target_y = my + mh - h - 5;
                            }
                        }
                        if target_y < my {
                            target_y = my + 5;
                        }
                    }

                    let _ =
                        window.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
                            x: target_x,
                            y: target_y,
                        }));
                }
            } else if was_docked {
                let mut target_monitor = window.current_monitor().ok().flatten();

                #[cfg(windows)]
                {
                    let mut point = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut point);
                    }
                    let (ref_x, ref_y) = active_center.unwrap_or((point.x, point.y));

                    if let Ok(monitors) = window.available_monitors() {
                        for m in &monitors {
                            let m_pos = m.position();
                            let m_size = m.size();
                            let mx = m_pos.x;
                            let my = m_pos.y;
                            let mw = m_size.width as i32;
                            let mh = m_size.height as i32;
                            if ref_x >= mx && ref_x < mx + mw && ref_y >= my && ref_y < my + mh {
                                target_monitor = Some(m.clone());
                                break;
                            }
                        }
                        if target_monitor.is_none() && !monitors.is_empty() {
                            target_monitor = Some(monitors[0].clone());
                        }
                    }
                }

                if let Some(monitor) = target_monitor {
                    let m_size = monitor.size();
                    let m_pos = monitor.position();
                    let w = size.width as i32;
                    let h = size.height as i32;
                    let mx = m_pos.x;
                    let my = m_pos.y;
                    let mw = m_size.width as i32;

                    match current_dock_val {
                        1 => {
                            let _ = window.set_position(tauri::Position::Physical(
                                tauri::PhysicalPosition {
                                    x: mx + (mw / 2 - w / 2),
                                    y: my + 10,
                                },
                            ));
                        }
                        2 => {
                            let _ = window.set_position(tauri::Position::Physical(
                                tauri::PhysicalPosition {
                                    x: mx + 10,
                                    y: my + 10,
                                },
                            ));
                        }
                        3 => {
                            let _ = window.set_position(tauri::Position::Physical(
                                tauri::PhysicalPosition {
                                    x: mx + mw - w - 10,
                                    y: my + 10,
                                },
                            ));
                        }
                        _ => {
                            let center_x = mx + (mw / 2) - (w / 2);
                            let center_y = my + (m_size.height as i32 / 2) - (h / 2);
                            let _ = window.set_position(tauri::Position::Physical(
                                tauri::PhysicalPosition {
                                    x: center_x,
                                    y: center_y,
                                },
                            ));
                        }
                    }
                }
            } else {
                let w = size.width as i32;
                let h = size.height as i32;

                #[cfg(windows)]
                {
                    let mut point = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut point);
                    }
                    let (ref_x, ref_y) = active_center.unwrap_or((point.x, point.y));

                    let mut target_monitor: Option<tauri::Monitor> = None;
                    if let Ok(monitors) = window.available_monitors() {
                        for m in &monitors {
                            let m_pos = m.position();
                            let m_size = m.size();
                            let mx = m_pos.x;
                            let my = m_pos.y;
                            let mw = m_size.width as i32;
                            let mh = m_size.height as i32;
                            if ref_x >= mx && ref_x < mx + mw && ref_y >= my && ref_y < my + mh {
                                target_monitor = Some(m.clone());
                                break;
                            }
                        }
                        if target_monitor.is_none() && !monitors.is_empty() {
                            target_monitor = Some(monitors[0].clone());
                        }
                    }

                    if let Some(target) = target_monitor {
                        let current = window.current_monitor().ok().flatten();
                        let is_same = current
                            .as_ref()
                            .map(|c| same_monitor(c, &target))
                            .unwrap_or(false);

                        if !is_same {
                            let mapped_position = current
                                .as_ref()
                                .and_then(|current_monitor| {
                                    window.outer_position().ok().map(|current_pos| {
                                        remap_fixed_window_position(
                                            (current_pos.x, current_pos.y),
                                            (w, h),
                                            monitor_bounds(current_monitor),
                                            monitor_bounds(&target),
                                        )
                                    })
                                })
                                .unwrap_or_else(|| {
                                    let target_bounds = monitor_bounds(&target);
                                    (
                                        target_bounds.x + (target_bounds.width - w) / 2,
                                        target_bounds.y + (target_bounds.height - h) / 2,
                                    )
                                });

                            let _ = window.set_position(tauri::Position::Physical(
                                tauri::PhysicalPosition {
                                    x: mapped_position.0,
                                    y: mapped_position.1,
                                },
                            ));
                        }
                    }
                }
            }
        }

        #[cfg(target_os = "windows")]
        WindowExt::release_win_keys();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        LAST_SHOW_TIMESTAMP.store(now, Ordering::Relaxed);

        let pinned = WINDOW_PINNED.load(Ordering::Relaxed);
        let _ = window.set_always_on_top(pinned || docking_mode);
        let _ = window.set_focusable(false);
        let _ = app.emit("window-pinned-changed", pinned);

        #[cfg(target_os = "windows")]
        {
            if let Ok(hwnd_raw) = window.hwnd() {
                unsafe {
                    let ex_style = GetWindowLongPtrW(HWND(hwnd_raw.0), GWL_EXSTYLE);
                    let _ = SetWindowLongPtrW(
                        HWND(hwnd_raw.0),
                        GWL_EXSTYLE,
                        ex_style | WS_EX_NOACTIVATE.0 as isize,
                    );
                }
                let _ = window.show();
                if pinned {
                    WindowExt::show_window_no_activate(HWND(hwnd_raw.0));
                } else {
                    WindowExt::show_window_no_activate_normal(HWND(hwnd_raw.0));
                }
            } else {
                let _ = window.show();
            }
        }

        #[cfg(not(windows))]
        {
            let _ = window.show();
        }
    }
}

#[tauri::command]
pub fn set_navigation_enabled(enabled: bool) -> Result<(), String> {
    NAVIGATION_ENABLED.store(enabled, Ordering::SeqCst);
    if !enabled {
        NAVIGATION_MODE_ACTIVE.store(false, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
pub fn set_navigation_mode(active: bool) -> Result<(), String> {
    NAVIGATION_MODE_ACTIVE.store(active, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub fn activate_window_focus(app_handle: AppHandle) -> Result<(), String> {
    if let Some(window) = app_handle.get_webview_window("main") {
        let _ = window.set_focusable(true);

        #[cfg(windows)]
        {
            if let Ok(hwnd_raw) = window.hwnd() {
                unsafe {
                    let ex_style = GetWindowLongPtrW(HWND(hwnd_raw.0), GWL_EXSTYLE);
                    let next = ex_style & !(WS_EX_NOACTIVATE.0 as isize);
                    let _ = SetWindowLongPtrW(HWND(hwnd_raw.0), GWL_EXSTYLE, next);
                }
                let _ = window.set_focus();
                WindowExt::force_focus_window(HWND(hwnd_raw.0));
                return Ok(());
            }
        }
        let _ = window.set_focus();
    }
    Ok(())
}

/// Header X button: truly close the window and drop the active dock slot so
/// hovering the old edge sliver position cannot summon it. LAST_DOCK_EDGE is
/// intentionally kept so the next Win+V restores it at that edge in docked state.
#[tauri::command]
pub fn hide_window_cmd(app_handle: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    WindowExt::release_win_keys();
    let active_dock = CURRENT_DOCK.load(Ordering::Relaxed);
    if active_dock != 0 {
        LAST_DOCK_EDGE.store(active_dock, Ordering::Relaxed);
    }
    dismiss_clipboard_window(&app_handle);
    restore_last_focus(app_handle)
}

/// Passive dismiss (Escape / non-hotkey dismiss): retract a docked panel back
/// into its edge sliver instead of dropping the dock relationship.
#[tauri::command]
pub fn dismiss_window_cmd(app_handle: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    WindowExt::release_win_keys();
    if !collapse_to_edge_if_docked(&app_handle) {
        dismiss_clipboard_window(&app_handle);
    }
    restore_last_focus(app_handle)
}

/// Passive dismissal must leave focus with the user's newly selected window.
pub fn dismiss_clipboard_window(app_handle: &AppHandle) {
    if let Some(window) = app_handle.get_webview_window("main") {
        let _ = window.set_focusable(false);
        let _ = window.hide();
        IS_HIDDEN.store(false, Ordering::Relaxed);
        CURRENT_DOCK.store(0, Ordering::Relaxed);
        DOCK_SUMMONED.store(false, Ordering::Relaxed);
        if !WINDOW_PINNED.load(Ordering::Relaxed) {
            let _ = window.set_always_on_top(false);
        }
        NAVIGATION_ENABLED.store(false, Ordering::SeqCst);
        NAVIGATION_MODE_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Slide the window back into the edge slot it is docked to instead of hiding it.
/// Used by every passive dismissal (paste, click elsewhere) so a panel that was
/// pulled out of the edge sliver retracts again instead of disappearing.
/// Returns true when the window is docked and was collapsed.
pub fn collapse_to_edge_if_docked(app_handle: &AppHandle) -> bool {
    let dock = CURRENT_DOCK.load(Ordering::Relaxed);
    if dock == 0 {
        return false;
    }
    if WINDOW_PINNED.load(Ordering::Relaxed) {
        return false;
    }
    let Some(settings) = app_handle.try_state::<SettingsState>() else {
        return false;
    };
    if !settings.edge_docking.load(Ordering::Relaxed) {
        CURRENT_DOCK.store(0, Ordering::Relaxed);
        DOCK_SUMMONED.store(false, Ordering::Relaxed);
        return false;
    }
    let Some(window) = app_handle.get_webview_window("main") else {
        return false;
    };
    let Ok(size) = window.outer_size() else {
        return false;
    };
    let Ok(position) = window.outer_position() else {
        return false;
    };
    let Some(monitor) = window.current_monitor().ok().flatten() else {
        return false;
    };

    let monitor_pos = monitor.position();
    let monitor_size = monitor.size();
    let screen_left = monitor_pos.x;
    let screen_top = monitor_pos.y;
    let screen_right = screen_left + monitor_size.width as i32;
    let window_width = size.width as i32;
    let window_height = size.height as i32;
    let hide_size = 3;

    let target = match dock {
        1 => (position.x, screen_top - window_height + hide_size),
        2 => (screen_left - window_width + hide_size, position.y),
        3 => (screen_right - hide_size, position.y),
        _ => return false,
    };

    let _ = window.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
        x: target.0,
        y: target.1,
    }));
    // The visible 3px sliver has to stay above other windows while collapsed.
    let _ = window.set_always_on_top(true);
    IS_HIDDEN.store(true, Ordering::Relaxed);
    DOCK_SUMMONED.store(false, Ordering::Relaxed);
    LAST_DOCK_EDGE.store(dock, Ordering::Relaxed);
    // Reuse the edge-monitor show grace period so a cursor sitting near the
    // edge right after a hotkey retract cannot immediately pop the panel back out.
    if let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        LAST_SHOW_TIMESTAMP.store(now.as_millis() as u64, Ordering::Relaxed);
    }
    true
}

#[tauri::command]
pub fn toggle_window_cmd(app_handle: AppHandle) -> Result<(), String> {
    toggle_window(&app_handle);
    Ok(())
}

#[tauri::command]
pub fn focus_clipboard_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(window) = app_handle.get_webview_window("main") {
        let _ = window.set_focusable(true);
        let _ = window.show();

        #[cfg(windows)]
        {
            if let Ok(hwnd_raw) = window.hwnd() {
                unsafe {
                    let ex_style = GetWindowLongPtrW(HWND(hwnd_raw.0), GWL_EXSTYLE);
                    let next = ex_style & !(WS_EX_NOACTIVATE.0 as isize);
                    let _ = SetWindowLongPtrW(HWND(hwnd_raw.0), GWL_EXSTYLE, next);
                }
                let _ = window.set_focus();
                WindowExt::force_focus_window(HWND(hwnd_raw.0));
                return Ok(());
            }
        }
        let _ = window.set_focus();
        Ok(())
    } else {
        Err("Main window not found".to_string())
    }
}

#[tauri::command]
pub fn restore_last_focus(_app_handle: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        let last_hwnd_val = LAST_ACTIVE_HWND.load(Ordering::Relaxed);
        if last_hwnd_val == 0 {
            return Ok(());
        }
        WindowExt::force_focus_window(HWND(last_hwnd_val as _));
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    Ok(())
}

/// Forces a window to the foreground, even when the TieZ process doesn't own
/// the foreground. Windows denies SetForegroundWindow to background processes
/// and drops freshly shown windows to the bottom of the z-order, which made
/// the settings window "flash and sink" when opened from the clipboard popup.
#[tauri::command]
pub fn force_window_foreground(app_handle: AppHandle, label: String) -> Result<(), String> {
    if let Some(window) = app_handle.get_webview_window(&label) {
        let _ = window.unminimize();
        let _ = window.show();

        #[cfg(windows)]
        {
            if let Ok(hwnd_raw) = window.hwnd() {
                let hwnd = HWND(hwnd_raw.0);
                unsafe {
                    // Raise above every normal window without needing
                    // activation rights, then move it back to the normal band
                    // (HWND_NOTOPMOST) so it stays coverable like any regular
                    // window instead of floating above everything forever.
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
                    );
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_NOTOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
                    );
                }
                WindowExt::force_focus_window(hwnd);
            }
        }

        let _ = window.set_focus();
    }
    Ok(())
}

pub fn release_win_keys() {
    #[cfg(target_os = "windows")]
    WindowExt::release_win_keys();
}

pub fn is_main_window_focused() -> bool {
    IS_MAIN_WINDOW_FOCUSED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::{remap_fixed_window_position, MonitorBounds};

    #[test]
    fn keeps_bottom_right_anchor_when_switching_monitors() {
        let source = MonitorBounds {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let target = MonitorBounds {
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
        };

        let mapped = remap_fixed_window_position((1610, 670), (300, 400), source, target);

        assert_eq!(mapped, (4180, 1040));
    }

    #[test]
    fn preserves_center_ratio_for_mid_screen_window() {
        let source = MonitorBounds {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let target = MonitorBounds {
            x: -1600,
            y: 0,
            width: 1600,
            height: 900,
        };

        let mapped = remap_fixed_window_position((810, 340), (300, 400), source, target);

        assert_eq!(mapped, (-800, 250));
    }

    #[test]
    fn clamps_positions_that_started_partly_outside_source_monitor() {
        let source = MonitorBounds {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let target = MonitorBounds {
            x: 1920,
            y: 0,
            width: 1280,
            height: 1024,
        };

        let mapped = remap_fixed_window_position((2000, 900), (500, 500), source, target);

        assert_eq!(mapped, (2700, 524));
    }
}
