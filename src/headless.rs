//! Windows with nobody looking: user32, gdi32, opengl32, the common
//! controls and the shell as World Editor asks them, with no window, no
//! picture and no sound of the host's. Windows, their procedures and
//! messages are kept as wc3-run keeps them (`win::window`); what only
//! draws does nothing. The rest is wc3-run's.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use wc3_run::cpu::Call;
use wc3_run::mem;
use wc3_run::win::window::{self, Class, Msg, Send_, Window};
use wc3_run::win::{self, Imp, cstr, put_cstr, stdcall, thread};

/// The screen World Editor is told of.
const SCREEN: (i32, i32) = (1280, 1024);
const E_FAIL: u64 = 0x8000_4005;

type Idle = Box<dyn FnMut(&mut Call) -> bool + Send>;
static IDLE: Mutex<Option<Idle>> = Mutex::new(None);

/// What to do when the editor has nothing left to do: called from its
/// own message loop till it gives true.
pub fn on_idle(f: impl FnMut(&mut Call) -> bool + Send + 'static) {
    *IDLE.lock().unwrap() = Some(Box::new(f));
}

fn idle(c: &mut Call) {
    let f = IDLE.lock().unwrap().take();
    if let Some(mut f) = f {
        if !f(c) {
            *IDLE.lock().unwrap() = Some(f);
        }
    }
}

pub fn get(dll: &str, name: &str) -> Imp {
    match dll {
        "user32" => user32(name),
        "gdi32" => gdi32(name),
        "opengl32" => opengl32(name),
        "comctl32" => comctl32(name),
        "ole32" => match name {
            "CoInitialize" => nothing(1, 0),
            "CoUninitialize" => nothing(0, 0),
            // No such class: REGDB_E_CLASSNOTREG.
            "CoCreateInstance" => nothing(5, 0x8004_0154),
            _ => None,
        },
        "shell32" => match name {
            "DragAcceptFiles" => nothing(2, 0),
            "DragQueryFileA" => nothing(4, 0),
            "FindExecutableA" => nothing(3, 31),
            "ShellExecuteA" => nothing(6, 31),
            "SHGetPathFromIDListA" => nothing(2, 0),
            "SHBrowseForFolderA" => nothing(1, 0),
            "SHGetMalloc" => nothing(1, E_FAIL),
            _ => None,
        },
        "comdlg32" => nothing(1, 0),
        "wininet" => nothing(4, 0),
        "advapi32" => match name {
            "GetUserNameA" => stdcall(2, |c| {
                let n = put_cstr(c.arg(0), 16, "wc3-we");
                unsafe { mem::write_u32(c.arg(1), n + 1) };
                1
            }),
            _ => None,
        },
        "msvcr80" => match name {
            // type_info: its vtable, a pointer, then the name.
            "?raw_name@type_info@@QBEPBDXZ" => stdcall(0, |c| c.ecx as u64 + 8),
            _ => None,
        },
        "imm32" => match name {
            "ImmGetConversionStatus" => nothing(3, 0),
            "ImmGetCandidateListA" | "ImmGetCompositionStringA" | "ImmNotifyIME" => nothing(4, 0),
            "ImmGetOpenStatus" => nothing(1, 0),
            _ => None,
        },
        "kernel32" => match name {
            "GetLogicalDriveStringsA" => stdcall(2, |c| {
                unsafe { mem::write(c.arg(1), b"C:\\\0\0") };
                4
            }),
            "OpenMutexA" => nothing(3, 0),
            // Memory shared by name: there's no other program, its handle is
            // where it is.
            "CreateFileMappingA" => stdcall(6, |c| if c.arg(0) == u32::MAX { mem::map(0, c.arg(4).max(0x1000), false).unwrap_or(0) as u64 } else { 0 }),
            "MapViewOfFile" => stdcall(5, |c| c.arg(0) as u64),
            "UnmapViewOfFile" => nothing(1, 1),
            "VirtualLock" | "VirtualUnlock" => nothing(2, 1),
            "SetFileTime" => nothing(4, 1),
            "CompareFileTime" => stdcall(2, |c| {
                let t = |p: u32| unsafe { mem::read_u32(p) as u64 | (mem::read_u32(p + 4) as u64) << 32 };
                t(c.arg(0)).cmp(&t(c.arg(1))) as i32 as u32 as u64
            }),
            "GetTimeFormatA" | "GetDateFormatA" => stdcall(6, |c| if c.arg(5) == 0 { 1 } else { put_cstr(c.arg(4), c.arg(5), "").max(1) as u64 }),
            "CreateProcessA" => nothing(10, 0),
            _ => None,
        },
        _ => None,
    }
}

/// `n` arguments taken, nothing done, `r` given.
fn nothing(n: u16, r: u64) -> Imp {
    stdcall(n, move |_| r)
}

fn put(at: u32, v: &[i32]) {
    for (i, x) in v.iter().enumerate() {
        unsafe { mem::write_u32(at + 4 * i as u32, *x as u32) };
    }
}

/// A window's properties, its enabled state, menus' items and whatever else
/// is given a handle here: none of them reach a host's.
fn props() -> std::sync::MutexGuard<'static, HashMap<(u32, String), u32>> {
    static P: OnceLock<Mutex<HashMap<(u32, String), u32>>> = OnceLock::new();
    P.get_or_init(Default::default).lock().unwrap()
}

fn handle() -> u64 {
    static N: AtomicU32 = AtomicU32::new(0x20_0000);
    N.fetch_add(4, Ordering::Relaxed) as u64
}

fn prop_name(p: u32) -> String {
    if p < 0x1_0000 { format!("#{p}") } else { cstr(p) }
}

/// Where a window's client area is on the screen.
fn origin(h: u32) -> (i32, i32) {
    let (mut h, mut x, mut y) = (h, 0, 0);
    while let Some(w) = window::window(h) {
        x += w.rect.0;
        y += w.rect.1;
        h = if w.style & 0x4000_0000 != 0 { w.parent } else { 0 };
    }
    (x, y)
}

fn resized(c: &mut Call, h: u32) {
    if let Some(w) = window::window(h) {
        let (l, t, r, b) = w.rect;
        c.send(h, 0x03, 0, (t as u32) << 16 | l as u32 & 0xFFFF);
        c.send(h, 0x05, 0, ((b - t) as u32) << 16 | (r - l) as u32 & 0xFFFF);
    }
}

fn destroy(c: &mut Call, h: u32) -> bool {
    if window::window(h).is_none() {
        return false;
    }
    c.send(h, 0x02, 0, 0);
    for child in window::windows() {
        if window::window(child).is_some_and(|w| w.parent == h) {
            destroy(c, child);
        }
    }
    c.send(h, 0x82, 0, 0);
    window::remove(h);
    true
}

/// `DefWindowProc` and every standard control's: what keeps text.
fn default(c: &mut Call, h: u32, msg: u32, w: u32, l: u32) -> u64 {
    match msg {
        0x81 => 1, // WM_NCCREATE
        0x0C => window::change(h, |x| x.title = cstr(l)) as u64,
        0x0D => put_cstr(l, w, &window::window(h).map(|x| x.title).unwrap_or_default()) as u64,
        0x0E => window::window(h).map(|x| x.title.len()).unwrap_or(0) as u64,
        0x10 => destroy(c, h) as u64,
        _ => 0,
    }
}

/// The procedure of the classes the system has (`BUTTON`, `EDIT` ...).
fn control(c: &mut Call) -> u32 {
    static PROC: OnceLock<u32> = OnceLock::new();
    *PROC.get_or_init(|| {
        let f = Arc::new(|c: &mut Call| {
            let (h, msg, w, l) = (c.arg(0), c.arg(1), c.arg(2), c.arg(3));
            crate::controls::message(h, msg, w, l).unwrap_or_else(|| default(c, h, msg, w, l))
        });
        c.cpu.thunk(16, f).expect("a thunk")
    })
}

fn create(c: &mut Call) -> u64 {
    let a = c.args();
    let name = window::class_name(a[1]);
    let system = Class { name: name.clone(), proc_: 0, style: 0, instance: 0, extra: 0, cursor: 0 };
    let mut class = window::class(&name).unwrap_or(system);
    if class.proc_ == 0 {
        log::debug!("CreateWindowEx: {name}, the system's");
        class.proc_ = control(c);
    }
    let d = |v: u32, def: i32| if v == 0x8000_0000 { def } else { v as i32 };
    let (x, y, w, h) = (d(a[4], 0), d(a[5], 0), d(a[6], SCREEN.0), d(a[7], SCREEN.1));
    let hwnd = window::add(Window {
        class: name.clone(),
        proc_: class.proc_,
        thread: thread::id(),
        parent: a[8],
        style: a[3] & !0x1000_0000,
        ex_style: a[0],
        rect: (x, y, x + w, y + h),
        visible: false,
        user: 0,
        id: a[9],
        instance: a[10],
        extra: vec![0; class.extra.div_ceil(4) as usize],
        title: if a[2] < 0x1_0000 { String::new() } else { cstr(a[2]) },
    });
    log::debug!("CreateWindowEx({name}) {w}x{h} in {:#x}: {hwnd:#x}", a[8]);
    let cs = win::heap::alloc(48);
    put(cs, &[a[11] as i32, a[10] as i32, a[9] as i32, a[8] as i32, h, w, y, x, a[3] as i32, a[2] as i32, a[1] as i32, a[0] as i32]);
    if c.send(hwnd, 0x81, 0, cs) == 0 || c.send(hwnd, 0x01, 0, cs) as i32 == -1 {
        log::warn!("{name}: its procedure refused the window");
        window::remove(hwnd);
        win::heap::free(cs);
        return 0;
    }
    win::heap::free(cs);
    resized(c, hwnd);
    if a[3] & 0x1000_0000 != 0 {
        window::change(hwnd, |w| w.visible = true);
        c.send(hwnd, 0x18, 1, 0);
    }
    hwnd as u64
}

fn user32(name: &str) -> Imp {
    match name {
        "CreateWindowExA" => stdcall(12, create),
        "DestroyWindow" => stdcall(1, |c| destroy(c, c.arg(0)) as u64),
        "DefWindowProcA" => stdcall(4, |c| default(c, c.arg(0), c.arg(1), c.arg(2), c.arg(3))),
        "MessageBoxA" => {
            stdcall(4, |c| {
                eprintln!("World Editor: {}: {}", cstr(c.arg(2)), cstr(c.arg(1)));
                // Yes to a question, else OK.
                if matches!(c.arg(3) & 0xF, 3 | 4) { 6 } else { 1 }
            })
        }
        "PeekMessageA" => {
            stdcall(5, |c| match window::next(c.arg(1), c.arg(2), c.arg(3), c.arg(4) & 1 != 0, false) {
                Some(m) => {
                    window::write_msg(c.arg(0), &m);
                    1
                }
                None => {
                    idle(c);
                    0
                }
            })
        }
        "GetMessageA" => {
            stdcall(4, |c| {
                let m = window::next(c.arg(1), c.arg(2), c.arg(3), true, false).unwrap_or_else(|| {
                    idle(c);
                    window::next(c.arg(1), c.arg(2), c.arg(3), true, true).unwrap_or_default()
                });
                window::write_msg(c.arg(0), &m);
                (m.msg != 0x12) as u64
            })
        }
        "DispatchMessageA" => {
            stdcall(1, |c| {
                let Msg { hwnd, msg, wparam, lparam } = window::read_msg(c.arg(0));
                if msg == 0x113 && lparam != 0 {
                    return c.cpu.call(lparam, &[hwnd, msg, wparam, 0]) as u64;
                }
                c.send(hwnd, msg, wparam, lparam) as u64
            })
        }
        "ShowWindow" => {
            stdcall(2, |c| {
                let (h, show) = (c.arg(0), c.arg(1) != 0);
                let was = window::window(h).is_some_and(|w| w.visible);
                window::change(h, |w| w.visible = show);
                if was != show {
                    c.send(h, 0x18, show as u32, 0);
                }
                was as u64
            })
        }
        "SetWindowTextA" => stdcall(2, |c| c.send(c.arg(0), 0x0C, 0, c.arg(1)) as u64),
        "GetWindowTextLengthA" => stdcall(1, |c| window::window(c.arg(0)).map(|w| w.title.len()).unwrap_or(0) as u64),
        "GetSystemMetrics" => {
            stdcall(1, |c| match c.arg(0) {
                0 | 16 | 78 => SCREEN.0 as u64,
                1 | 17 | 79 => SCREEN.1 as u64,
                2 | 3 => 16,
                _ => 0,
            })
        }
        "GetWindowInfo" => {
            stdcall(2, |c| {
                let Some(w) = window::window(c.arg(0)) else { return 0 };
                let (l, t, r, b) = w.rect;
                put(c.arg(1) + 4, &[l, t, r, b, l, t, r, b, w.style as i32, w.ex_style as i32, 0, 0, 0, 0]);
                1
            })
        }
        "SetWindowPlacement" => {
            stdcall(2, |c| {
                let r = |i: u32| unsafe { mem::read_u32(c.arg(1) + 28 + 4 * i) as i32 };
                let to = (r(0), r(1), r(2), r(3));
                window::change(c.arg(0), |w| w.rect = to);
                resized(c, c.arg(0));
                1
            })
        }
        "MapWindowPoints" => {
            stdcall(4, |c| {
                let (f, t) = (origin(c.arg(0)), origin(c.arg(1)));
                for i in 0..c.arg(3) {
                    let p = c.arg(2) + 8 * i;
                    let (x, y) = unsafe { (mem::read_u32(p) as i32, mem::read_u32(p + 4) as i32) };
                    put(p, &[x + f.0 - t.0, y + f.1 - t.1]);
                }
                0
            })
        }
        "GetCursorPos" => {
            stdcall(1, |c| {
                put(c.arg(0), &[0, 0]);
                1
            })
        }
        "SetParent" => {
            stdcall(2, |c| {
                let (mut was, to) = (0, c.arg(1));
                window::change(c.arg(0), |w| was = std::mem::replace(&mut w.parent, to));
                was as u64
            })
        }
        "SetPropA" => stdcall(3, |c| {
            props().insert((c.arg(0), prop_name(c.arg(1))), c.arg(2));
            1
        }),
        "GetPropA" => stdcall(2, |c| props().get(&(c.arg(0), prop_name(c.arg(1)))).copied().unwrap_or(0) as u64),
        "RemovePropA" => stdcall(2, |c| props().remove(&(c.arg(0), prop_name(c.arg(1)))).unwrap_or(0) as u64),
        // GCL_WNDPROC; the rest none.
        "GetClassLongA" => stdcall(2, |c| {
            if c.arg(1) as i32 != -24 {
                return 0;
            }
            let class = window::window(c.arg(0)).and_then(|w| window::class(&w.class));
            class.map(|k| k.proc_).filter(|p| *p != 0).unwrap_or_else(|| control(c)) as u64
        }),
        "SetClassLongA" => nothing(3, 0),
        "GetKeyState" | "GetSysColor" => nothing(1, 0),
        "GetSysColorBrush" => nothing(1, 0x4200),
        "SetScrollInfo" => nothing(4, 0),
        "GetScrollInfo" => nothing(3, 0),
        "SetScrollPos" => nothing(4, 0),
        "MessageBeep" | "DrawMenuBar" => nothing(1, 1),
        "SetCursorPos" => nothing(2, 1),
        "ChangeDisplaySettingsExA" => nothing(5, 0),
        "CreateDialogIndirectParamA" => nothing(5, 0),
        "TranslateAcceleratorA" => nothing(3, 0),
        "IsDialogMessageA" => nothing(2, 0),
        "DrawFocusRect" => nothing(2, 1),
        "DrawTextA" => stdcall(5, |c| {
            // DT_CALCRECT: the text's box.
            if c.arg(4) & 0x400 != 0 {
                let l = unsafe { (mem::read_u32(c.arg(3)) as i32, mem::read_u32(c.arg(3) + 4) as i32) };
                let n = if c.arg(2) as i32 >= 0 { c.arg(2) as i32 } else { cstr(c.arg(1)).len() as i32 };
                put(c.arg(3) + 8, &[l.0 + 7 * n, l.1 + 14]);
            }
            14
        }),
        "CreateAcceleratorTableA" => stdcall(2, |_| handle()),
        "CreatePopupMenu" | "CreateMenu" => stdcall(0, |_| handle()),
        "DestroyAcceleratorTable" | "DestroyMenu" => nothing(1, 1),
        "GetMenu" | "GetMenuItemCount" => nothing(1, 0),
        "SetMenu" => nothing(2, 1),
        "DeleteMenu" => nothing(3, 1),
        "InsertMenuItemA" | "SetMenuItemInfoA" => nothing(4, 1),
        "GetMenuItemInfoA" => nothing(4, 0),
        "TrackPopupMenu" => nothing(7, 0),
        "WindowFromPoint" => nothing(2, 0),
        _ => None,
    }
}

fn gdi32(name: &str) -> Imp {
    match name {
        "GetDeviceCaps" => stdcall(2, |c| match c.arg(1) {
            8 => SCREEN.0 as u64,
            10 => SCREEN.1 as u64,
            12 => 32,
            14 => 1,
            88 | 90 => 96,
            116 => 60,
            _ => 0,
        }),
        _ => None,
    }
}

/// OpenGL with no picture: names given out, what's asked told, the rest
/// taken and dropped.
fn opengl32(name: &str) -> Imp {
    match name {
        "wglCreateContext" => stdcall(1, |_| handle()),
        "wglMakeCurrent" | "wglSwapLayerBuffers" => nothing(2, 1),
        "wglDeleteContext" => nothing(1, 1),
        "wglGetProcAddress" => nothing(1, 0),
        "glGetString" => {
            stdcall(1, |_| {
                static S: OnceLock<u32> = OnceLock::new();
                *S.get_or_init(|| win::new_cstr("1.1")) as u64
            })
        }
        "glGetIntegerv" => {
            stdcall(2, |c| {
                // GL_MAX_TEXTURE_SIZE
                unsafe { mem::write_u32(c.arg(1), if c.arg(0) == 0x0D33 { 2048 } else { 1 }) };
                0
            })
        }
        "glGenTextures" => {
            stdcall(2, |c| {
                for i in 0..c.arg(0) {
                    unsafe { mem::write_u32(c.arg(1) + 4 * i, (handle() >> 2) as u32) };
                }
                0
            })
        }
        "glFinish" => nothing(0, 0),
        "glClear" | "glDepthFunc" | "glDepthMask" | "glDisable" | "glDisableClientState" | "glDrawBuffer" | "glEnable" | "glEnableClientState" | "glMatrixMode"
        | "glReadBuffer" | "glLoadMatrixf" | "glNormal3fv" => nothing(1, 0),
        "glAlphaFunc" | "glBindTexture" | "glBlendFunc" | "glColorMaterial" | "glFogi" | "glPixelStorei" | "glDeleteTextures" | "glFogfv" | "glFogf" | "glLightModelfv"
        | "glPolygonOffset" => nothing(2, 0),
        "glNormalPointer" | "glLightf" | "glLightfv" | "glMaterialfv" | "glTexEnvi" | "glTexGeni" | "glTexParameteri" => nothing(3, 0),
        "glClearColor" | "glColorPointer" | "glTexCoordPointer" | "glVertexPointer" | "glDrawElements" | "glDepthRange" | "glScissor" | "glViewport" => nothing(4, 0),
        "glReadPixels" => nothing(7, 0),
        "glTexImage2D" | "glTexSubImage2D" => nothing(9, 0),
        _ => None,
    }
}

fn comctl32(name: &str) -> Imp {
    match name {
        "InitCommonControlsEx" | "_TrackMouseEvent" => nothing(1, 1),
        "ImageList_Create" => stdcall(5, |_| handle()),
        "ImageList_Add" => {
            static N: AtomicU32 = AtomicU32::new(0);
            stdcall(3, |_| N.fetch_add(1, Ordering::Relaxed) as u64)
        }
        "ImageList_Destroy" => nothing(1, 1),
        "ImageList_GetImageCount" => nothing(1, 0),
        "ImageList_Replace" | "ImageList_BeginDrag" => nothing(4, 1),
        "ImageList_DragEnter" => nothing(3, 1),
        "ImageList_DragLeave" | "ImageList_DragShowNolock" => nothing(1, 1),
        "ImageList_DragMove" => nothing(2, 1),
        "ImageList_EndDrag" => nothing(0, 0),
        _ => None,
    }
}
