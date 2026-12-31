//! A video decoder, on the graphics card where possible and on the CPU otherwise.

use super::frame::Frame;
use crate::drivers;
use crate::log::{self, Fact};
use ffmpeg_sys_next as ff;
use std::ffi::{CStr, c_char, c_int};
use std::ptr::{null, null_mut};

/// Which processor may decode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Decoding {
    /// The graphics card where possible, the CPU otherwise.
    #[default]
    Auto,
    CpuOnly,
}

/// The ways to reach the graphics card, the preferred one first.
const KINDS: &[(ff::AVHWDeviceType, &str)] = {
    use ff::AVHWDeviceType::*;
    if cfg!(windows) {
        // D3D12 first: on some cards scale_d3d11 cannot open its output textures,
        // while scale_d3d12 can shrink the picture.
        &[
            (AV_HWDEVICE_TYPE_D3D12VA, "d3d12va"),
            (AV_HWDEVICE_TYPE_D3D11VA, "d3d11va"),
        ]
    } else {
        &[
            (AV_HWDEVICE_TYPE_CUDA, "cuda"),
            (AV_HWDEVICE_TYPE_VAAPI, "vaapi"),
            (AV_HWDEVICE_TYPE_VULKAN, "vulkan"),
        ]
    }
};

/// The graphics devices for decoding, opened once and shared by all videos.
#[derive(Default)]
pub struct Devices {
    /// One entry per tried kind; null where the machine has no such device.
    opened: Vec<*mut ff::AVBufferRef>,
}

// FFmpeg's buffer references are counted atomically and have no thread affinity.
unsafe impl Send for Devices {}

impl Devices {
    fn get(&mut self, index: usize) -> *mut ff::AVBufferRef {
        while self.opened.len() <= index {
            let kind = KINDS[self.opened.len()].0;
            let device = unsafe { open_device(kind) };
            self.opened.push(device);
        }
        self.opened[index]
    }
}

/// Null where the machine has no such device.
unsafe fn open_device(kind: ff::AVHWDeviceType) -> *mut ff::AVBufferRef {
    let mut device = null_mut();
    let mut options = null_mut();
    unsafe {
        #[cfg(target_os = "linux")]
        if kind == ff::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI {
            if !vaapi_is_installed() {
                return null_mut();
            }
            // The way through X11 would need more libraries and gains nothing.
            ff::av_dict_set(
                &mut options,
                c"connection_type".as_ptr(),
                c"drm".as_ptr(),
                0,
            );
        }
        let result = ff::av_hwdevice_ctx_create(&mut device, kind, null::<c_char>(), options, 0);
        ff::av_dict_free(&mut options);
        if result < 0 { null_mut() } else { device }
    }
}

/// The pinned FFmpeg build loads these on first use and aborts the whole program if one is
/// missing, so they are looked for before it is asked.
#[cfg(target_os = "linux")]
fn vaapi_is_installed() -> bool {
    ["libdrm.so.2", "libva.so.2", "libva-drm.so.2"]
        .iter()
        // System libraries whose start-up code FFmpeg would run anyway.
        .all(|name| unsafe { libloading::Library::new(name) }.is_ok())
}

impl Drop for Devices {
    fn drop(&mut self) {
        let _one_at_a_time = drivers::lock();
        for device in &mut self.opened {
            unsafe { ff::av_buffer_unref(device) }
        }
    }
}

pub struct Decoder {
    context: *mut ff::AVCodecContext,
    /// The name of the way to the graphics card, if it decodes.
    pub hardware: Option<&'static str>,
}

// Owned by this value alone; no thread affinity.
unsafe impl Send for Decoder {}

impl Decoder {
    /// `None` if FFmpeg cannot decode this video at all.
    pub unsafe fn open(
        parameters: *const ff::AVCodecParameters,
        decoding: Decoding,
        devices: &mut Devices,
    ) -> Option<Decoder> {
        unsafe {
            if decoding == Decoding::Auto {
                let _one_at_a_time = drivers::lock();
                for index in 0..KINDS.len() {
                    if let Some(decoder) = Self::on_graphics_card(parameters, index, devices) {
                        decoder.log_use(parameters);
                        return Some(decoder);
                    }
                }
            }
            Self::on_cpu(parameters)
        }
    }

    pub unsafe fn on_cpu(parameters: *const ff::AVCodecParameters) -> Option<Decoder> {
        // As many threads as FFmpeg sees fit.
        let decoder = unsafe { Self::on_cpu_with(parameters, 0) }?;
        unsafe { decoder.log_use(parameters) };
        Some(decoder)
    }

    unsafe fn log_use(&self, parameters: *const ff::AVCodecParameters) {
        // Never null.
        let codec = unsafe { CStr::from_ptr(ff::avcodec_get_name((*parameters).codec_id)) };
        let way = self.hardware.unwrap_or("processor");
        log::uses(
            Fact::Decoder,
            &format!("{} ({way})", codec.to_string_lossy()),
        );
    }

    /// For a single picture, on the calling thread only.
    pub unsafe fn for_picture(parameters: *const ff::AVCodecParameters) -> Option<Decoder> {
        unsafe { Self::on_cpu_with(parameters, 1) }
    }

    unsafe fn on_cpu_with(
        parameters: *const ff::AVCodecParameters,
        threads: c_int,
    ) -> Option<Decoder> {
        unsafe {
            let id = (*parameters).codec_id;
            let mut codec = null();
            // FFmpeg's own AV1 decoder only drives graphics cards; dav1d does the CPU.
            if id == ff::AVCodecID::AV_CODEC_ID_AV1 {
                codec = ff::avcodec_find_decoder_by_name(c"libdav1d".as_ptr());
            }
            if codec.is_null() {
                codec = ff::avcodec_find_decoder(id);
            }
            let decoder = Decoder::allocate(codec, parameters)?;
            (*decoder.context).thread_count = threads;
            decoder.start(codec)
        }
    }

    unsafe fn on_graphics_card(
        parameters: *const ff::AVCodecParameters,
        index: usize,
        devices: &mut Devices,
    ) -> Option<Decoder> {
        unsafe {
            let (kind, name) = KINDS[index];
            let id = (*parameters).codec_id;
            let codec = if id == ff::AVCodecID::AV_CODEC_ID_AV1 {
                ff::avcodec_find_decoder_by_name(c"av1".as_ptr())
            } else {
                ff::avcodec_find_decoder(id)
            };
            if codec.is_null() {
                return None;
            }
            let format = (0..)
                .map(|i| ff::avcodec_get_hw_config(codec, i))
                .take_while(|config| !config.is_null())
                .find(|&config| {
                    (*config).device_type == kind
                        && (*config).methods & ff::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as c_int
                            != 0
                })
                .map(|config| (*config).pix_fmt)?;
            let device = devices.get(index);
            if device.is_null() {
                return None;
            }
            let decoder = Decoder::allocate(codec, parameters)?;
            (*decoder.context).hw_device_ctx = ff::av_buffer_ref(device);
            (*decoder.context).thread_count = 1;
            // The video keeps two pictures beyond the ones the decoder needs itself.
            (*decoder.context).extra_hw_frames = 4;
            (*decoder.context).opaque = format as c_int as usize as *mut _;
            (*decoder.context).get_format = Some(choose_format);
            decoder.start_on_graphics_card(codec, name)
        }
    }

    /// Like `start`. The caller holds the drivers' lock, which dropping a decoder of the
    /// graphics card takes: it counts as one only once it has started.
    unsafe fn start_on_graphics_card(
        self,
        codec: *const ff::AVCodec,
        name: &'static str,
    ) -> Option<Decoder> {
        let mut decoder = unsafe { self.start(codec) }?;
        decoder.hardware = Some(name);
        Some(decoder)
    }

    unsafe fn allocate(
        codec: *const ff::AVCodec,
        parameters: *const ff::AVCodecParameters,
    ) -> Option<Decoder> {
        unsafe {
            if codec.is_null() {
                return None;
            }
            let decoder = Decoder {
                context: ff::avcodec_alloc_context3(codec),
                hardware: None,
            };
            (ff::avcodec_parameters_to_context(decoder.context, parameters) >= 0).then_some(decoder)
        }
    }

    unsafe fn start(self, codec: *const ff::AVCodec) -> Option<Decoder> {
        let opened = unsafe { ff::avcodec_open2(self.context, codec, null_mut()) };
        (opened >= 0).then_some(self)
    }

    /// Forgets everything fed so far; needed after a seek.
    pub fn flush(&mut self) {
        unsafe { ff::avcodec_flush_buffers(self.context) }
    }

    /// Takes a packet, or `null` for the end of the file. Returns FFmpeg's error code.
    pub unsafe fn send(&mut self, packet: *const ff::AVPacket) -> c_int {
        unsafe { ff::avcodec_send_packet(self.context, packet) }
    }

    /// Puts the next picture into `frame`. Returns FFmpeg's error code.
    pub fn receive(&mut self, frame: &mut Frame) -> c_int {
        unsafe { ff::avcodec_receive_frame(self.context, frame.as_mut_ptr()) }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _one_at_a_time = self.hardware.map(|_| drivers::lock());
        unsafe { ff::avcodec_free_context(&mut self.context) }
    }
}

/// Asked by FFmpeg which format to decode into. Takes the one of the graphics card and
/// otherwise a format in main memory, which FFmpeg also asks for if the card refuses.
unsafe extern "C" fn choose_format(
    context: *mut ff::AVCodecContext,
    offered: *const ff::AVPixelFormat,
) -> ff::AVPixelFormat {
    unsafe {
        let wanted = (*context).opaque as usize as c_int;
        let offered = (0..)
            .map(|i| *offered.add(i))
            .take_while(|&format| format != ff::AVPixelFormat::AV_PIX_FMT_NONE);
        offered
            .clone()
            .find(|&format| format as c_int == wanted)
            .or_else(|| {
                offered.clone().find(|&format| {
                    let description = ff::av_pix_fmt_desc_get(format);
                    !description.is_null()
                        && (*description).flags & u64::from(ff::AV_PIX_FMT_FLAG_HWACCEL as u32) == 0
                })
            })
            .unwrap_or(ff::AVPixelFormat::AV_PIX_FMT_NONE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// A card that refuses a video must not stop the program.
    #[test]
    fn a_decoder_the_graphics_card_refuses_does_not_block() {
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let _one_at_a_time = drivers::lock();
            let refused = unsafe {
                let h264 = ff::avcodec_find_decoder(ff::AVCodecID::AV_CODEC_ID_H264);
                let hevc = ff::avcodec_find_decoder(ff::AVCodecID::AV_CODEC_ID_HEVC);
                let decoder = Decoder {
                    context: ff::avcodec_alloc_context3(h264),
                    hardware: None,
                };
                // FFmpeg refuses to open a context with another codec than its own.
                decoder.start_on_graphics_card(hevc, "injected").is_none()
            };
            done.send(refused).unwrap();
        });

        assert_eq!(finished.recv_timeout(Duration::from_secs(10)), Ok(true));
    }
}
