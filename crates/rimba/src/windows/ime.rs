//! Typing through an input method (Japanese, Chinese, Korean and others) in a panel: the text
//! being composed is drawn by the page, not in a window of the input method's, and its list of
//! candidates opens at the page's caret. The messages are turned into `Ev`s by the window
//! procedure in `xsurface.rs`; nothing here calls the panels.

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Input::Ime::{
    CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_EXCLUDE, CPS_CANCEL, GCS_COMPSTR, GCS_CURSORPOS,
    GCS_RESULTSTR, HIMC, IME_COMPOSITION_STRING, ISC_SHOWUICOMPOSITIONWINDOW,
    ImmGetCompositionStringW, ImmGetContext, ImmNotifyIME, ImmReleaseContext,
    ImmSetCandidateWindow, NI_COMPOSITIONSTR,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateCaret, DefWindowProcW, DestroyCaret, SetCaretPos,
};

use crate::surface::Ev;

/// Run `f` with the window's input context, if it has one.
fn with<R>(hwnd: HWND, f: impl FnOnce(HIMC) -> R) -> Option<R> {
    unsafe {
        let imc = ImmGetContext(hwnd);
        if imc.is_null() {
            return None;
        }
        let r = f(imc);
        ImmReleaseContext(hwnd, imc);
        Some(r)
    }
}

/// WM_IME_SETCONTEXT: the input method keeps its windows, except the one for the composition.
pub fn set_context(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let lp = lp & !(ISC_SHOWUICOMPOSITIONWINDOW as LPARAM);
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// WM_IME_STARTCOMPOSITION. Some input methods put their list at the system caret whatever they
/// are told, so there is one (never shown).
pub fn start(hwnd: HWND, spot: (i32, i32)) {
    unsafe { CreateCaret(hwnd, std::ptr::null_mut(), 1, 1) };
    place(hwnd, spot);
}

/// WM_IME_ENDCOMPOSITION.
pub fn end() {
    unsafe { DestroyCaret() };
}

/// The list of candidates opens at `spot` (window pixels: the end of the text, at its bottom).
pub fn place(hwnd: HWND, spot: (i32, i32)) {
    let (x, y) = spot;
    with(hwnd, |imc| unsafe {
        SetCaretPos(x, y);
        for style in [CFS_CANDIDATEPOS, CFS_EXCLUDE] {
            let form = CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: style,
                ptCurrentPos: POINT { x, y },
                // The line being typed, which the list must not cover.
                rcArea: RECT {
                    left: x,
                    top: y - 24,
                    right: x + 1,
                    bottom: y,
                },
            };
            ImmSetCandidateWindow(imc, &form);
        }
    });
}

/// The panel lost the keyboard: what was being composed is dropped.
pub fn cancel(hwnd: HWND) {
    with(hwnd, |imc| unsafe {
        ImmNotifyIME(imc, NI_COMPOSITIONSTR, CPS_CANCEL, 0)
    });
}

/// The text `what` of the composition, when this message carries it.
fn text(imc: HIMC, lp: LPARAM, what: IME_COMPOSITION_STRING) -> Option<String> {
    if lp & what as LPARAM == 0 {
        return None;
    }
    unsafe {
        let bytes = ImmGetCompositionStringW(imc, what, std::ptr::null_mut(), 0);
        if bytes < 0 {
            return None;
        }
        let mut units = vec![0u16; bytes as usize / 2];
        ImmGetCompositionStringW(imc, what, units.as_mut_ptr().cast(), bytes as u32);
        Some(String::from_utf16_lossy(&units))
    }
}

/// WM_IME_COMPOSITION: text that is final, text still being composed, or both.
pub fn composition(hwnd: HWND, lp: LPARAM) -> Vec<Ev> {
    let xid = hwnd as usize as u64;
    with(hwnd, |imc| {
        let mut out = Vec::new();
        if let Some(text) = text(imc, lp, GCS_RESULTSTR) {
            out.push(Ev::Key {
                xid,
                keycode: 0,
                state: 0,
                press: true,
                keysym: 0,
                text,
                commit: true,
            });
        }
        if let Some(t) = text(imc, lp, GCS_COMPSTR) {
            let caret =
                unsafe { ImmGetCompositionStringW(imc, GCS_CURSORPOS, std::ptr::null_mut(), 0) };
            out.push(Ev::Compose {
                xid,
                text: Some((t, caret.max(0) as u32)),
            });
        }
        out
    })
    .unwrap_or_default()
}
