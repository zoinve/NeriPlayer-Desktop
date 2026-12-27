//! Win32 platform adapter. The UI thread owns both the HWND and its WGPU surface.
use anyhow::{Context, Result};
use gpui::{DevicePixels, GpuSpecs, PlatformAtlas, Scene, Size, WindowBackgroundAppearance};
use gpui_renderer_wgpu::{GpuContext, WgpuRenderer, WgpuSurfaceConfig};
use raw_window_handle::*;
use std::{num::NonZeroIsize, sync::Arc};
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::GetClientRect,
};

pub(crate) const WINDOWING_REQUIRES_D3D11: &str = "Windows windowing requires graphics support";

#[derive(Debug, Clone)]
struct NativeWindow(NonZeroIsize);
impl HasDisplayHandle for NativeWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}
impl HasWindowHandle for NativeWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // Only the GPUI window's renderer uses this handle, on the creating thread.
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(self.0).into()) })
    }
}

#[derive(Clone, Default)]
pub(crate) struct GraphicsSession(GpuContext);
impl GraphicsSession {
    pub(crate) fn same_session(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
    pub(crate) fn new(_: bool) -> Result<Self> {
        Ok(Self::default())
    }
    pub(crate) fn uses_direct_composition(&self) -> bool {
        false
    }
    pub(crate) fn device_monitor(&self, _: impl Fn(&Self) + Send + 'static) -> fn() -> Result<()> {
        // WGPU loss is checked on the owning thread in draw, not the vsync thread.
        || Ok(())
    }
    pub(crate) fn recover_renderer(&self, renderer: &mut GraphicsRenderer) -> Result<()> {
        renderer.gpu.recover(&renderer.window)
    }
    pub(crate) fn create_renderer(
        &self,
        hwnd: HWND,
        _: &crate::direct_write::FontRenderingParams,
    ) -> Result<GraphicsRenderer> {
        let window = NativeWindow(NonZeroIsize::new(hwnd.0 as isize).context("null HWND")?);
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect)? };
        let config = WgpuSurfaceConfig {
            size: Size {
                width: DevicePixels(rect.right.max(1)),
                height: DevicePixels(rect.bottom.max(1)),
            },
            transparent: false,
            preferred_present_mode: None,
        };
        let gpu = WgpuRenderer::new(self.0.clone(), &window, config, None)?;
        Ok(GraphicsRenderer {
            gpu,
            window,
            drawable: true,
        })
    }
}
pub(crate) struct GraphicsRenderer {
    gpu: WgpuRenderer,
    window: NativeWindow,
    drawable: bool,
}
impl GraphicsRenderer {
    pub(crate) fn resize(&mut self, size: Size<DevicePixels>) {
        self.drawable = size.width.0 > 0 && size.height.0 > 0;
        if self.drawable {
            self.gpu.update_drawable_size(size);
        }
    }
    pub(crate) fn mark_drawable(&mut self) {
        self.drawable = true;
    }
    pub(crate) fn draw(&mut self, scene: &Scene, _: WindowBackgroundAppearance) -> Result<()> {
        if self.drawable {
            if self.gpu.device_lost() {
                self.gpu.recover(&self.window)?;
            }
            self.gpu.draw(scene);
        }
        Ok(())
    }
    pub(crate) fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.gpu.sprite_atlas().clone()
    }
    pub(crate) fn gpu_specs(&self) -> Result<GpuSpecs> {
        self.gpu.gpu_specs().context("WGPU adapter unavailable")
    }
}
impl Drop for GraphicsRenderer {
    fn drop(&mut self) {
        self.gpu.destroy();
    }
}
