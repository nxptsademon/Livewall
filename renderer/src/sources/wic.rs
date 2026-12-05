//! Windows Imaging Component helpers used by decoder worker threads.

use std::path::Path;

use windows::core::{Interface, GUID};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Variant::{VT_BOOL, VT_I2, VT_I4, VT_UI1, VT_UI2, VT_UI4};

use crate::util::{describe, WideString};

/// Initialises COM (MTA) for the lifetime of a worker thread.
pub struct ComApartment(bool);

impl ComApartment {
    pub fn enter() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() })
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

pub fn factory() -> Result<IWICImagingFactory, String> {
    unsafe {
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("WIC unavailable: {}", describe(&e)))
    }
}

pub fn open(factory: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapDecoder, String> {
    let wide = WideString::from_path(path);
    unsafe {
        factory
            .CreateDecoderFromFilename(
                wide.as_pcwstr(),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| format!("cannot decode {}: {}", path.display(), describe(&e)))
    }
}

/// Converts any WIC source to 32bpp premultiplied BGRA.
pub fn to_pbgra(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> Result<IWICBitmapSource, String> {
    unsafe {
        let converter = factory.CreateFormatConverter().map_err(|e| describe(&e))?;
        converter
            .Initialize(
                source,
                &GUID_WICPixelFormat32bppPBGRA as *const GUID,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )
            .map_err(|e| format!("unsupported pixel format: {}", describe(&e)))?;
        converter.cast().map_err(|e| describe(&e))
    }
}

pub fn size(source: &IWICBitmapSource) -> Result<(u32, u32), String> {
    let (mut w, mut h) = (0u32, 0u32);
    unsafe { source.GetSize(&mut w, &mut h).map_err(|e| describe(&e))? };
    Ok((w, h))
}

pub fn copy_pixels(source: &IWICBitmapSource) -> Result<(u32, u32, Vec<u8>), String> {
    let (w, h) = size(source)?;
    let stride = w as usize * 4;
    let mut pixels = vec![0u8; stride * h as usize];
    unsafe {
        source
            .CopyPixels(std::ptr::null(), stride as u32, &mut pixels)
            .map_err(|e| format!("decoding failed: {}", describe(&e)))?;
    }
    Ok((w, h, pixels))
}

/// Reads an integer metadata value such as `/grctlext/Delay`.
pub fn read_u32(reader: &IWICMetadataQueryReader, name: &str) -> Option<u32> {
    let wide = WideString::new(name);
    unsafe {
        let mut value = PROPVARIANT::default();
        reader
            .GetMetadataByName(wide.as_pcwstr(), &mut value)
            .ok()?;
        let inner = &value.Anonymous.Anonymous;
        let result = match inner.vt {
            VT_UI1 => Some(inner.Anonymous.bVal as u32),
            VT_UI2 => Some(inner.Anonymous.uiVal as u32),
            VT_UI4 => Some(inner.Anonymous.ulVal),
            VT_I2 => Some(inner.Anonymous.iVal.max(0) as u32),
            VT_I4 => Some(inner.Anonymous.lVal.max(0) as u32),
            VT_BOOL => Some(u32::from(inner.Anonymous.boolVal.as_bool())),
            _ => None,
        };
        let _ = PropVariantClear(&mut value);
        result
    }
}
