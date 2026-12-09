//! Tray icon of the always-on collector (PLAN Phase 9): "Open WinWatch" (also a click on the icon) and "Quit WinWatch".
//! "Open" starts the Tauri UI (WinWatch.exe, installed next to this exe; ui.exe in a dev build).
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, TranslateMessage};

/// `open_now`: open the UI right away (the user started WinWatch, not the sign-in task).
pub fn start(open_now: bool) {
    std::thread::spawn(move || {
        let (open, quit) = (MenuItem::new("Open WinWatch", true, None), MenuItem::new("Quit WinWatch", true, None));
        let menu = Menu::new();
        let tray = menu.append_items(&[&open, &quit]).map_err(|e| e.to_string()).and_then(|_| {
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("WinWatch: watching downloads and disk space")
                .with_icon(icon())
                .build()
                .map_err(|e| e.to_string())
        });
        let _tray = match tray {
            Ok(t) => t,
            Err(e) => return crate::log(format_args!("tray icon off: {e}")),
        };
        let (open, quit) = (open.id().clone(), quit.id().clone());
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                open_ui();
            }
        }));
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if e.id == open {
                open_ui();
            } else if e.id == quit {
                winwatch_collector::NetTrace::stop_any(); // exit skips Drop, and a kernel trace session outlives the process
                crate::log("quit from the tray");
                std::process::exit(0);
            }
        })));
        if open_now {
            open_ui();
        }
        // The tray only works while this thread pumps window messages.
        let mut m = MSG::default();
        while unsafe { GetMessageW(&mut m, None, 0, 0) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    });
}

// shortcut: a second "Open" while the UI is up starts a second window; add tauri-plugin-single-instance if that bothers users.
fn open_ui() {
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let r = dir
        .and_then(|d| ["WinWatch.exe", "ui.exe"].iter().map(|n| d.join(n)).find(|p| p.exists()))
        .ok_or_else(|| "WinWatch.exe not found next to the collector".to_string())
        .and_then(|p| std::process::Command::new(p).spawn().map(drop).map_err(|e| e.to_string()));
    if let Err(e) = r {
        crate::log(format_args!("open WinWatch failed: {e}"));
    }
}

/// A 32×32 blue disc, drawn here so no image file or decoder is needed.
fn icon() -> Icon {
    const N: i32 = 32;
    let rgba: Vec<u8> = (0..N * N)
        .flat_map(|i| {
            let (x, y) = (i % N - N / 2, i / N - N / 2);
            if x * x + y * y <= (N / 2 - 1).pow(2) { [1, 113, 227, 255] } else { [0, 0, 0, 0] }
        })
        .collect();
    Icon::from_rgba(rgba, N as u32, N as u32).expect("32×32 RGBA icon")
}
