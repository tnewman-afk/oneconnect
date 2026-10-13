// SPDX-License-Identifier: GPL-3.0-only
//! Best-effort browser residency hints. Native connections/queues remain independent.
use tauri::Manager;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows_core::Interface;

pub fn set_active(window: &tauri::Window, active: bool) {
    let Some(view) = window.get_webview_window(window.label()) else {
        return;
    };
    // Tauri dispatches this callback on the webview thread. No COM references
    // leave that thread, and older runtimes without this interface keep working.
    let _ = view.with_webview(move |platform| unsafe {
        let Ok(core) = platform.controller().CoreWebView2() else {
            return;
        };
        let Ok(memory) = core.cast::<ICoreWebView2_19>() else {
            return;
        };
        let level = if active {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        };
        let _ = memory.SetMemoryUsageTargetLevel(level);
    });
}
