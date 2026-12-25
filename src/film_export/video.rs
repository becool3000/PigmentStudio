//! H.264 video in an MP4 file with the encoder that Windows brings.
//!
//! Some editions of Windows come without it. Linking it would keep Studio from starting
//! there, so it is only loaded when a video is written.

use super::{text, Sink};
use crate::gpu::CanvasDims;
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    core::{Interface, GUID, HRESULT, PCWSTR},
    Win32::{Media::MediaFoundation as mf, System::Com},
};
use windows_sys::Win32::{
    Foundation::HMODULE,
    System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
};

const SECOND: u64 = 10_000_000;
/// Brush marks need far more than the usual web video.
const BITS_FOR_A_PIXEL: f64 = 0.6;

struct Library(HMODULE);

impl Library {
    fn load(name: &str) -> Result<Self, String> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name ends with zero, and only the Windows folder is searched.
        let module = unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return Err(
                "This Windows can't write videos. Install the Media Feature Pack in its \
                 optional features, or save a GIF or images."
                    .into(),
            );
        }
        Ok(Self(module))
    }

    /// `name` ends with zero.
    ///
    /// # Safety
    /// `F` has to be the type of that function.
    unsafe fn function<F: Copy>(&self, name: &'static [u8]) -> Result<F, String> {
        assert_eq!(size_of::<F>(), size_of::<usize>());
        assert_eq!(name.last(), Some(&0));
        let function = GetProcAddress(self.0, name.as_ptr())
            .ok_or("This Windows can't write videos. Save a GIF or images instead.")?;
        Ok(std::mem::transmute_copy(&function))
    }
}

type Create = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type CreateBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type CreateWriter =
    unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;

/// Takes over what a function of Windows made.
unsafe fn made<T: Interface>(make: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T, String> {
    let mut object = std::ptr::null_mut();
    make(&mut object).ok().map_err(text)?;
    if object.is_null() {
        return Err("Windows made no video writer.".into());
    }
    Ok(T::from_raw(object))
}

/// The video functions of Windows while they are started. It belongs to one thread.
struct Media {
    platform: Library,
    /// `CoInitializeEx` succeeded.
    com: bool,
}

impl Media {
    fn start() -> Result<Self, String> {
        let platform = Library::load("mfplat.dll")?;
        // SAFETY: the types are those of the Windows headers.
        unsafe {
            let start: unsafe extern "system" fn(u32, u32) -> HRESULT =
                platform.function(b"MFStartup\0")?;
            let com = Com::CoInitializeEx(None, Com::COINIT_MULTITHREADED).is_ok();
            if let Err(error) = start(mf::MF_VERSION, mf::MFSTARTUP_LITE).ok() {
                if com {
                    Com::CoUninitialize();
                }
                return Err(text(error));
            }
            Ok(Self { platform, com })
        }
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        // SAFETY: this undoes `Media::start` on the same thread, after all objects are gone.
        unsafe {
            if let Ok(stop) =
                (self.platform).function::<unsafe extern "system" fn() -> HRESULT>(b"MFShutdown\0")
            {
                let _ = stop();
            }
            if self.com {
                Com::CoUninitialize();
            }
        }
    }
}

// The fields are dropped in this order: objects first, then the library, then the file.
pub(super) struct Video {
    writer: mf::IMFSinkWriter,
    new_buffer: CreateBuffer,
    new_sample: Create,
    size: CanvasDims,
    fps: u32,
    count: u64,
    picture: Vec<u8>,
    _media: Media,
    file: tempfile::TempPath,
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

impl Video {
    pub(super) fn new(size: CanvasDims, fps: u32, folder: &Path) -> Result<Self, String> {
        let file = tempfile::Builder::new()
            .prefix(".film-")
            .suffix(".mp4")
            .tempfile_in(folder)
            .map_err(text)?
            .into_temp_path();
        let media = Media::start()?;
        let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the types are those of the Windows headers, and `name` ends with zero.
        unsafe {
            let new_type: Create = media.platform.function(b"MFCreateMediaType\0")?;
            let new_buffer = media.platform.function(b"MFCreateMemoryBuffer\0")?;
            let new_sample = media.platform.function(b"MFCreateSample\0")?;
            let new_writer: CreateWriter =
                Library::load("mfreadwrite.dll")?.function(b"MFCreateSinkWriterFromURL\0")?;
            let writer: mf::IMFSinkWriter = made(|object| {
                let none = std::ptr::null_mut();
                new_writer(PCWSTR(name.as_ptr()), none, none, object)
            })?;
            let describe = |format: &GUID| {
                let kind: mf::IMFMediaType = made(|object| new_type(object))?;
                let numbers = [
                    (mf::MF_MT_INTERLACE_MODE, mf::MFVideoInterlace_Progressive.0),
                    (mf::MF_MT_YUV_MATRIX, mf::MFVideoTransferMatrix_BT709.0),
                    (mf::MF_MT_VIDEO_PRIMARIES, mf::MFVideoPrimaries_BT709.0),
                    (mf::MF_MT_TRANSFER_FUNCTION, mf::MFVideoTransFunc_709.0),
                    (mf::MF_MT_VIDEO_NOMINAL_RANGE, mf::MFNominalRange_16_235.0),
                ];
                (|| {
                    kind.SetGUID(&mf::MF_MT_MAJOR_TYPE, &mf::MFMediaType_Video)?;
                    kind.SetGUID(&mf::MF_MT_SUBTYPE, format)?;
                    kind.SetUINT64(&mf::MF_MT_FRAME_SIZE, pair(size.width, size.height))?;
                    kind.SetUINT64(&mf::MF_MT_FRAME_RATE, pair(fps, 1))?;
                    kind.SetUINT64(&mf::MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                    (numbers.iter()).try_for_each(|(key, value)| kind.SetUINT32(key, *value as u32))
                })()
                .map(|()| kind)
                .map_err(text)
            };
            let video = describe(&mf::MFVideoFormat_H264)?;
            let pictures = describe(&mf::MFVideoFormat_NV12)?;
            let area = f64::from(size.width) * f64::from(size.height);
            let bits = (area * f64::from(fps) * BITS_FOR_A_PIXEL).clamp(4e6, 6e7);
            let begin = || {
                video.SetUINT32(&mf::MF_MT_AVG_BITRATE, bits as u32)?;
                video.SetUINT32(
                    &mf::MF_MT_MPEG2_PROFILE,
                    mf::eAVEncH264VProfile_High.0 as u32,
                )?;
                let stream = writer.AddStream(&video)?;
                writer.SetInputMediaType(stream, &pictures, None)?;
                writer.BeginWriting()
            };
            begin().map_err(|error| {
                format!(
                    "Windows can't make a video of {} × {} pixels. Try another max_edge. {error}",
                    size.width, size.height
                )
            })?;
            Ok(Self {
                writer,
                new_buffer,
                new_sample,
                size,
                fps,
                count: 0,
                picture: Vec::new(),
                _media: media,
                file,
            })
        }
    }

    fn write(&mut self) -> Result<(), String> {
        let at = |frame: u64| (frame * SECOND / u64::from(self.fps)) as i64;
        let length = self.picture.len();
        // SAFETY: the buffer has room for `length` bytes while it is locked.
        unsafe {
            let buffer: mf::IMFMediaBuffer =
                made(|object| (self.new_buffer)(length as u32, object))?;
            let sample: mf::IMFSample = made(|object| (self.new_sample)(object))?;
            (|| {
                let mut bytes = std::ptr::null_mut();
                buffer.Lock(&mut bytes, None, None)?;
                std::ptr::copy_nonoverlapping(self.picture.as_ptr(), bytes, length);
                buffer.Unlock()?;
                buffer.SetCurrentLength(length as u32)?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(at(self.count))?;
                sample.SetSampleDuration(at(self.count + 1) - at(self.count))?;
                self.writer.WriteSample(0, &sample)
            })()
            .map_err(text)?;
        }
        self.count += 1;
        Ok(())
    }
}

/// Brightness for every pixel, then color for blocks of 2 × 2, as BT.709 defines them.
fn nv12(pixels: &[u8], size: CanvasDims) -> Vec<u8> {
    let luma = |[r, g, b]: [f32; 3]| 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let (width, height) = (size.width as usize, size.height as usize);
    let at = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        [0, 1, 2].map(|channel| f32::from(pixels[at + channel]) / 255.)
    };
    let mut out = Vec::with_capacity(width * height * 3 / 2);
    for y in 0..height {
        out.extend((0..width).map(|x| (16. + 219. * luma(at(x, y))).round() as u8));
    }
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let block = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
            let mean = [0, 1, 2].map(|channel| block.iter().map(|p| p[channel]).sum::<f32>() / 4.);
            let light = luma(mean);
            let blue = (mean[2] - light) / 1.8556;
            let red = (mean[0] - light) / 1.5748;
            out.extend([blue, red].map(|value| (128. + 224. * value).round() as u8));
        }
    }
    out
}

impl Sink for Video {
    fn add(&mut self, pixels: Vec<u8>) -> Result<(), String> {
        self.picture = nv12(&pixels, self.size);
        self.write()
    }

    fn hold(&mut self) -> Result<(), String> {
        self.write()
    }

    fn finish(self: Box<Self>, out: &Path) -> Result<(), String> {
        // SAFETY: the writer has begun.
        unsafe { self.writer.Finalize() }.map_err(text)?;
        let Self {
            writer,
            _media,
            file,
            ..
        } = *self;
        drop(writer);
        drop(_media);
        file.persist(out).map_err(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_follow_the_standard() {
        let size = CanvasDims {
            width: 2,
            height: 2,
        };
        let convert = |pixel: [u8; 4]| nv12(&pixel.repeat(4), size);
        assert_eq!(
            convert([255, 255, 255, 255]),
            [235, 235, 235, 235, 128, 128]
        );
        assert_eq!(convert([0, 0, 0, 255]), [16, 16, 16, 16, 128, 128]);
        assert_eq!(convert([255, 0, 0, 255]), [63, 63, 63, 63, 102, 240]);
    }
}
