//! Album art decode via Windows Imaging Component (built into
//! Windows, no image crate): bytes -> scaled 32bpp BGRA -> HBITMAP.
//! Caller owns the bitmap and must DeleteObject it when replaced.

use windows::core::Interface;
use windows::Win32::Graphics::Gdi::{CreateBitmap, HBITMAP};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// Decode image bytes (JPEG/PNG/WebP as WIC supports) scaled to
/// size x size. None on any failure — caller shows a plain gray box.
pub fn decode_to_hbitmap(bytes: &[u8], size: u32) -> Option<HBITMAP> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, size, size, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None::<&windows::Win32::Graphics::Imaging::IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let source: IWICBitmapSource = converter.cast().ok()?;
        let stride = size * 4;
        let mut pixels = vec![0u8; (stride * size) as usize];
        source
            .CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        // Alpha is irrelevant for album covers; force opaque so GDI
        // blits do not depend on the source alpha channel.
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 0xff;
        }
        let bmp = CreateBitmap(
            size as i32,
            size as i32,
            1,
            32,
            Some(pixels.as_ptr() as *const core::ffi::c_void),
        );
        if bmp.is_invalid() {
            None
        } else {
            Some(bmp)
        }
    }
}
