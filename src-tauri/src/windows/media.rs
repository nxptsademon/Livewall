//! Media metadata and thumbnails through Media Foundation and WIC.

use std::path::Path;
use std::sync::OnceLock;

use livewall_core::{Error, MediaInfo, MediaInspector, Result};
use livewall_protocol::WallpaperKind;

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::{
    VT_BOOL, VT_I2, VT_I4, VT_I8, VT_UI1, VT_UI2, VT_UI4, VT_UI8,
};

use super::{describe, Wide};
use crate::thumbnails;

const FIRST_VIDEO_STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const MEDIA_SOURCE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;
const ALL_STREAMS: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;

fn mf_started() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    *STARTED.get_or_init(|| unsafe {
        MFStartup((MF_SDK_VERSION << 16) | MF_API_VERSION, MFSTARTUP_LITE).is_ok()
    })
}

/// COM apartment for the current (worker) thread.
struct Apartment(bool);

impl Apartment {
    fn enter() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() })
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn err(context: &str, e: windows::core::Error) -> Error {
    Error::Media(format!("{context}: {}", describe(&e)))
}

pub struct WindowsInspector;

impl MediaInspector for WindowsInspector {
    fn probe(&self, path: &Path, kind: WallpaperKind) -> Result<MediaInfo> {
        let _com = Apartment::enter();
        match kind {
            WallpaperKind::Video => probe_video(path),
            WallpaperKind::Image => probe_image(path),
            WallpaperKind::Gif => probe_gif(path),
            WallpaperKind::Web => Ok(probe_html(path)),
            WallpaperKind::Shader => Ok(MediaInfo {
                codec: Some("HLSL".into()),
                ..Default::default()
            }),
            WallpaperKind::Url => Ok(MediaInfo::default()),
        }
    }

    fn thumbnail(
        &self,
        path: &Path,
        kind: WallpaperKind,
        output: &Path,
        max_width: u32,
    ) -> Result<()> {
        let _com = Apartment::enter();
        match kind {
            WallpaperKind::Video => video_thumbnail(path, output, max_width),
            WallpaperKind::Image | WallpaperKind::Gif => {
                thumbnails::from_image(path, output, max_width)
            }
            other => Err(Error::Media(format!(
                "no thumbnail renderer for {} wallpapers",
                other.as_str()
            ))),
        }
    }
}

fn open_reader(path: &Path, video_processing: bool) -> Result<IMFSourceReader> {
    if !mf_started() {
        return Err(Error::Media(
            "Media Foundation is not available on this system".into(),
        ));
    }
    unsafe {
        let mut attributes: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attributes, 2).map_err(|e| err("attributes", e))?;
        let attributes = attributes.ok_or_else(|| Error::Media("no attributes".into()))?;
        if video_processing {
            attributes
                .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .map_err(|e| err("attributes", e))?;
        }
        let url = Wide::path(path);
        MFCreateSourceReaderFromURL(url.pcwstr(), &attributes).map_err(|e| {
            err(
                "the video cannot be opened (unsupported format or missing codec)",
                e,
            )
        })
    }
}

fn unpack(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, (value & 0xFFFF_FFFF) as u32)
}

fn duration_100ns(reader: &IMFSourceReader) -> Option<u64> {
    unsafe {
        let mut value = reader
            .GetPresentationAttribute(MEDIA_SOURCE, &MF_PD_DURATION)
            .ok()?;
        let result = read_propvariant(&value);
        let _ = PropVariantClear(&mut value);
        result
    }
}

fn probe_video(path: &Path) -> Result<MediaInfo> {
    let reader = open_reader(path, false)?;
    unsafe {
        let native = reader
            .GetNativeMediaType(FIRST_VIDEO_STREAM, 0)
            .map_err(|e| err("no video stream", e))?;
        let (width, height) = native
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map(unpack)
            .unwrap_or((0, 0));
        let fps = native
            .GetUINT64(&MF_MT_FRAME_RATE)
            .ok()
            .map(unpack)
            .and_then(|(num, den)| {
                (den > 0 && num > 0)
                    .then(|| ((num as f64 / den as f64) * 100.0).round() as f32 / 100.0)
            });
        let codec = native
            .GetGUID(&MF_MT_SUBTYPE)
            .ok()
            .map(|guid| codec_name(guid.data1));
        Ok(MediaInfo {
            width: (width > 0).then_some(width),
            height: (height > 0).then_some(height),
            fps,
            duration_ms: duration_100ns(&reader).map(|d| d / 10_000),
            codec,
            title: None,
        })
    }
}

/// Human-readable name for a Media Foundation video subtype FourCC.
fn codec_name(fourcc: u32) -> String {
    let bytes = fourcc.to_le_bytes();
    let text: String = bytes.iter().map(|&b| b as char).collect();
    match text.as_str() {
        "H264" | "h264" | "AVC1" | "avc1" => "H.264".into(),
        "HEVC" | "H265" | "hvc1" | "HVC1" | "hev1" => "HEVC".into(),
        "VP90" => "VP9".into(),
        "VP80" => "VP8".into(),
        "AV01" => "AV1".into(),
        "WMV3" => "WMV 9".into(),
        "WVC1" => "VC-1".into(),
        "MP4V" | "mp4v" => "MPEG-4".into(),
        "MJPG" => "Motion JPEG".into(),
        _ if bytes.iter().all(|b| b.is_ascii_graphic()) => text.trim().to_string(),
        _ => "Unknown".into(),
    }
}

fn video_thumbnail(path: &Path, output: &Path, max_width: u32) -> Result<()> {
    let reader = open_reader(path, true)?;
    unsafe {
        let _ = reader.SetStreamSelection(ALL_STREAMS, false);
        reader
            .SetStreamSelection(FIRST_VIDEO_STREAM, true)
            .map_err(|e| err("no video stream", e))?;
        let output_type = MFCreateMediaType().map_err(|e| err("media type", e))?;
        output_type
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(|e| err("media type", e))?;
        output_type
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(|e| err("media type", e))?;
        reader
            .SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &output_type)
            .map_err(|e| err("the video cannot be converted for a thumbnail", e))?;
        let current = reader
            .GetCurrentMediaType(FIRST_VIDEO_STREAM)
            .map_err(|e| err("media type", e))?;
        let (width, height) = current
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map(unpack)
            .map_err(|e| err("frame size", e))?;
        let stride = current
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| s as i32)
            .unwrap_or((width * 4) as i32);

        // Skip intros/black frames: 10 % into the video, at most 10 s.
        if let Some(duration) = duration_100ns(&reader) {
            let position = (duration / 10).min(100_000_000) as i64;
            let mut var = PROPVARIANT::default();
            (*var.Anonymous.Anonymous).vt = VT_I8;
            (*var.Anonymous.Anonymous).Anonymous.hVal = position;
            let _ = reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &var);
        }

        for _ in 0..30 {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            reader
                .ReadSample(
                    FIRST_VIDEO_STREAM,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample),
                )
                .map_err(|e| err("cannot decode a frame", e))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(sample) = sample else { continue };
            let buffer = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| err("frame buffer", e))?;
            let mut data = std::ptr::null_mut();
            let mut length = 0u32;
            buffer
                .Lock(&mut data, None, Some(&mut length))
                .map_err(|e| err("frame buffer", e))?;
            let row = (width * 4) as usize;
            let mut pixels = vec![0u8; row * height as usize];
            let src = std::slice::from_raw_parts(data, length as usize);
            for y in 0..height as usize {
                // A negative stride means the image is stored bottom-up.
                let src_row = if stride < 0 {
                    height as usize - 1 - y
                } else {
                    y
                };
                let offset = src_row * stride.unsigned_abs() as usize;
                if offset + row <= src.len() {
                    pixels[y * row..(y + 1) * row].copy_from_slice(&src[offset..offset + row]);
                }
            }
            let _ = buffer.Unlock();
            return thumbnails::from_pixels(width, height, width * 4, &pixels, output, max_width);
        }
        Err(Error::Media(
            "the video contains no decodable frames".into(),
        ))
    }
}

fn open_decoder(path: &Path) -> Result<(IWICImagingFactory, IWICBitmapDecoder)> {
    let factory = thumbnails::factory()?;
    let decoder = unsafe {
        let wide = Wide::path(path);
        factory
            .CreateDecoderFromFilename(
                wide.pcwstr(),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| err("the image cannot be decoded", e))?
    };
    Ok((factory, decoder))
}

fn container_name(path: &Path) -> String {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "JPEG".into(),
        Some(other) => other.to_ascii_uppercase(),
        None => "Image".into(),
    }
}

fn probe_image(path: &Path) -> Result<MediaInfo> {
    let (_factory, decoder) = open_decoder(path)?;
    unsafe {
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| err("cannot read image", e))?;
        let (mut width, mut height) = (0u32, 0u32);
        frame
            .GetSize(&mut width, &mut height)
            .map_err(|e| err("cannot read image", e))?;
        let rotated = frame
            .GetMetadataQueryReader()
            .ok()
            .and_then(|reader| read_u32(&reader, "/app1/ifd/{ushort=274}"))
            .is_some_and(|o| (5..=8).contains(&o));
        if rotated {
            std::mem::swap(&mut width, &mut height);
        }
        Ok(MediaInfo {
            width: Some(width),
            height: Some(height),
            codec: Some(container_name(path)),
            ..Default::default()
        })
    }
}

fn probe_gif(path: &Path) -> Result<MediaInfo> {
    let (_factory, decoder) = open_decoder(path)?;
    unsafe {
        let count = decoder
            .GetFrameCount()
            .map_err(|e| err("cannot read GIF", e))?;
        let reader = decoder.GetMetadataQueryReader().ok();
        let mut width = reader
            .as_ref()
            .and_then(|r| read_u32(r, "/logscrdesc/Width"))
            .unwrap_or(0);
        let mut height = reader
            .as_ref()
            .and_then(|r| read_u32(r, "/logscrdesc/Height"))
            .unwrap_or(0);
        if width == 0 || height == 0 {
            let frame = decoder.GetFrame(0).map_err(|e| err("cannot read GIF", e))?;
            frame
                .GetSize(&mut width, &mut height)
                .map_err(|e| err("cannot read GIF", e))?;
        }
        let mut total_ms = 0u64;
        for index in 0..count {
            let delay = decoder
                .GetFrame(index)
                .ok()
                .and_then(|f| f.GetMetadataQueryReader().ok())
                .and_then(|r| read_u32(&r, "/grctlext/Delay"))
                .unwrap_or(10);
            total_ms += if delay < 2 { 100 } else { delay as u64 * 10 };
        }
        let fps = (total_ms > 0 && count > 1)
            .then(|| ((count as f64 * 1000.0 / total_ms as f64) * 10.0).round() as f32 / 10.0);
        Ok(MediaInfo {
            width: Some(width),
            height: Some(height),
            fps,
            duration_ms: (count > 1).then_some(total_ms),
            codec: Some("GIF".into()),
            title: None,
        })
    }
}

fn probe_html(path: &Path) -> MediaInfo {
    let mut info = MediaInfo {
        codec: Some("HTML".into()),
        ..Default::default()
    };
    if let Ok(bytes) = std::fs::read(path) {
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(64 * 1024)]);
        info.title = extract_title(&text);
    }
    info
}

fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let close = lower[open_end..].find("</title>")? + open_end;
    let raw = html[open_end..close].trim();
    let decoded = raw
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let title = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

/// Reads an integer metadata value from a WIC metadata query reader.
pub fn read_u32(reader: &IWICMetadataQueryReader, name: &str) -> Option<u32> {
    let wide = Wide::new(name);
    unsafe {
        let mut value = PROPVARIANT::default();
        reader.GetMetadataByName(wide.pcwstr(), &mut value).ok()?;
        let result = read_propvariant(&value).map(|v| v.min(u32::MAX as u64) as u32);
        let _ = PropVariantClear(&mut value);
        result
    }
}

unsafe fn read_propvariant(value: &PROPVARIANT) -> Option<u64> {
    let inner = &value.Anonymous.Anonymous;
    match inner.vt {
        VT_UI1 => Some(inner.Anonymous.bVal as u64),
        VT_UI2 => Some(inner.Anonymous.uiVal as u64),
        VT_UI4 => Some(inner.Anonymous.ulVal as u64),
        VT_UI8 => Some(inner.Anonymous.uhVal),
        VT_I2 => Some(inner.Anonymous.iVal.max(0) as u64),
        VT_I4 => Some(inner.Anonymous.lVal.max(0) as u64),
        VT_I8 => Some(inner.Anonymous.hVal.max(0) as u64),
        VT_BOOL => Some(u64::from(inner.Anonymous.boolVal.as_bool())),
        _ => None,
    }
}
