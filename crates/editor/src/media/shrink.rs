//! Makes a picture on the graphics card smaller before it is copied to main memory.
//! Preview and playback ask for this; export keeps the full picture.

use super::frame::Frame;
use crate::drivers;
use ffmpeg_sys_next as ff;
use std::ffi::CString;
use std::ptr::{null, null_mut};

/// A filter graph that scales one hardware decoder's pictures.
pub(super) struct Shrinker {
    graph: *mut ff::AVFilterGraph,
    source: *mut ff::AVFilterContext,
    sink: *mut ff::AVFilterContext,
    hardware: &'static str,
    width: u32,
    height: u32,
    out_width: u32,
    out_height: u32,
    format: String,
}

// The FFmpeg objects are owned by this value alone and have no thread affinity.
unsafe impl Send for Shrinker {}

impl Shrinker {
    /// A copy of `frame` in main memory, no larger than `largest` on its longer side.
    /// `None` if the card cannot scale this picture; the caller then copies it as it is.
    pub(super) fn copy(slot: &mut Option<Shrinker>, frame: &Frame, largest: u32) -> Option<Frame> {
        let (width, height) = frame.size();
        let longer = width.max(height);
        if longer <= largest || !frame.on_graphics_card() {
            return None;
        }
        let hardware = hardware_of(frame)?;
        let format = software_format_name(frame)?;
        let (out_width, out_height) = fitted(width, height, largest);
        let stale = slot.as_ref().is_none_or(|shrinker| {
            shrinker.hardware != hardware
                || shrinker.width != width
                || shrinker.height != height
                || shrinker.out_width != out_width
                || shrinker.out_height != out_height
                || shrinker.format != format
        });
        if stale {
            *slot = Shrinker::open(frame, hardware, out_width, out_height, format);
        }
        slot.as_mut()?.apply(frame)
    }
}

impl Shrinker {
    fn open(
        frame: &Frame,
        hardware: &'static str,
        out_width: u32,
        out_height: u32,
        format: &str,
    ) -> Option<Shrinker> {
        let filter = scale_filter(hardware)?;
        // Built under the lock, and only handed out once the graph stands: dropping a
        // half-built graph takes the same lock.
        let _one_at_a_time = drivers::lock();
        let built = unsafe { Self::build(frame, hardware, filter, out_width, out_height, format) };
        drop(_one_at_a_time);
        built
    }

    unsafe fn build(
        frame: &Frame,
        hardware: &'static str,
        filter: &std::ffi::CStr,
        out_width: u32,
        out_height: u32,
        format: &str,
    ) -> Option<Shrinker> {
        unsafe {
            let (width, height) = frame.size();
            let mut graph = ff::avfilter_graph_alloc();
            if graph.is_null() {
                return None;
            }
            (*graph).nb_threads = 1;
            let made = (|| {
                // The hardware format is set with the frames context: the buffer refuses a
                // hardware pixel format while that context is still missing.
                let input = CString::new(format!(
                    "video_size={width}x{height}:pix_fmt=yuv420p:time_base=1/30:pixel_aspect=1/1"
                ))
                .ok()?;
                let source = add(graph, c"buffer", Some(&input))?;
                if !set_hardware_frames(source, frame) {
                    return None;
                }
                let options = scale_options(hardware, out_width, out_height, format)?;
                let scale = add(graph, filter, Some(&options))?;
                let download = add(graph, c"hwdownload", None)?;
                // hwdownload does not pick the software layout by itself.
                let layout = CString::new(format!("pix_fmts={format}")).ok()?;
                let format_filter = add(graph, c"format", Some(&layout))?;
                let sink = add(graph, c"buffersink", None)?;
                if ff::avfilter_link(source, 0, scale, 0) < 0
                    || ff::avfilter_link(scale, 0, download, 0) < 0
                    || ff::avfilter_link(download, 0, format_filter, 0) < 0
                    || ff::avfilter_link(format_filter, 0, sink, 0) < 0
                    || ff::avfilter_graph_config(graph, null_mut()) < 0
                {
                    return None;
                }
                Some(Shrinker {
                    graph,
                    source,
                    sink,
                    hardware,
                    width,
                    height,
                    out_width,
                    out_height,
                    format: format.to_owned(),
                })
            })();
            if made.is_none() {
                ff::avfilter_graph_free(&mut graph);
            }
            made
        }
    }

    fn apply(&mut self, frame: &Frame) -> Option<Frame> {
        unsafe {
            // This build's av_buffersrc_add_frame resets the frame it is given.
            let flags = ff::AV_BUFFERSRC_FLAG_KEEP_REF as std::ffi::c_int;
            if ff::av_buffersrc_add_frame_flags(self.source, frame.as_ptr().cast_mut(), flags) < 0 {
                return None;
            }
            let mut out = Frame::empty();
            if ff::av_buffersink_get_frame(self.sink, out.as_mut_ptr()) < 0 {
                return None;
            }
            if ff::av_frame_copy_props(out.as_mut_ptr(), frame.as_ptr()) < 0 {
                return None;
            }
            Some(out)
        }
    }
}

impl Drop for Shrinker {
    fn drop(&mut self) {
        let _one_at_a_time = drivers::lock();
        unsafe { ff::avfilter_graph_free(&mut self.graph) }
    }
}

/// The name of the way the picture's graphics card is reached.
fn hardware_of(frame: &Frame) -> Option<&'static str> {
    unsafe {
        let frames = (*frame.as_ptr()).hw_frames_ctx;
        if frames.is_null() {
            return None;
        }
        let context = (*frames).data.cast::<ff::AVHWFramesContext>();
        let device = (*context).device_ctx;
        if device.is_null() {
            return None;
        }
        match (*device).type_ {
            ff::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA => Some("cuda"),
            ff::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI => Some("vaapi"),
            ff::AVHWDeviceType::AV_HWDEVICE_TYPE_VULKAN => Some("vulkan"),
            ff::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA => Some("d3d11va"),
            ff::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D12VA => Some("d3d12va"),
            _ => None,
        }
    }
}

fn scale_filter(hardware: &str) -> Option<&'static std::ffi::CStr> {
    let name = match hardware {
        "cuda" => c"scale_cuda",
        "vaapi" => c"scale_vaapi",
        "vulkan" => c"scale_vulkan",
        // Present only in some Windows builds; otherwise the full picture is copied.
        "d3d11va" => c"scale_d3d11",
        "d3d12va" => c"scale_d3d12",
        _ => return None,
    };
    unsafe { (!ff::avfilter_get_by_name(name.as_ptr()).is_null()).then_some(name) }
}

fn scale_options(hardware: &str, width: u32, height: u32, format: &str) -> Option<CString> {
    // scale_d3d11 names the sides width and height. The other GPU scalers use w and h.
    // Both Direct3D scalers need the software format of the picture they write.
    let options = match hardware {
        "cuda" => format!("w={width}:h={height}:interp_algo=bilinear"),
        "d3d11va" => format!("width={width}:height={height}:format={format}"),
        "d3d12va" => format!("w={width}:h={height}:format={format}"),
        _ => format!("w={width}:h={height}"),
    };
    CString::new(options).ok()
}

/// The size that fits inside `largest` on the longer side, with even sides.
fn fitted(width: u32, height: u32, largest: u32) -> (u32, u32) {
    let longer = width.max(height);
    let side = |side: u32| {
        let side = u64::from(side) * u64::from(largest) / u64::from(longer);
        (side as u32).max(2) & !1
    };
    (side(width), side(height))
}

unsafe fn add(
    graph: *mut ff::AVFilterGraph,
    kind: &std::ffi::CStr,
    options: Option<&CString>,
) -> Option<*mut ff::AVFilterContext> {
    unsafe {
        let mut context = null_mut();
        let made = ff::avfilter_graph_create_filter(
            &mut context,
            ff::avfilter_get_by_name(kind.as_ptr()),
            null(),
            options.map_or(null(), |options| options.as_ptr()),
            null_mut(),
            graph,
        );
        (made >= 0).then_some(context)
    }
}

/// The software layout behind the hardware picture, such as `nv12`.
fn software_format_name(frame: &Frame) -> Option<&'static str> {
    unsafe {
        let frames = (*frame.as_ptr()).hw_frames_ctx;
        if frames.is_null() {
            return None;
        }
        let context = (*frames).data.cast::<ff::AVHWFramesContext>();
        let name = ff::av_get_pix_fmt_name((*context).sw_format);
        if name.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr(name).to_str().ok()
    }
}

unsafe fn set_hardware_frames(source: *mut ff::AVFilterContext, frame: &Frame) -> bool {
    unsafe {
        let parameters = ff::av_buffersrc_parameters_alloc();
        if parameters.is_null() {
            return false;
        }
        (*parameters).format = (*frame.as_ptr()).format;
        (*parameters).width = (*frame.as_ptr()).width;
        (*parameters).height = (*frame.as_ptr()).height;
        (*parameters).hw_frames_ctx = (*frame.as_ptr()).hw_frames_ctx;
        let set = ff::av_buffersrc_parameters_set(source, parameters) >= 0;
        ff::av_free(parameters.cast());
        set
    }
}

#[cfg(test)]
mod tests {
    use super::scale_options;

    #[test]
    fn d3d11_scale_names_the_size_and_the_software_format() {
        let options = scale_options("d3d11va", 1280, 720, "nv12").unwrap();
        assert_eq!(
            options.to_str().unwrap(),
            "width=1280:height=720:format=nv12"
        );
    }

    #[test]
    fn d3d12_scale_uses_w_and_h() {
        let options = scale_options("d3d12va", 1280, 720, "nv12").unwrap();
        assert_eq!(options.to_str().unwrap(), "w=1280:h=720:format=nv12");
    }

    #[test]
    fn vaapi_scale_uses_w_and_h() {
        let options = scale_options("vaapi", 1280, 720, "nv12").unwrap();
        assert_eq!(options.to_str().unwrap(), "w=1280:h=720");
    }
}
