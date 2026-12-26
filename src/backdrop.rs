// idioma: Rust 2021, arquivo: src/backdrop.rs, runtime: Windows 10 1803+ / Windows 11,
// alvo: eframe 0.36 + AcrylicBackdrop.dll (o acrílico escuro do VoidZap)
//
// Material da janela: a mesma AcrylicBackdrop.dll 1.1.0 usada no VoidZap aplica
// a política de acento ACCENT_ENABLE_ACRYLICBLURBEHIND (tint #1C1C1E, alpha
// 0x60), que continua borrando o desktop com a janela sem foco, zera o backdrop
// de sistema, estende a moldura, arredonda os cantos e tira a borda no Windows
// 11. Sem a DLL, a mesma receita é aplicada por chamadas diretas a user32/dwmapi.
// A UI só deixa o acrílico aparecer quando `active()` confirma o material: o
// clear do frame fica com alpha 0 e o tema desenha as superfícies translúcidas.

use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// O sistema aceitou o material neste frame?
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Se a janela deve nascer transparente. A transparência não pode ser ligada
/// depois da criação: quem decide é esta função, antes da primeira janela.
pub fn transparent_window() -> bool {
    platform::may_show_through()
}

/// HWND real da viewport no Windows, para a bandeja chamar ShowWindow.
pub fn hwnd_of(frame: &eframe::Frame) -> Option<isize> {
    platform::hwnd_of(frame)
}

/// Aplica o acrílico pelo handle nativo que o eframe entrega no frame. Devolve
/// se o material ficou ativo; grava em `ACTIVE` para o clear/UI.
pub fn apply_frame(frame: &eframe::Frame, wanted: bool) -> bool {
    let accepted = platform::apply_frame(frame, wanted);
    ACTIVE.store(accepted, Ordering::Relaxed);
    accepted
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Mutex, OnceLock};

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    type Hwnd = isize;
    type Bool = i32;

    const TINT_DARK: u32 = 0x601E_1C1C;

    // ---- ABI da AcrylicBackdrop.dll 1.1.0 (C, cdecl) ----

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct AcrylicOptions {
        size: u32,
        material: u32,
        tint: u32,
        flags: u32,
    }

    type FnOptionsInit = unsafe extern "C" fn(*mut AcrylicOptions, Bool);
    type FnApply = unsafe extern "C" fn(Hwnd, *const AcrylicOptions) -> Bool;
    type FnInstallAuto = unsafe extern "C" fn(Hwnd) -> Bool;
    type FnClear = unsafe extern "C" fn(Hwnd) -> Bool;

    struct Api {
        options_init: FnOptionsInit,
        apply: FnApply,
        install_auto: FnInstallAuto,
        clear: FnClear,
    }

    // SAFETY: os ponteiros de função da DLL valem pelo processo inteiro e a
    // própria DLL serializa o estado numa seção crítica.
    unsafe impl Send for Api {}
    unsafe impl Sync for Api {}

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const i8) -> *mut c_void;
        fn GetModuleHandleW(name: *const u16) -> isize;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsWindow(hwnd: Hwnd) -> Bool;
        fn IsIconic(hwnd: Hwnd) -> Bool;
        fn IsZoomed(hwnd: Hwnd) -> Bool;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: Hwnd,
            attribute: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
        fn DwmExtendFrameIntoClientArea(hwnd: Hwnd, margins: *const Margins) -> i32;
        fn DwmEnableBlurBehindWindow(hwnd: Hwnd, data: *const DwmBlurBehind) -> i32;
        fn DwmFlush() -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> *mut c_void;
        fn DeleteObject(object: *mut c_void) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn symbol(module: *mut c_void, name: &[u8]) -> Option<*const c_void> {
        let raw = unsafe { GetProcAddress(module, name.as_ptr() as *const i8) };
        if raw.is_null() {
            None
        } else {
            Some(raw as *const c_void)
        }
    }

    fn load_api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            let mut module = std::ptr::null_mut();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    let dll = dir.join("AcrylicBackdrop.dll");
                    let name: Vec<u16> = dll
                        .as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect();
                    module = LoadLibraryW(name.as_ptr());
                }
            }
            if module.is_null() {
                let name = wide("AcrylicBackdrop.dll");
                module = LoadLibraryW(name.as_ptr());
            }
            if module.is_null() {
                return None;
            }
            let options_init: FnOptionsInit =
                std::mem::transmute(symbol(module, b"acrylic_options_init\0")?);
            let apply: FnApply = std::mem::transmute(symbol(module, b"acrylic_apply\0")?);
            let install_auto: FnInstallAuto =
                std::mem::transmute(symbol(module, b"acrylic_install_auto\0")?);
            let clear: FnClear = std::mem::transmute(symbol(module, b"acrylic_clear\0")?);
            Some(Api {
                options_init,
                apply,
                install_auto,
                clear,
            })
        })
        .as_ref()
    }

    // ---- receita interna (fallback quando a DLL não está presente) ----

    #[repr(C)]
    struct AccentPolicy {
        state: i32,
        flags: i32,
        gradient: u32,
        animation: i32,
    }

    #[repr(C)]
    struct WcaData {
        attrib: i32,
        data: *mut c_void,
        size: usize,
    }

    #[repr(C)]
    struct Margins {
        left: i32,
        right: i32,
        top: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct DwmBlurBehind {
        flags: u32,
        enable: i32,
        rgn: *mut c_void,
        transition: i32,
    }

    type FnSetComposition = unsafe extern "system" fn(Hwnd, *mut WcaData) -> Bool;

    fn set_accent(hwnd: Hwnd, state: i32, gradient: u32, flags: i32) -> bool {
        static PROC: OnceLock<Option<FnSetComposition>> = OnceLock::new();
        let proc = *PROC.get_or_init(|| {
            let user32 = unsafe { GetModuleHandleW(wide("user32.dll").as_ptr()) } as *mut c_void;
            if user32.is_null() {
                return None;
            }
            let raw = symbol(user32, b"SetWindowCompositionAttribute\0")?;
            Some(unsafe { std::mem::transmute::<*const c_void, FnSetComposition>(raw) })
        });
        let Some(proc) = proc else { return false };
        let mut policy = AccentPolicy {
            state,
            flags,
            gradient,
            animation: 0,
        };
        let mut data = WcaData {
            attrib: 0x13,
            data: (&raw mut policy).cast(),
            size: std::mem::size_of::<AccentPolicy>(),
        };
        unsafe { proc(hwnd, &mut data) != 0 }
    }

    fn dwm_set<T: Copy>(hwnd: Hwnd, attribute: u32, value: T) -> bool {
        // SAFETY: `value` é um atributo escalar do tamanho que o DWM espera.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&raw const value).cast(),
                std::mem::size_of::<T>() as u32,
            ) == 0
        }
    }

    fn fallback_apply(hwnd: Hwnd, wanted: bool) -> bool {
        let _ = dwm_set(hwnd, 20, 1i32); // DWMWA_USE_IMMERSIVE_DARK_MODE
        let _ = dwm_set(hwnd, 3, 1i32); // DWMWA_TRANSITIONS_FORCEDISABLED
        let _ = dwm_set(hwnd, 33, 2i32); // DWMWA_WINDOW_CORNER_PREFERENCE = ROUND
        let _ = dwm_set(hwnd, 34, 0xFFFF_FFFEu32); // DWMWA_BORDER_COLOR = NONE
        if wanted {
            let _ = dwm_set(hwnd, 38, 1i32); // DWMWA_SYSTEMBACKDROP_TYPE = NONE
            let rgn = unsafe { CreateRectRgn(0, 0, -1, -1) };
            let bb = DwmBlurBehind {
                flags: 1 | if rgn.is_null() { 0 } else { 2 },
                enable: 1,
                rgn,
                transition: 0,
            };
            unsafe {
                let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
                if !rgn.is_null() {
                    DeleteObject(rgn);
                }
            }
            let margins = Margins {
                left: -1,
                right: -1,
                top: -1,
                bottom: -1,
            };
            unsafe {
                let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            }
            if set_accent(hwnd, 4, TINT_DARK, 0) {
                return true;
            }
            dwm_set(hwnd, 38, 3i32)
        } else {
            let _ = dwm_set(hwnd, 38, 1i32);
            let zero = Margins {
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
            };
            unsafe {
                let _ = DwmExtendFrameIntoClientArea(hwnd, &zero);
            }
            let _ = set_accent(hwnd, 0, TINT_DARK, 2);
            let bb = DwmBlurBehind {
                flags: 1,
                enable: 0,
                rgn: std::ptr::null_mut(),
                transition: 0,
            };
            unsafe {
                let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
            }
            false
        }
    }

    #[derive(Clone, Copy)]
    struct Applied {
        hwnd: Hwnd,
        accepted: bool,
        zoomed: bool,
    }

    static APPLIED: Mutex<Option<Applied>> = Mutex::new(None);
    static AUTO: Mutex<Option<Hwnd>> = Mutex::new(None);

    pub fn may_show_through() -> bool {
        true
    }

    pub fn hwnd_of(frame: &eframe::Frame) -> Option<Hwnd> {
        let handle = frame.window_handle().ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        Some(handle.hwnd.get() as Hwnd)
    }

    pub fn apply_frame(frame: &eframe::Frame, wanted: bool) -> bool {
        match hwnd_of(frame) {
            Some(hwnd) => apply_hwnd(hwnd, wanted),
            None => false,
        }
    }

    fn apply_hwnd(hwnd: Hwnd, wanted: bool) -> bool {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return false;
        }
        let mut applied = APPLIED.lock().unwrap_or_else(|p| p.into_inner());
        // Minimizar e restaurar faz o DWM descartar a política de acento; ao
        // voltar, esquecemos o cache para reaplicar no primeiro frame.
        if unsafe { IsIconic(hwnd) } != 0 {
            *applied = None;
            return wanted;
        }
        // Maximizar/restaurar recria o frame do DWM e pode descartar a política
        // de acento; a mudança de estado invalida o cache e reaplica.
        let zoomed = unsafe { IsZoomed(hwnd) } != 0;
        if let Some(prev) = *applied {
            if prev.hwnd == hwnd && prev.zoomed == zoomed {
                return prev.accepted;
            }
        }
        let accepted = if wanted {
            let via_dll = match load_api() {
                Some(api) => {
                    let ok = unsafe {
                        let mut options = AcrylicOptions::default();
                        (api.options_init)(&mut options, 1);
                        // Acrílico accent com EXTEND_TITLEBAR: o DWM estende o
                        // material pela caption nativa do Windows (título e
                        // botões de sistema) e compõe o cliente translúcido.
                        (api.apply)(hwnd, &options) != 0
                    };
                    if ok {
                        let mut auto = AUTO.lock().unwrap_or_else(|p| p.into_inner());
                        if *auto != Some(hwnd) && unsafe { (api.install_auto)(hwnd) != 0 } {
                            *auto = Some(hwnd);
                        }
                    }
                    ok
                }
                None => false,
            };
            if via_dll {
                true
            } else {
                fallback_apply(hwnd, true)
            }
        } else {
            let cleared = match load_api() {
                Some(api) => unsafe { (api.clear)(hwnd) != 0 },
                None => false,
            };
            if !cleared {
                fallback_apply(hwnd, false);
            }
            false
        };
        *applied = Some(Applied {
            hwnd,
            accepted,
            zoomed,
        });
        if accepted && wanted {
            // Compõe o acrílico antes de o primeiro quadro mostrar a janela:
            // sem isso o DWM entrega um quadro preto antes do blur entrar.
            unsafe {
                DwmFlush();
            }
        }
        accepted
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn may_show_through() -> bool {
        false
    }

    pub fn hwnd_of(_frame: &eframe::Frame) -> Option<isize> {
        None
    }

    pub fn apply_frame(_frame: &eframe::Frame, _wanted: bool) -> bool {
        false
    }
}
