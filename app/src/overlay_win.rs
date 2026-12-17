//! Windows: capa transparente a pantalla completa encima de CS2 (no coge el foco ni los clics) que dibuja
//! un marco brillante sobre las casillas recomendadas del menú de compra real. El color magenta es el
//! transparente. Se ve encima de CS2 en modo "Ventana a pantalla completa".
use serde_json::Value;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SRC: Mutex<Option<fn() -> Option<Value>>> = Mutex::new(None);
static CUR: Mutex<Option<Value>> = Mutex::new(None);
static KEY: Mutex<Option<fn(&str)>> = Mutex::new(None);
static PREV: Mutex<[bool; 2]> = Mutex::new([false; 2]);
static TICK: Mutex<u32> = Mutex::new(0);
const KEYC: u32 = rgb(255, 0, 255); // color transparente

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
const fn rgb(r: u32, g: u32, b: u32) -> u32 { r | (g << 8) | (b << 16) }

pub fn start(src: fn() -> Option<Value>, key: fn(&str)) {
    *SRC.lock().unwrap() = Some(src);
    *KEY.lock().unwrap() = Some(key);
    std::thread::spawn(|| unsafe { run() });
}

unsafe fn run() {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls = wide("CS2CoachBrillo");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);
        let title = wide("CS2 Coach · Brillo");
        let ex = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let hwnd = CreateWindowExW(ex, cls.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, w, h, null_mut(), null_mut(), hinst, null());
        if hwnd.is_null() { return; }
        SetLayeredWindowAttributes(hwnd, KEYC, 255, LWA_COLORKEY);
        SetTimer(hwnd, 1, 120, None);
        SetTimer(hwnd, 2, 30, None); // teclas B / Esc con CS2 en primer plano
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER if wp == 2 => {
                let fg = GetForegroundWindow();
                let mut buf = [0u16; 64];
                let n = GetWindowTextW(fg, buf.as_mut_ptr(), 64);
                let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
                let en_cs2 = title.contains("Counter-Strike");
                let now = [GetAsyncKeyState(0x42) as u16 & 0x8000 != 0, GetAsyncKeyState(0x1B) as u16 & 0x8000 != 0];
                let mut prev = PREV.lock().unwrap();
                if en_cs2 {
                    if let Some(k) = *KEY.lock().unwrap() {
                        if now[0] && !prev[0] { k("b"); }
                        if now[1] && !prev[1] { k("esc"); }
                    }
                }
                *prev = now;
                0
            }
            WM_TIMER => {
                let src = *SRC.lock().unwrap();
                let r = src.and_then(|f| f());
                let mut cur = CUR.lock().unwrap();
                match r {
                    Some(r) => {
                        *cur = Some(r);
                        drop(cur);
                        *TICK.lock().unwrap() += 1;
                        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
                        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                        InvalidateRect(hwnd, null(), 0);
                    }
                    None => {
                        if cur.is_some() { *cur = None; ShowWindow(hwnd, SW_HIDE); }
                    }
                }
                0
            }
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                // doble búfer para que no parpadee
                let mem = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
                let old = SelectObject(mem, bmp as _);
                fill(mem, 0, 0, rc.right, rc.bottom, KEYC);
                if let Some(r) = CUR.lock().unwrap().clone() { draw(mem, &r, rc.right, rc.bottom); }
                BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteObject(bmp as _);
                DeleteDC(mem);
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

unsafe fn fill(hdc: HDC, l: i32, t: i32, r: i32, b: i32, c: u32) {
    unsafe {
        let br = CreateSolidBrush(c);
        let rc = RECT { left: l, top: t, right: r, bottom: b };
        FillRect(hdc, &rc, br);
        DeleteObject(br as _);
    }
}

/// marco de grosor `w` alrededor de un rectángulo
unsafe fn frame(hdc: HDC, l: i32, t: i32, r: i32, b: i32, w: i32, c: u32) {
    unsafe {
        fill(hdc, l - w, t - w, r + w, t, c);
        fill(hdc, l - w, b, r + w, b + w, c);
        fill(hdc, l - w, t, l, b, c);
        fill(hdc, r, t, r + w, b, c);
    }
}

/// mezcla el color con el negro (k de 0 a 10), para simular el halo sin transparencia
fn dim(c: u32, k: u32) -> u32 {
    let (r, g, b) = (c & 255, (c >> 8) & 255, (c >> 16) & 255);
    rgb(r * k / 10 + 1, g * k / 10 + 1, b * k / 10 + 1)
}

unsafe fn draw(hdc: HDC, r: &Value, w: i32, h: i32) {
    unsafe {
        let col = match r["color"].as_str().unwrap_or("") { "full" => rgb(63, 191, 95), "force" => rgb(240, 165, 49), "eco" => rgb(229, 83, 75), _ => rgb(78, 161, 255) };
        let pulse = (*TICK.lock().unwrap() / 3) % 4; // latido lento del halo
        let (sx, sy) = (w as f64 / 1920.0, h as f64 / 1080.0);
        let px = |x: i64| (x as f64 * sx).round() as i32;
        let py = |y: i64| (y as f64 * sy).round() as i32;
        let face = wide("Segoe UI");
        let font = |hh: i32, italic: bool| CreateFontW(-hh, 0, 0, 0, 800, italic as u32, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, face.as_ptr());
        SetBkMode(hdc, TRANSPARENT as _);
        let fnum = font(py(15), false);
        for q in r["rects"].as_array().cloned().unwrap_or_default() {
            let g = |i: usize| q[i].as_i64().unwrap_or(0);
            let (l, t, rr, b) = (px(g(0)), py(g(1)), px(g(2)), py(g(3)));
            frame(hdc, l - 6, t - 6, rr + 6, b + 6, 3, dim(col, 2 + pulse / 2));
            frame(hdc, l - 3, t - 3, rr + 3, b + 3, 3, dim(col, 5 + pulse / 2));
            frame(hdc, l, t, rr, b, 3, col);
            // número de orden de compra
            let (cx, cy, rad) = (l + px(15), b - py(15), py(11));
            let br = CreateSolidBrush(col);
            let pen = CreatePen(PS_SOLID, 1, col);
            let ob = SelectObject(hdc, br as _);
            let op = SelectObject(hdc, pen as _);
            Ellipse(hdc, cx - rad, cy - rad, cx + rad, cy + rad);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            DeleteObject(br as _);
            DeleteObject(pen as _);
            let n: Vec<u16> = g(4).to_string().encode_utf16().collect();
            let of = SelectObject(hdc, fnum as _);
            SetTextColor(hdc, rgb(10, 15, 23));
            let mut rc = RECT { left: cx - rad, top: cy - rad, right: cx + rad, bottom: cy + rad };
            DrawTextW(hdc, n.as_ptr(), n.len() as i32, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(hdc, of);
        }
        // tipo de compra junto al dinero, en la barra superior del menú
        if let Some(t) = r["tipo"].as_str() {
            let ft = font(py(19), true);
            let of = SelectObject(hdc, ft as _);
            let ws: Vec<u16> = t.encode_utf16().collect();
            let mut rc = RECT { left: px(380), top: py(186), right: px(380) + 1000, bottom: py(212) };
            DrawTextW(hdc, ws.as_ptr(), ws.len() as i32, &mut rc, DT_CALCRECT | DT_SINGLELINE);
            fill(hdc, px(372), py(186), rc.right + px(8), py(212), col);
            let mut rc2 = RECT { left: px(380), top: py(186), right: rc.right, bottom: py(212) };
            SetTextColor(hdc, rgb(10, 15, 23));
            DrawTextW(hdc, ws.as_ptr(), ws.len() as i32, &mut rc2, DT_VCENTER | DT_SINGLELINE);
            SelectObject(hdc, of);
            DeleteObject(ft as _);
        }
        // el porqué, en la zona vacía de abajo del menú
        if let Some(t) = r["porque"].as_str() {
            let fp = CreateFontW(-py(15), 0, 0, 0, 500, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32, CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, face.as_ptr());
            let of = SelectObject(hdc, fp as _);
            let ws: Vec<u16> = t.encode_utf16().collect();
            for (dx, c) in [(1, rgb(1, 1, 1)), (0, rgb(242, 244, 248))] {
                SetTextColor(hdc, c);
                let mut rc = RECT { left: px(272) + dx, top: py(940) + dx, right: px(1185) + dx, bottom: py(990) + dx };
                DrawTextW(hdc, ws.as_ptr(), ws.len() as i32, &mut rc, DT_WORDBREAK | DT_NOPREFIX);
            }
            SelectObject(hdc, of);
            DeleteObject(fp as _);
        }
        DeleteObject(fnum as _);
    }
}
