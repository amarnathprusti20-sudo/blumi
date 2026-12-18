//! A line of typing: Windows' own RichEdit, windowless (ITextServices), drawn
//! through Direct2D. It brings Windows' IME, undo, the clipboard and
//! right-to-left text, as the web page's <input> did.
//!
//! The `windows` crate gives RichEdit's host interfaces no IIDs, so they are
//! declared here with textserv.h's; a test checks them against msftedit.dll.

#![allow(non_snake_case)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use windows::{
    Win32::{
        Foundation::{COLORREF, E_NOTIMPL, HWND, LPARAM, LRESULT, POINT, RECT, RECTL, S_FALSE, S_OK, SIZE, WPARAM},
        Graphics::{
            Direct2D::ID2D1RenderTarget,
            Gdi::{ClientToScreen, GetDC, GetSysColor, HBITMAP, HDC, HPALETTE, HRGN, ReleaseDC, SYS_COLOR_INDEX, ScreenToClient},
        },
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::{
            Controls::RichEdit::{
                CFM_BOLD, CFM_COLOR, CFM_FACE, CFM_ITALIC, CFM_SIZE, CFM_WEIGHT, CHARFORMAT2W, CHARFORMATW, CHARRANGE, EM_EXGETSEL,
                EM_EXSETSEL, EM_SETLANGOPTIONS, ITextServices2, PARAFORMAT, PARAFORMAT2, PFA_LEFT, PFM_ALIGNMENT, TXTBACK_TRANSPARENT,
                TXTBACKSTYLE, TXTVIEW_ACTIVE,
            },
            Input::Ime::{HIMC, ImmGetContext, ImmReleaseContext},
            WindowsAndMessaging::{
                GetCaretBlinkTime, HCURSOR, KillTimer, SetTimer, WM_KILLFOCUS, WM_SETFOCUS,
            },
        },
    },
    core::{BOOL, BSTR, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, implement, interface},
};

// ---- textserv.h

const TXTBIT_RICHTEXT: u32 = 0x1;
const TXTBIT_MULTILINE: u32 = 0x2;
const TXTBIT_USEPASSWORD: u32 = 0x10;
const TXTBIT_HIDESELECTION: u32 = 0x20;
const TXTBIT_SAVESELECTION: u32 = 0x40;
const TXTBIT_AUTOWORDSEL: u32 = 0x80;
const TXTBIT_WORDWRAP: u32 = 0x400;
const TXTBIT_ALLOWBEEP: u32 = 0x800;
const TXTBIT_DISABLEDRAG: u32 = 0x1000;
const TXTBIT_VIEWINSETCHANGE: u32 = 0x2000;
const TXTBIT_BACKSTYLECHANGE: u32 = 0x4000;
const TXTBIT_MAXLENGTHCHANGE: u32 = 0x8000;
const TXTBIT_SCROLLBARCHANGE: u32 = 0x10000;
const TXTBIT_CHARFORMATCHANGE: u32 = 0x20000;
const TXTBIT_PARAFORMATCHANGE: u32 = 0x40000;
const TXTBIT_CLIENTRECTCHANGE: u32 = 0x100000;
const TXTBIT_D2DDWRITE: u32 = 0x1000000;
const ES_AUTOHSCROLL: u32 = 0x80;

/// The first of the window's timer ids that RichEdit's own timers get.
pub const TIMER_BASE: usize = 0x5200;

#[interface("13e670f4-1a5a-11cf-abeb-00aa00b65ea1")]
unsafe trait ITextHostX: IUnknown {
    fn TxGetDC(&self) -> HDC;
    fn TxReleaseDC(&self, hdc: HDC) -> i32;
    fn TxShowScrollBar(&self, bar: i32, show: BOOL) -> BOOL;
    fn TxEnableScrollBar(&self, flags: i32, arrows: i32) -> BOOL;
    fn TxSetScrollRange(&self, bar: i32, min: i32, max: i32, redraw: BOOL) -> BOOL;
    fn TxSetScrollPos(&self, bar: i32, pos: i32, redraw: BOOL) -> BOOL;
    fn TxInvalidateRect(&self, rc: *const RECT, mode: BOOL);
    fn TxViewChange(&self, update: BOOL);
    fn TxCreateCaret(&self, bmp: HBITMAP, w: i32, h: i32) -> BOOL;
    fn TxShowCaret(&self, show: BOOL) -> BOOL;
    fn TxSetCaretPos(&self, x: i32, y: i32) -> BOOL;
    fn TxSetTimer(&self, id: u32, ms: u32) -> BOOL;
    fn TxKillTimer(&self, id: u32);
    fn TxScrollWindowEx(&self, dx: i32, dy: i32, scroll: *const RECT, clip: *const RECT, rgn: HRGN, update: *mut RECT, flags: u32);
    fn TxSetCapture(&self, capture: BOOL);
    fn TxSetFocus(&self);
    fn TxSetCursor(&self, cursor: HCURSOR, text: BOOL);
    fn TxScreenToClient(&self, p: *mut POINT) -> BOOL;
    fn TxClientToScreen(&self, p: *mut POINT) -> BOOL;
    fn TxActivate(&self, old: *mut i32) -> HRESULT;
    fn TxDeactivate(&self, new: i32) -> HRESULT;
    fn TxGetClientRect(&self, rc: *mut RECT) -> HRESULT;
    fn TxGetViewInset(&self, rc: *mut RECT) -> HRESULT;
    fn TxGetCharFormat(&self, cf: *mut *const CHARFORMATW) -> HRESULT;
    fn TxGetParaFormat(&self, pf: *mut *const PARAFORMAT) -> HRESULT;
    fn TxGetSysColor(&self, index: i32) -> COLORREF;
    fn TxGetBackStyle(&self, style: *mut TXTBACKSTYLE) -> HRESULT;
    fn TxGetMaxLength(&self, len: *mut u32) -> HRESULT;
    fn TxGetScrollBars(&self, bars: *mut u32) -> HRESULT;
    fn TxGetPasswordChar(&self, ch: *mut u16) -> HRESULT;
    fn TxGetAcceleratorPos(&self, cp: *mut i32) -> HRESULT;
    fn TxGetExtent(&self, extent: *mut SIZE) -> HRESULT;
    fn OnTxCharFormatChange(&self, cf: *const CHARFORMATW) -> HRESULT;
    fn OnTxParaFormatChange(&self, pf: *const PARAFORMAT) -> HRESULT;
    fn TxGetPropertyBits(&self, mask: u32, bits: *mut u32) -> HRESULT;
    fn TxNotify(&self, notify: u32, data: *mut core::ffi::c_void) -> HRESULT;
    fn TxImmGetContext(&self) -> HIMC;
    fn TxImmReleaseContext(&self, himc: HIMC);
    fn TxGetSelectionBarWidth(&self, w: *mut i32) -> HRESULT;
}

#[interface("13e670f5-1a5a-11cf-abeb-00aa00b65ea1")]
unsafe trait ITextHost2X: ITextHostX {
    fn TxIsDoubleClickPending(&self) -> BOOL;
    fn TxGetWindow(&self, hwnd: *mut HWND) -> HRESULT;
    fn TxSetForegroundWindow(&self) -> HRESULT;
    fn TxGetPalette(&self) -> HPALETTE;
    fn TxGetEastAsianFlags(&self, flags: *mut i32) -> HRESULT;
    fn TxSetCursor2(&self, cursor: HCURSOR, text: BOOL) -> HCURSOR;
    fn TxFreeTextServicesNotification(&self);
    fn TxGetEditStyle(&self, item: u32, data: *mut u32) -> HRESULT;
    fn TxGetWindowStyles(&self, style: *mut u32, exstyle: *mut u32) -> HRESULT;
    fn TxShowDropCaret(&self, show: BOOL, hdc: HDC, rc: *const RECT) -> HRESULT;
    fn TxDestroyCaret(&self) -> HRESULT;
    fn TxGetHorzExtent(&self, w: *mut i32) -> HRESULT;
}

/// How the text looks: the family, its size in device pixels, weight and
/// colours (RGB), with the selection's.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub family: String,
    pub px: f32,
    pub weight: u16,
    pub ink: [u8; 3],
    pub sel: [u8; 3],
    /// What it is drawn on.
    pub ground: [u8; 3],
}

/// What the host shares with its Edit.
struct State {
    hwnd: HWND,
    rect: Cell<RECT>,
    cf: RefCell<Box<CHARFORMAT2W>>,
    pf: Box<PARAFORMAT2>,
    sel: Cell<[u8; 3]>,
    ink: Cell<[u8; 3]>,
    ground: Cell<[u8; 3]>,
    focused: Cell<bool>,
    dirty: Cell<bool>,
    caret: Cell<Option<RECT>>,
    caret_size: Cell<(i32, i32)>,
    caret_shown: Cell<bool>,
    /// TXTBIT_MULTILINE | TXTBIT_WORDWRAP, TXTBIT_USEPASSWORD, as set_mode chose.
    mode: Cell<u32>,
}

#[implement(ITextHost2X)]
struct Host {
    st: Rc<State>,
}

fn rgb(c: [u8; 3]) -> COLORREF {
    COLORREF(c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16)
}

impl ITextHostX_Impl for Host_Impl {
    unsafe fn TxGetDC(&self) -> HDC {
        unsafe { GetDC(Some(self.st.hwnd)) }
    }
    unsafe fn TxReleaseDC(&self, hdc: HDC) -> i32 {
        unsafe { ReleaseDC(Some(self.st.hwnd), hdc) }
    }
    unsafe fn TxShowScrollBar(&self, _: i32, _: BOOL) -> BOOL {
        BOOL(0)
    }
    unsafe fn TxEnableScrollBar(&self, _: i32, _: i32) -> BOOL {
        BOOL(0)
    }
    unsafe fn TxSetScrollRange(&self, _: i32, _: i32, _: i32, _: BOOL) -> BOOL {
        BOOL(1)
    }
    unsafe fn TxSetScrollPos(&self, _: i32, _: i32, _: BOOL) -> BOOL {
        BOOL(1)
    }
    unsafe fn TxInvalidateRect(&self, _: *const RECT, _: BOOL) {
        self.st.dirty.set(true);
    }
    unsafe fn TxViewChange(&self, _: BOOL) {
        self.st.dirty.set(true);
    }
    unsafe fn TxCreateCaret(&self, _: HBITMAP, w: i32, h: i32) -> BOOL {
        self.st.caret_size.set((w.max(1), h));
        BOOL(1)
    }
    unsafe fn TxShowCaret(&self, show: BOOL) -> BOOL {
        self.st.caret_shown.set(show.as_bool());
        self.st.dirty.set(true);
        BOOL(1)
    }
    unsafe fn TxSetCaretPos(&self, x: i32, y: i32) -> BOOL {
        let (w, h) = self.st.caret_size.get();
        self.st.caret.set(Some(RECT { left: x, top: y, right: x + w, bottom: y + h }));
        self.st.dirty.set(true);
        BOOL(1)
    }
    unsafe fn TxSetTimer(&self, id: u32, ms: u32) -> BOOL {
        unsafe { BOOL((SetTimer(Some(self.st.hwnd), TIMER_BASE + id as usize, ms, None) != 0) as i32) }
    }
    unsafe fn TxKillTimer(&self, id: u32) {
        unsafe {
            let _ = KillTimer(Some(self.st.hwnd), TIMER_BASE + id as usize);
        }
    }
    unsafe fn TxScrollWindowEx(&self, _: i32, _: i32, _: *const RECT, _: *const RECT, _: HRGN, _: *mut RECT, _: u32) {
        self.st.dirty.set(true);
    }
    // The window already holds the mouse while a button is down.
    unsafe fn TxSetCapture(&self, _: BOOL) {}
    unsafe fn TxSetFocus(&self) {}
    // blumi gives the I-beam over a field itself.
    unsafe fn TxSetCursor(&self, _: HCURSOR, _: BOOL) {}
    unsafe fn TxScreenToClient(&self, p: *mut POINT) -> BOOL {
        unsafe { ScreenToClient(self.st.hwnd, p) }
    }
    unsafe fn TxClientToScreen(&self, p: *mut POINT) -> BOOL {
        unsafe { ClientToScreen(self.st.hwnd, p) }
    }
    unsafe fn TxActivate(&self, _: *mut i32) -> HRESULT {
        S_OK
    }
    unsafe fn TxDeactivate(&self, _: i32) -> HRESULT {
        S_OK
    }
    unsafe fn TxGetClientRect(&self, rc: *mut RECT) -> HRESULT {
        unsafe { *rc = self.st.rect.get() };
        S_OK
    }
    unsafe fn TxGetViewInset(&self, rc: *mut RECT) -> HRESULT {
        unsafe { *rc = RECT::default() };
        S_OK
    }
    unsafe fn TxGetCharFormat(&self, cf: *mut *const CHARFORMATW) -> HRESULT {
        unsafe { *cf = &self.st.cf.borrow().Base as *const CHARFORMATW };
        S_OK
    }
    unsafe fn TxGetParaFormat(&self, pf: *mut *const PARAFORMAT) -> HRESULT {
        unsafe { *pf = &*self.st.pf as *const PARAFORMAT2 as *const PARAFORMAT };
        S_OK
    }
    unsafe fn TxGetSysColor(&self, index: i32) -> COLORREF {
        // The page's ::selection: blumi's own colour, the text as it was.
        const WINDOW: i32 = 5;
        const WINDOWTEXT: i32 = 8;
        const HIGHLIGHT: i32 = 13;
        const HIGHLIGHTTEXT: i32 = 14;
        match index {
            HIGHLIGHT => rgb(self.st.sel.get()),
            HIGHLIGHTTEXT | WINDOWTEXT => rgb(self.st.ink.get()),
            WINDOW => rgb(self.st.ground.get()),
            i => unsafe { COLORREF(GetSysColor(SYS_COLOR_INDEX(i))) },
        }
    }
    unsafe fn TxGetBackStyle(&self, style: *mut TXTBACKSTYLE) -> HRESULT {
        unsafe { *style = TXTBACK_TRANSPARENT };
        S_OK
    }
    unsafe fn TxGetMaxLength(&self, len: *mut u32) -> HRESULT {
        unsafe { *len = 1 << 20 };
        S_OK
    }
    unsafe fn TxGetScrollBars(&self, bars: *mut u32) -> HRESULT {
        unsafe { *bars = ES_AUTOHSCROLL };
        S_OK
    }
    unsafe fn TxGetPasswordChar(&self, ch: *mut u16) -> HRESULT {
        if self.st.mode.get() & TXTBIT_USEPASSWORD == 0 {
            return S_FALSE;
        }
        unsafe { *ch = 0x2022 };
        S_OK
    }
    unsafe fn TxGetAcceleratorPos(&self, cp: *mut i32) -> HRESULT {
        unsafe { *cp = -1 };
        S_OK
    }
    unsafe fn TxGetExtent(&self, _: *mut SIZE) -> HRESULT {
        E_NOTIMPL
    }
    unsafe fn OnTxCharFormatChange(&self, _: *const CHARFORMATW) -> HRESULT {
        S_OK
    }
    unsafe fn OnTxParaFormatChange(&self, _: *const PARAFORMAT) -> HRESULT {
        S_OK
    }
    unsafe fn TxGetPropertyBits(&self, mask: u32, bits: *mut u32) -> HRESULT {
        // Plain text on one line, drawn with DirectWrite; the selection hides
        // when the field isn't focused, as an <input>'s does.
        let on = TXTBIT_D2DDWRITE | TXTBIT_HIDESELECTION | TXTBIT_AUTOWORDSEL | TXTBIT_DISABLEDRAG | TXTBIT_SAVESELECTION | self.st.mode.get();
        unsafe { *bits = on & mask };
        S_OK
    }
    unsafe fn TxNotify(&self, _: u32, _: *mut core::ffi::c_void) -> HRESULT {
        S_OK
    }
    unsafe fn TxImmGetContext(&self) -> HIMC {
        unsafe { ImmGetContext(self.st.hwnd) }
    }
    unsafe fn TxImmReleaseContext(&self, himc: HIMC) {
        unsafe {
            let _ = ImmReleaseContext(self.st.hwnd, himc);
        }
    }
    unsafe fn TxGetSelectionBarWidth(&self, w: *mut i32) -> HRESULT {
        unsafe { *w = 0 };
        S_OK
    }
}

impl ITextHost2X_Impl for Host_Impl {
    unsafe fn TxIsDoubleClickPending(&self) -> BOOL {
        BOOL(0)
    }
    unsafe fn TxGetWindow(&self, hwnd: *mut HWND) -> HRESULT {
        unsafe { *hwnd = self.st.hwnd };
        S_OK
    }
    unsafe fn TxSetForegroundWindow(&self) -> HRESULT {
        S_OK
    }
    unsafe fn TxGetPalette(&self) -> HPALETTE {
        HPALETTE::default()
    }
    unsafe fn TxGetEastAsianFlags(&self, flags: *mut i32) -> HRESULT {
        unsafe { *flags = 0 };
        S_OK
    }
    unsafe fn TxSetCursor2(&self, _: HCURSOR, _: BOOL) -> HCURSOR {
        HCURSOR::default()
    }
    unsafe fn TxFreeTextServicesNotification(&self) {}
    unsafe fn TxGetEditStyle(&self, _: u32, data: *mut u32) -> HRESULT {
        unsafe { *data = 0 };
        S_OK
    }
    unsafe fn TxGetWindowStyles(&self, style: *mut u32, exstyle: *mut u32) -> HRESULT {
        unsafe {
            *style = 0;
            *exstyle = 0;
        }
        S_OK
    }
    unsafe fn TxShowDropCaret(&self, _: BOOL, _: HDC, _: *const RECT) -> HRESULT {
        S_OK
    }
    unsafe fn TxDestroyCaret(&self) -> HRESULT {
        self.st.caret.set(None);
        self.st.caret_shown.set(false);
        S_OK
    }
    unsafe fn TxGetHorzExtent(&self, w: *mut i32) -> HRESULT {
        unsafe { *w = 0 };
        S_OK
    }
}

type CreateTextServices = unsafe extern "system" fn(outer: *mut core::ffi::c_void, host: *mut core::ffi::c_void, out: *mut *mut core::ffi::c_void) -> HRESULT;

/// msftedit.dll's CreateTextServices and its IID_ITextServices2.
fn library() -> Option<(CreateTextServices, GUID)> {
    thread_local! {
        static LIB: Option<(CreateTextServices, GUID)> = unsafe {
            (|| {
                let m = LoadLibraryW(windows::core::w!("msftedit.dll")).ok()?;
                let create = GetProcAddress(m, windows::core::s!("CreateTextServices"))?;
                let iid = GetProcAddress(m, windows::core::s!("IID_ITextServices2"))?;
                Some((std::mem::transmute::<_, CreateTextServices>(create), *(iid as *const GUID)))
            })()
        };
    }
    LIB.with(|l| *l)
}

fn char_format(look: &Look) -> CHARFORMAT2W {
    let mut cf = CHARFORMAT2W::default();
    cf.Base.cbSize = size_of::<CHARFORMAT2W>() as u32;
    cf.Base.dwMask = CFM_FACE | CFM_SIZE | CFM_COLOR | CFM_WEIGHT | CFM_BOLD | CFM_ITALIC;
    // Twips are 1/1440 inch; RichEdit draws at 96 to the inch here.
    cf.Base.yHeight = (look.px * 15.0).round() as i32;
    cf.Base.crTextColor = rgb(look.ink);
    let name: Vec<u16> = look.family.encode_utf16().take(31).collect();
    cf.Base.szFaceName[..name.len()].copy_from_slice(&name);
    cf.wWeight = look.weight;
    cf
}

/// One field's text.
pub struct Edit {
    svc: ITextServices2,
    _host: ITextHost2X,
    st: Rc<State>,
    look: RefCell<Look>,
}

impl Edit {
    pub fn new(hwnd: HWND, look: Look) -> Option<Self> {
        let (create, iid) = library()?;
        let mut pf = Box::new(PARAFORMAT2::default());
        pf.Base.cbSize = size_of::<PARAFORMAT2>() as u32;
        pf.Base.dwMask = PFM_ALIGNMENT;
        pf.Base.wAlignment = PFA_LEFT;
        let st = Rc::new(State {
            hwnd,
            rect: Cell::new(RECT::default()),
            cf: RefCell::new(Box::new(char_format(&look))),
            pf,
            sel: Cell::new(look.sel),
            ink: Cell::new(look.ink),
            ground: Cell::new(look.ground),
            focused: Cell::new(false),
            dirty: Cell::new(true),
            caret: Cell::new(None),
            caret_size: Cell::new((1, 0)),
            caret_shown: Cell::new(false),
            mode: Cell::new(0),
        });
        let host: ITextHost2X = Host { st: st.clone() }.into();
        unsafe {
            let mut unk = std::ptr::null_mut();
            create(std::ptr::null_mut(), host.as_raw(), &mut unk).ok().ok()?;
            let unk = IUnknown::from_raw(unk);
            let mut svc = std::ptr::null_mut();
            unk.query(&iid, &mut svc).ok().ok()?;
            let svc = ITextServices2::from_raw(svc);
            // No font of its own choosing for a script blumi's font lacks
            // beyond Windows' usual fallback; no keyboard switching.
            let mut r = LRESULT(0);
            let _ = svc.TxSendMessage(EM_SETLANGOPTIONS, WPARAM(0), LPARAM(0x2 /* IMF_AUTOFONT */), &mut r);
            let mut rc = RECT::default();
            let _ = svc.OnTxInPlaceActivate(&mut rc);
            Some(Self { svc, _host: host, st, look: RefCell::new(look) })
        }
    }

    /// Change how it looks (the theme or the scale changed).
    pub fn set_look(&self, look: &Look) {
        if *look == *self.look.borrow() {
            return;
        }
        *self.look.borrow_mut() = look.clone();
        *self.st.cf.borrow_mut() = Box::new(char_format(look));
        self.st.sel.set(look.sel);
        self.st.ink.set(look.ink);
        self.st.ground.set(look.ground);
        unsafe {
            let _ = self.svc.OnTxPropertyBitsChange(TXTBIT_CHARFORMATCHANGE, TXTBIT_CHARFORMATCHANGE);
        }
        self.st.dirty.set(true);
    }

    /// Several lines that wrap (a <textarea>), and dots for what is typed
    /// (<input type=password>).
    pub fn set_mode(&self, lines: bool, password: bool) {
        let mode = if lines { TXTBIT_MULTILINE | TXTBIT_WORDWRAP } else { 0 } | if password { TXTBIT_USEPASSWORD } else { 0 };
        if mode == self.st.mode.get() {
            return;
        }
        self.st.mode.set(mode);
        unsafe {
            let mask = TXTBIT_MULTILINE | TXTBIT_WORDWRAP | TXTBIT_USEPASSWORD;
            let _ = self.svc.OnTxPropertyBitsChange(mask, mode);
        }
        self.st.dirty.set(true);
    }

    /// Several lines (set_mode's `lines`).
    pub fn lines(&self) -> bool {
        self.st.mode.get() & TXTBIT_MULTILINE != 0
    }

    pub fn look(&self) -> Look {
        self.look.borrow().clone()
    }

    /// Hand RichEdit a window message (keys, IME, the mouse, its timers).
    /// None when it didn't take it.
    pub fn send(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let mut r = LRESULT(0);
        let hr = unsafe { (self.svc.vtable().base__.TxSendMessage)(self.svc.as_raw(), msg, w, l, &mut r) };
        (hr == S_OK).then_some(r)
    }

    /// The text as UTF-16, as the page's strings were.
    pub fn text16(&self) -> Vec<u16> {
        let mut b = BSTR::new();
        unsafe {
            let _ = self.svc.TxGetText(&mut b);
        }
        (*b).to_vec()
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.text16())
    }

    /// New text, the caret at its end.
    pub fn set_text(&self, s: &str) {
        let w: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = self.svc.TxSetText(PCWSTR(w.as_ptr()));
        }
        let n = w.len() as i32 - 1;
        self.select(n, n);
        self.st.dirty.set(true);
    }

    /// The selection, start and end in UTF-16 units.
    pub fn selection(&self) -> (i32, i32) {
        let mut cr = CHARRANGE::default();
        self.send(EM_EXGETSEL, WPARAM(0), LPARAM(&mut cr as *mut _ as isize));
        (cr.cpMin, cr.cpMax)
    }

    pub fn select(&self, a: i32, b: i32) {
        let mut cr = CHARRANGE { cpMin: a, cpMax: b };
        self.send(EM_EXSETSEL, WPARAM(0), LPARAM(&mut cr as *mut _ as isize));
        self.st.dirty.set(true);
    }

    pub fn focus(&self, on: bool) {
        if self.st.focused.replace(on) == on {
            return;
        }
        self.send(if on { WM_SETFOCUS } else { WM_KILLFOCUS }, WPARAM(0), LPARAM(0));
        self.st.dirty.set(true);
    }

    pub fn focused(&self) -> bool {
        self.st.focused.get()
    }

    /// Where it is, in the window's device pixels.
    pub fn place(&self, r: RECT) {
        if self.st.rect.get() == r {
            return;
        }
        self.st.rect.set(r);
        unsafe {
            let _ = self.svc.OnTxPropertyBitsChange(TXTBIT_CLIENTRECTCHANGE, TXTBIT_CLIENTRECTCHANGE);
        }
        self.st.dirty.set(true);
    }

    pub fn rect(&self) -> RECT {
        self.st.rect.get()
    }

    /// Draw the text (in device pixels, no transform), and the caret when
    /// `caret_on` (blumi blinks it).
    pub fn draw(&self, rt: &ID2D1RenderTarget, caret_on: bool) -> Option<RECT> {
        let r = self.st.rect.get();
        let mut bounds = RECTL { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        unsafe {
            let _ = self.svc.TxDrawD2D(rt, &mut bounds, std::ptr::null_mut(), TXTVIEW_ACTIVE.0);
        }
        self.st.dirty.set(false);
        let c = self.st.caret.get()?;
        (caret_on && self.st.focused.get() && self.st.caret_shown.get()).then_some(c)
    }

    /// Whether RichEdit asked to be drawn again since the last draw.
    pub fn dirty(&self) -> bool {
        self.st.dirty.get()
    }

    /// The caret's height once RichEdit has made one: one line's height.
    pub fn caret_height(&self) -> i32 {
        self.st.caret_size.get().1
    }
}

impl Drop for Edit {
    fn drop(&mut self) {
        unsafe {
            let _ = self.svc.OnTxInPlaceDeactivate();
        }
    }
}

/// How long the caret stays on, and off.
pub fn blink_ms() -> u32 {
    let b = unsafe { GetCaretBlinkTime() };
    if b == 0 || b == u32::MAX { 530 } else { b }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_iids_are_richedits() {
        unsafe {
            let m = LoadLibraryW(windows::core::w!("msftedit.dll")).unwrap();
            for (name, ours) in [(windows::core::s!("IID_ITextHost"), ITextHostX::IID), (windows::core::s!("IID_ITextHost2"), ITextHost2X::IID)] {
                let p = GetProcAddress(m, name).expect("exported");
                assert_eq!(*(p as *const GUID), ours);
            }
        }
        assert!(library().is_some());
    }

    #[test]
    fn types_selects_and_deletes() {
        use windows::Win32::UI::WindowsAndMessaging::{GetDesktopWindow, WM_CHAR, WM_KEYDOWN};
        let look = Look { family: "Segoe UI".into(), px: 13.0, weight: 400, ink: [0, 0, 0], sel: [200, 220, 255], ground: [255, 255, 255] };
        let e = Edit::new(unsafe { GetDesktopWindow() }, look).expect("RichEdit");
        e.place(RECT { left: 0, top: 0, right: 300, bottom: 20 });
        e.focus(true);
        e.set_text("blumi\u{1F600}");
        assert_eq!(e.text(), "blumi\u{1F600}");
        assert_eq!(e.selection(), (7, 7)); // UTF-16, as the page counted
        for c in "x\u{05D0}".encode_utf16() {
            e.send(WM_CHAR, WPARAM(c as usize), LPARAM(0));
        }
        assert_eq!(e.text(), "blumi\u{1F600}x\u{05D0}");
        e.select(0, 5);
        e.send(WM_KEYDOWN, WPARAM(0x2E /* Delete */), LPARAM(0));
        assert_eq!(e.text(), "\u{1F600}x\u{05D0}");
        // One line: a pasted line break doesn't make two.
        e.set_text("a\r\nb");
        assert!(!e.text().contains('\n'), "{:?}", e.text());
        // A line of 13px Segoe UI: its ascent and descent, 17px.
        assert_eq!(e.caret_height(), 17);
    }
}
