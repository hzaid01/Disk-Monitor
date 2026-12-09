// RAM spike: plain Win32 window with a ListView (300 rows, 2 columns) and a GDI line chart of 1,000 points.
#![windows_subsystem = "windows"]
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let pts: Vec<POINT> = (0..1000).map(|i| POINT { x: 10 + i * 9 / 10, y: 110 - ((i as f32 / 100.0).sin() * 80.0) as i32 }).collect();
                let _ = Polyline(dc, &pts);
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

fn main() -> Result<()> {
    unsafe {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: 8, dwICC: ICC_LISTVIEW_CLASSES });
        let inst = GetModuleHandleW(None)?;
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("ww"), hCursor: LoadCursorW(None, IDC_ARROW)?, hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as _), ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(Default::default(), w!("ww"), w!("WinWatch RAM spike"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 1200, 780, None, None, Some(inst.into()), None)?;
        let lv = CreateWindowExW(Default::default(), WC_LISTVIEWW, w!(""), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(LVS_REPORT), 10, 230, 1150, 480, Some(h), None, Some(inst.into()), None)?;
        for (i, (t, cx)) in [(w!("File"), 900), (w!("Size"), 200)].into_iter().enumerate() {
            let c = LVCOLUMNW { mask: LVCF_TEXT | LVCF_WIDTH, cx, pszText: PWSTR(t.as_ptr() as _), ..Default::default() };
            SendMessageW(lv, LVM_INSERTCOLUMNW, Some(WPARAM(i)), Some(LPARAM(&c as *const _ as _)));
        }
        for i in 0..300 {
            let mut name: Vec<u16> = format!("C:/Users/me/Downloads/file-{i}.iso\0").encode_utf16().collect();
            let it = LVITEMW { mask: LVIF_TEXT, iItem: i, pszText: PWSTR(name.as_mut_ptr()), ..Default::default() };
            SendMessageW(lv, LVM_INSERTITEMW, None, Some(LPARAM(&it as *const _ as _)));
            let mut size: Vec<u16> = format!("{} MB\0", i * 7).encode_utf16().collect();
            let sub = LVITEMW { iSubItem: 1, pszText: PWSTR(size.as_mut_ptr()), ..Default::default() };
            SendMessageW(lv, LVM_SETITEMTEXTW, Some(WPARAM(i as usize)), Some(LPARAM(&sub as *const _ as _)));
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}
