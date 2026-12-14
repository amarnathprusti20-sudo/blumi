//! The Direct2D surface blumi draws its own interface on: one DirectComposition
//! surface the size of the window, in the layer above the pages. Drawn again
//! whole when something changes; rebuilt if the graphics device is lost (a
//! driver update, a GPU reset, waking from sleep).

use windows::{
    Win32::{
        Foundation::{HMODULE, POINT, RECT},
        Graphics::{
            Direct2D::{
                Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT},
                D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
            },
            Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device},
            DirectComposition::{IDCompositionSurface, IDCompositionSurfaceFactory, IDCompositionVisual2},
            Dxgi::{
                Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM},
                IDXGIDevice,
            },
        },
    },
    core::{Interface, Result},
};

use crate::engine::{Compositor, Layer};

/// The devices: made again together when the old ones are lost.
struct Devices {
    d2d: ID2D1Device,
    ctx: ID2D1DeviceContext,
    surfaces: IDCompositionSurfaceFactory,
}

pub struct Gfx {
    factory: ID2D1Factory1,
    dev: Devices,
    visual: IDCompositionVisual2,
    surface: Option<IDCompositionSurface>,
    size: (u32, u32),
}

fn d3d(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    unsafe {
        D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
    }
    device.ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))
}

fn devices(factory: &ID2D1Factory1, comp: &Compositor) -> Result<Devices> {
    // The graphics card, or Windows' software renderer if it can't be had.
    let d3d = d3d(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| d3d(D3D_DRIVER_TYPE_WARP))?;
    let dxgi: IDXGIDevice = d3d.cast()?;
    unsafe {
        let d2d = factory.CreateDevice(&dxgi)?;
        let ctx = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let surfaces = comp.surface_factory(&d2d)?;
        Ok(Devices { d2d, ctx, surfaces })
    }
}

/// Whether an error means the device is gone and everything must be made again.
fn lost(e: &windows::core::Error) -> bool {
    use windows::Win32::{Foundation::D2DERR_RECREATE_TARGET, Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET}};
    [D2DERR_RECREATE_TARGET, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET].contains(&e.code())
}

impl Gfx {
    /// The surface, in a visual of its own at the top of `layer`.
    pub fn new(comp: &Compositor, layer: &Layer) -> Result<Self> {
        let options = D2D1_FACTORY_OPTIONS::default();
        let factory: ID2D1Factory1 = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&options))? };
        let dev = devices(&factory, comp)?;
        let visual = comp.child(layer)?;
        Ok(Self { factory, dev, visual, surface: None, size: (0, 0) })
    }

    pub fn factory(&self) -> &ID2D1Factory1 {
        &self.factory
    }

    /// The device context, for making brushes and bitmaps that last.
    pub fn context(&self) -> &ID2D1DeviceContext {
        &self.dev.ctx
    }

    /// Draw the whole surface at `w` by `h` physical pixels with `paint`
    /// (handed the context, already cleared to transparent). The surface is
    /// made again for a new size, and everything for a lost device.
    pub fn draw(&mut self, comp: &Compositor, w: u32, h: u32, mut paint: impl FnMut(&ID2D1DeviceContext)) -> Result<()> {
        if w == 0 || h == 0 {
            return Ok(());
        }
        for attempt in 0..2 {
            match self.try_draw(comp, w, h, &mut paint) {
                Err(e) if attempt == 0 && lost(&e) => {
                    dlog!("graphics device lost ({e}); making it again");
                    self.dev = devices(&self.factory, comp)?;
                    self.surface = None;
                }
                r => return r,
            }
        }
        Ok(())
    }

    fn try_draw(&mut self, comp: &Compositor, w: u32, h: u32, paint: &mut impl FnMut(&ID2D1DeviceContext)) -> Result<()> {
        unsafe {
            if self.surface.is_none() || self.size != (w, h) {
                let s = self.dev.surfaces.CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
                self.visual.SetContent(&s)?;
                self.surface = Some(s);
                self.size = (w, h);
            }
            let surface = self.surface.as_ref().unwrap();
            let mut offset = POINT::default();
            let all = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            let ctx: ID2D1DeviceContext = surface.BeginDraw(Some(&all), &mut offset)?;
            // The surface may hand out a spot inside a larger atlas: draw there.
            ctx.SetTransform(&windows_numerics::Matrix3x2::translation(offset.x as f32, offset.y as f32));
            ctx.SetDpi(96.0, 96.0);
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            ctx.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            paint(&ctx);
            let done = surface.EndDraw();
            comp.commit();
            done
        }
    }

    /// The pixel format bitmaps for this surface use.
    pub fn pixel_format() -> D2D1_PIXEL_FORMAT {
        D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }
    }

    /// Whether the device behind this surface is the one `d2d` was made on.
    pub fn same_device(&self, d2d: &ID2D1Device) -> bool {
        self.dev.d2d == *d2d
    }
}
