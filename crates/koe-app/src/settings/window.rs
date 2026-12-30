use super::{native, Settings};
use crate::Proxy;
use anyhow::Result;
#[cfg(target_os = "linux")]
use native::gtk4::{self as gtk, prelude::*};
use std::{path::Path, rc::Rc};
use winit::event_loop::ActiveEventLoop;
#[cfg(not(target_os = "linux"))]
use winit::{
    dpi::LogicalSize,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

pub const TITLE: &str = "Koe · Голосовой ввод";
#[cfg(not(target_os = "linux"))]
pub type Frame = Window;
#[cfg(target_os = "linux")]
pub type Frame = gtk::Window;

#[cfg(windows)]
pub struct Ole;
#[cfg(windows)]
impl Ole {
    pub fn new() -> Result<Self> {
        let hr = unsafe { windows_sys::Win32::System::Ole::OleInitialize(std::ptr::null()) };
        anyhow::ensure!(hr >= 0, "OleInitialize: {hr:#x}");
        Ok(Self)
    }
}
#[cfg(windows)]
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::System::Ole::OleUninitialize() }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn mount(
    el: &ActiveEventLoop,
    options: native::AppOptions,
    _: Proxy,
    scale: f32,
) -> Result<(Frame, Rc<native::AppView>)> {
    let attrs = Window::default_attributes()
        .with_title(TITLE)
        .with_window_icon(Some(crate::brand::window_icon()))
        .with_inner_size(LogicalSize::new(540. * scale, 540. * scale))
        .with_min_inner_size(LogicalSize::new(500., 440.))
        .with_decorations(!cfg!(windows))
        .with_visible(false);
    #[cfg(windows)]
    let attrs = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attrs.with_taskbar_icon(Some(crate::brand::window_icon()))
    };
    let frame = el.create_window(attrs)?;
    let handle = frame.window_handle()?.as_raw();
    #[cfg(windows)]
    let view = {
        let RawWindowHandle::Win32(h) = handle else {
            anyhow::bail!("Win32 window")
        };
        let parent = native::windows::Win32::Foundation::HWND(h.hwnd.get() as _);
        let view = native::AppView::new(Some(parent), options)?;
        resize(&frame, &view);
        view
    };
    #[cfg(target_os = "macos")]
    let view = {
        let RawWindowHandle::AppKit(h) = handle else {
            anyhow::bail!("AppKit window")
        };
        let mtm = native::objc2::MainThreadMarker::new()
            .ok_or_else(|| anyhow::anyhow!("AppKit main thread"))?;
        let view = native::AppView::new(mtm, options);
        let parent = unsafe { h.ns_view.cast::<native::objc2_app_kit::NSView>().as_ref() };
        let child = view.view();
        child.setFrame(parent.bounds());
        parent.addSubview(&child);
        view
    };
    Ok((frame, view))
}
#[cfg(windows)]
fn resize(frame: &Window, view: &native::AppView) {
    let size = frame.inner_size();
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow(
            view.hwnd().0,
            0,
            0,
            size.width as _,
            size.height as _,
            1,
        );
    }
}
#[cfg(target_os = "linux")]
pub fn mount(
    _: &ActiveEventLoop,
    options: native::AppOptions,
    proxy: Proxy,
    scale: f32,
) -> Result<(Frame, Rc<native::AppView>)> {
    gtk::init()?;
    let view = native::AppView::new(options);
    let frame = gtk::Window::builder()
        .title(TITLE)
        .default_width((540. * scale) as i32)
        .default_height((540. * scale) as i32)
        .child(&view.widget())
        .build();
    frame.set_size_request(500, 440);
    frame.connect_close_request(move |_| {
        let _ = proxy.send_event(crate::Msg::Ui(super::Action::Close));
        gtk::glib::Propagation::Stop
    });
    Ok((frame, view))
}
#[cfg(target_os = "linux")]
pub fn pump() {
    let context = gtk::glib::MainContext::default();
    while context.pending() {
        context.iteration(false);
    }
}

impl Settings {
    #[cfg(not(target_os = "linux"))]
    pub fn resize(&self) {
        #[cfg(windows)]
        resize(&self.window, &self.view);
    }
    pub fn focus(&self) {
        #[cfg(target_os = "linux")]
        self.window.present();
        #[cfg(not(target_os = "linux"))]
        {
            self.window.set_visible(true);
            self.window.set_minimized(false);
            self.window.focus_window();
        }
    }
    #[cfg(not(windows))]
    pub fn screenshot(&self, _: &Path) -> Result<()> {
        anyhow::bail!("Use the platform screenshot tool to capture Native Shell")
    }
    #[cfg(windows)]
    pub fn screenshot(&self, path: &Path) -> Result<()> {
        use windows_sys::Win32::{Graphics::Gdi::*, Storage::Xps::PrintWindow};
        let size = self.window.inner_size();
        let (w, h) = (size.width as i32, size.height as i32);
        let mut pix = tiny_skia::Pixmap::new(size.width, size.height)
            .ok_or_else(|| anyhow::anyhow!("empty window"))?;
        let hwnd = self.view.hwnd().0;
        unsafe {
            let dc = GetDC(hwnd);
            let mem = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, w, h);
            let prev = SelectObject(mem, bitmap);
            let ok = PrintWindow(hwnd, mem, 3);
            SelectObject(mem, prev);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as _;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let lines = GetDIBits(
                mem,
                bitmap,
                0,
                h as _,
                pix.data_mut().as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            DeleteObject(bitmap);
            DeleteDC(mem);
            ReleaseDC(hwnd, dc);
            anyhow::ensure!(ok != 0 && lines == h, "PrintWindow failed");
        }
        for p in pix.data_mut().chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        pix.save_png(path)?;
        Ok(())
    }
}
impl Drop for Settings {
    fn drop(&mut self) {
        self.view.stop();
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.view.hwnd().0);
        }
        #[cfg(target_os = "macos")]
        self.view.view().removeFromSuperview();
        #[cfg(target_os = "linux")]
        {
            self.window.destroy();
            pump();
        }
    }
}
