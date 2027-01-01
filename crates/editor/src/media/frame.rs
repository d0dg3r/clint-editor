//! A decoded picture in main memory, in one of the layouts the renderer understands.

use ffmpeg_sys_next as ff;
use std::slice;

/// How a stored picture has to be turned or mirrored to be the right way up.
/// The rows are the source position per displayed position: `source = matrix * displayed`,
/// both measured from the middle of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Orientation(pub [[f32; 2]; 2]);

impl Default for Orientation {
    fn default() -> Self {
        Orientation([[1.0, 0.0], [0.0, 1.0]])
    }
}

impl Orientation {
    /// Reads the display matrix that phones store next to a video.
    pub(super) unsafe fn of(parameters: *const ff::AVCodecParameters) -> Orientation {
        unsafe {
            Orientation::from_side_data(
                (*parameters).coded_side_data,
                (*parameters).nb_coded_side_data,
            )
        }
    }

    /// Reads it from a list of side data, as a tile grid has one of its own.
    pub(super) unsafe fn from_side_data(
        notes: *const ff::AVPacketSideData,
        count: std::ffi::c_int,
    ) -> Orientation {
        unsafe {
            let data = ff::av_packet_side_data_get(
                notes,
                count,
                ff::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
            );
            if data.is_null() || (*data).size < 9 * 4 {
                return Orientation::default();
            }
            Orientation::from_display_matrix((*data).data)
        }
    }

    /// From the nine fixed-point numbers of FFmpeg's display matrix.
    unsafe fn from_display_matrix(data: *const u8) -> Orientation {
        // FFmpeg's matrix maps source to display: x' = m0 x + m3 y, y' = m1 x + m4 y.
        // The inverse of a turn or mirroring is its transpose.
        let m = unsafe { slice::from_raw_parts(data.cast::<i32>(), 9) };
        let sign = |v: i32| {
            if v.abs() < 1 << 15 {
                0.0
            } else {
                v.signum() as f32
            }
        };
        let matrix = [[sign(m[0]), sign(m[1])], [sign(m[3]), sign(m[4])]];
        // Anything but a quarter turn or a mirroring is ignored.
        let [[a, b], [c, d]] = matrix;
        if (a * d - b * c).abs() == 1.0 {
            Orientation(matrix)
        } else {
            Orientation::default()
        }
    }

    /// The orientation of the picture once it is shown turned by so many quarters
    /// clockwise.
    pub fn turned(self, quarters: u8) -> Orientation {
        let mut rows = self.0;
        for _ in 0..quarters % 4 {
            // A quarter turn clockwise shows at (x, y) what was at (y, -x).
            rows = rows.map(|[x, y]| [-y, x]);
        }
        Orientation(rows)
    }

    /// Whether width and height change places.
    pub fn swaps_sides(&self) -> bool {
        self.0[0][0] == 0.0
    }
}

/// The colour coding of a YUV picture.
#[derive(Debug, Clone, Copy)]
pub struct Colours {
    /// Luma weights of red and blue in the standard the picture was coded with.
    pub kr: f32,
    pub kb: f32,
    /// Full range uses 0 to 255, limited range 16 to 235 for luma.
    pub full_range: bool,
}

/// The curve an HDR picture is coded with (ITU-R BT.2100).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    Hlg,
    Pq,
}

/// One plane of a picture. Rows are `stride` bytes apart.
pub struct Plane<'a> {
    pub data: &'a [u8],
    pub stride: u32,
    pub width: u32,
    pub height: u32,
    pub bytes_per_texel: u32,
}

pub struct Frame(*mut ff::AVFrame);

unsafe impl Send for Frame {}

impl Frame {
    pub(super) fn empty() -> Frame {
        Frame(unsafe { ff::av_frame_alloc() })
    }

    /// Another reference to the same picture; no pixels are copied.
    pub(super) fn share(&self) -> Option<Frame> {
        let copy = unsafe { ff::av_frame_clone(self.0) };
        (!copy.is_null()).then(|| Frame(copy))
    }

    pub(super) fn as_mut_ptr(&mut self) -> *mut ff::AVFrame {
        self.0
    }

    pub(super) fn as_ptr(&self) -> *const ff::AVFrame {
        self.0
    }

    pub(super) fn timestamp(&self) -> i64 {
        unsafe { (*self.0).best_effort_timestamp }
    }

    fn format(&self) -> i32 {
        unsafe { (*self.0).format }
    }

    /// Whether the picture is still in the memory of the graphics card.
    pub(super) fn on_graphics_card(&self) -> bool {
        unsafe { !(*self.0).hw_frames_ctx.is_null() }
    }

    /// A copy in main memory, with the colour coding and shape of the original.
    pub(super) fn downloaded(&self) -> Option<Frame> {
        unsafe {
            let mut copy = Frame::empty();
            let done = ff::av_hwframe_transfer_data(copy.0, self.0, 0) >= 0
                && ff::av_frame_copy_props(copy.as_mut_ptr(), self.0) >= 0;
            done.then_some(copy)
        }
    }

    /// Whether parts of the picture can be transparent.
    pub(crate) fn has_alpha(&self) -> bool {
        unsafe {
            let format = std::mem::transmute::<i32, ff::AVPixelFormat>(self.format());
            let description = ff::av_pix_fmt_desc_get(format);
            !description.is_null() && (*description).flags & ff::AV_PIX_FMT_FLAG_ALPHA as u64 != 0
        }
    }

    /// Takes over what only the file's container says about an HDR video: a stream that
    /// names no curve of its own, as some H.265 in MP4, leaves it to the `colr` box.
    /// Anything else stays as the stream says.
    pub(super) unsafe fn note_hdr_of(&mut self, parameters: *const ff::AVCodecParameters) {
        use ff::AVColorTransferCharacteristic::*;
        unsafe {
            let (frame, container) = (&mut *self.0, &*parameters);
            let hdr = matches!(
                container.color_trc,
                AVCOL_TRC_ARIB_STD_B67 | AVCOL_TRC_SMPTE2084
            );
            if frame.color_trc != AVCOL_TRC_UNSPECIFIED || !hdr {
                return;
            }
            frame.color_trc = container.color_trc;
            if frame.colorspace == ff::AVColorSpace::AVCOL_SPC_UNSPECIFIED {
                frame.colorspace = container.color_space;
            }
            // A decoder calls a stream that says nothing limited range.
            if container.color_range == ff::AVColorRange::AVCOL_RANGE_JPEG {
                frame.color_range = container.color_range;
            }
        }
    }

    /// `None` for a picture in the ordinary range, also for one that says nothing.
    pub fn curve(&self) -> Option<Curve> {
        use ff::AVColorTransferCharacteristic::*;
        match unsafe { (*self.0).color_trc } {
            AVCOL_TRC_ARIB_STD_B67 => Some(Curve::Hlg),
            AVCOL_TRC_SMPTE2084 => Some(Curve::Pq),
            _ => None,
        }
    }

    /// Converts to yuv420p, or yuva420p to keep transparency, unless the renderer can take
    /// the layout as it is. HDR pictures keep 10 bits: the renderer applies their curve.
    pub fn into_renderable(self) -> Option<Frame> {
        use ff::AVPixelFormat::*;
        let layouts: &[ff::AVPixelFormat] = if self.curve().is_some() {
            &[
                AV_PIX_FMT_YUV420P10LE,
                AV_PIX_FMT_YUVA420P10LE,
                AV_PIX_FMT_P010LE,
                AV_PIX_FMT_P012LE,
                AV_PIX_FMT_P016LE,
            ]
        } else {
            &[
                AV_PIX_FMT_YUV420P,
                AV_PIX_FMT_YUVJ420P,
                AV_PIX_FMT_NV12,
                AV_PIX_FMT_YUVA420P,
            ]
        };
        let direct = layouts.iter().any(|&format| format as i32 == self.format());
        // Negative strides (bottom-up pictures) are straightened by the conversion too.
        if direct && unsafe { (*self.0).linesize[0] } > 0 {
            return Some(self);
        }
        let (width, height) = self.size();
        self.converted(width, height, None)
    }

    /// Like `into_renderable`, scaled down if a side is longer than `largest`.
    pub(super) fn fitted(self, largest: u32) -> Option<Frame> {
        let (width, height) = self.size();
        let longer = width.max(height);
        if longer <= largest {
            return self.into_renderable();
        }
        let scaled = |side: u32| {
            let side = u64::from(side) * u64::from(largest) / u64::from(longer);
            (side as u32).max(1)
        };
        self.converted(scaled(width), scaled(height), None)
    }

    /// Whether the picture is tagged as having the wider colours of Display P3.
    pub(super) fn in_display_p3(&self) -> bool {
        let primaries = unsafe { (*self.0).color_primaries };
        primaries == ff::AVColorPrimaries::AVCOL_PRI_SMPTE432
    }

    /// A yuv420p copy of a Display P3 picture in the colours the renderer works with.
    pub(super) fn converted_from_display_p3(self) -> Option<Frame> {
        unsafe {
            (*self.0).color_primaries = ff::AVColorPrimaries::AVCOL_PRI_SMPTE432;
            (*self.0).color_trc = ff::AVColorTransferCharacteristic::AVCOL_TRC_IEC61966_2_1;
        }
        let (width, height) = self.size();
        self.converted(width, height, Some(ff::AVColorPrimaries::AVCOL_PRI_BT709))
    }

    /// The turn a camera noted with the picture itself, as photos have it.
    pub(super) fn orientation(&self) -> Option<Orientation> {
        unsafe {
            let kind = ff::AVFrameSideDataType::AV_FRAME_DATA_DISPLAYMATRIX;
            let data = ff::av_frame_get_side_data(self.0, kind);
            (!data.is_null() && (*data).size >= 9 * 4)
                .then(|| Orientation::from_display_matrix((*data).data))
        }
    }

    /// A yuv420p or yuva420p copy in the given size, and in other primary colours if asked
    /// for. An HDR picture stays in 10 bits.
    fn converted(
        &self,
        width: u32,
        height: u32,
        primaries: Option<ff::AVColorPrimaries>,
    ) -> Option<Frame> {
        use ff::AVPixelFormat::*;
        unsafe {
            let mut converted = Frame::empty();
            let out = converted.0;
            if ff::av_frame_copy_props(out, self.0) < 0 {
                return None;
            }
            (*out).format = match (self.curve().is_some(), self.has_alpha()) {
                (false, false) => AV_PIX_FMT_YUV420P,
                (false, true) => AV_PIX_FMT_YUVA420P,
                (true, false) => AV_PIX_FMT_YUV420P10LE,
                (true, true) => AV_PIX_FMT_YUVA420P10LE,
            } as i32;
            (*out).width = width as i32;
            (*out).height = height as i32;
            if let Some(primaries) = primaries {
                (*out).color_primaries = primaries;
            }
            if (*out).colorspace == ff::AVColorSpace::AVCOL_SPC_RGB {
                (*out).colorspace = if self.curve().is_some() {
                    ff::AVColorSpace::AVCOL_SPC_BT2020_NCL
                } else {
                    ff::AVColorSpace::AVCOL_SPC_BT709
                };
                (*out).color_range = ff::AVColorRange::AVCOL_RANGE_MPEG;
            }
            let mut scaler = ff::sws_alloc_context();
            let result = ff::sws_scale_frame(scaler, converted.as_mut_ptr(), self.0);
            ff::sws_free_context(&mut scaler);
            (result >= 0).then_some(converted)
        }
    }

    pub fn size(&self) -> (u32, u32) {
        unsafe { ((*self.0).width as u32, (*self.0).height as u32) }
    }

    /// Width of one pixel in relation to its height.
    /// How much memory the picture takes, about.
    pub(super) fn bytes(&self) -> usize {
        let frame = unsafe { &*self.0 };
        let size = unsafe {
            let format: ff::AVPixelFormat = std::mem::transmute(frame.format);
            ff::av_image_get_buffer_size(format, frame.width, frame.height, 1)
        };
        size.max(0) as usize
    }

    #[cfg(test)]
    pub(super) fn grey(width: i32, height: i32) -> Frame {
        let frame = Frame::empty();
        unsafe {
            (*frame.0).format = ff::AVPixelFormat::AV_PIX_FMT_GRAY8 as i32;
            (*frame.0).width = width;
            (*frame.0).height = height;
            assert!(ff::av_frame_get_buffer(frame.0, 0) >= 0);
        }
        frame
    }

    pub fn pixel_aspect(&self) -> f32 {
        let ratio = unsafe { (*self.0).sample_aspect_ratio };
        if ratio.num > 0 && ratio.den > 0 {
            ratio.num as f32 / ratio.den as f32
        } else {
            1.0
        }
    }

    pub fn colours(&self) -> Colours {
        use ff::AVColorSpace::*;
        let (space, range) = unsafe { ((*self.0).colorspace, (*self.0).color_range) };
        let (kr, kb) = match space {
            AVCOL_SPC_BT709 => (0.2126, 0.0722),
            AVCOL_SPC_BT470BG | AVCOL_SPC_SMPTE170M => (0.299, 0.114),
            AVCOL_SPC_BT2020_NCL | AVCOL_SPC_BT2020_CL => (0.2627, 0.0593),
            // BT.2100 codes HDR with BT.2020 only.
            _ if self.curve().is_some() => (0.2627, 0.0593),
            // Untagged: HD is usually BT.709, smaller pictures BT.601.
            _ if self.size().1 >= 720 => (0.2126, 0.0722),
            _ => (0.299, 0.114),
        };
        let full_range = range == ff::AVColorRange::AVCOL_RANGE_JPEG
            || self.format() == ff::AVPixelFormat::AV_PIX_FMT_YUVJ420P as i32;
        Colours { kr, kb, full_range }
    }

    /// Whether the two colour channels share one plane (NV12, P010).
    pub fn interleaved_chroma(&self) -> bool {
        use ff::AVPixelFormat::*;
        self.format() == AV_PIX_FMT_NV12 as i32 || self.high_bits_first()
    }

    /// P010 and its like keep their bits at the upper end of two bytes.
    fn high_bits_first(&self) -> bool {
        use ff::AVPixelFormat::*;
        [AV_PIX_FMT_P010LE, AV_PIX_FMT_P012LE, AV_PIX_FMT_P016LE]
            .iter()
            .any(|&format| format as i32 == self.format())
    }

    /// What the two bytes of a sample of an HDR picture are to be multiplied with to give
    /// its value in 10 bits.
    pub fn ten_bit_factor(&self) -> f32 {
        if self.high_bits_first() {
            1.0 / 64.0
        } else {
            1.0
        }
    }

    /// Y, U, V for yuv420p, and A for yuva420p; Y, UV for NV12 and P010. Only for a
    /// renderable frame. In HDR pictures a sample takes two bytes.
    pub fn planes(&self) -> Vec<Plane<'_>> {
        let (width, height) = self.size();
        let half = (width.div_ceil(2), height.div_ceil(2));
        let full = ((width, height), 1);
        let layout: &[((u32, u32), u32)] = if self.interleaved_chroma() {
            &[full, (half, 2)]
        } else if self.has_alpha() {
            &[full, (half, 1), (half, 1), full]
        } else {
            &[full, (half, 1), (half, 1)]
        };
        let bytes_per_sample = if self.curve().is_some() { 2 } else { 1 };
        layout
            .iter()
            .enumerate()
            .map(|(i, &((width, height), samples))| unsafe {
                let bytes_per_texel = samples * bytes_per_sample;
                let stride = (*self.0).linesize[i] as u32;
                // The last row need not be padded to the full stride.
                let length = (stride * (height - 1) + width * bytes_per_texel) as usize;
                Plane {
                    data: slice::from_raw_parts((*self.0).data[i], length),
                    stride,
                    width,
                    height,
                    bytes_per_texel,
                }
            })
            .collect()
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.0) }
    }
}
