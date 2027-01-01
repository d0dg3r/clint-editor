//! HEIC and AVIF photos. Phones store them in tiles, which FFmpeg decodes one by one; here
//! they are put together, cropped and given their true colours.

use super::Input;
use super::decoder::Decoder;
use super::frame::{Frame, Orientation};
use super::video::OpenError;
use ffmpeg_sys_next as ff;
use std::ffi::{CStr, c_int};
use std::ptr::null;
use std::slice;

/// No camera takes larger photos; a damaged file may claim to.
const MOST_PIXELS: i64 = 250_000_000;

/// A photo of the HEIF family, ready to be shown.
pub(super) struct Photo {
    pub frame: Frame,
    /// Whether it was scaled down from what the file has.
    pub reduced: bool,
    pub orientation: Orientation,
    /// The decoder of the last tile and its stream.
    pub decoder: Decoder,
    pub stream: c_int,
}

/// HEIF and AVIF photos are files of the MP4 family and say so in their first bytes.
pub(super) unsafe fn is_heif(format: *const ff::AVFormatContext) -> bool {
    let brand = unsafe {
        let entry = ff::av_dict_get((*format).metadata, c"major_brand".as_ptr(), null(), 0);
        if entry.is_null() {
            return false;
        }
        CStr::from_ptr((*entry).value).to_bytes()
    };
    matches!(brand, b"heic" | b"heix" | b"heif" | b"mif1" | b"avif")
}

/// What the file says about its main picture.
struct Layout {
    /// Each tile: its stream and where its top left corner belongs.
    tiles: Vec<(*mut ff::AVStream, i64, i64)>,
    /// The part of the tiled area that is the photo.
    left: i64,
    top: i64,
    width: i64,
    height: i64,
    /// How to turn it, and its colour profile.
    notes: *const ff::AVPacketSideData,
    count: c_int,
}

/// The main picture of the file, whole.
pub(super) fn read(input: &Input, within: u32) -> Result<Photo, OpenError> {
    unsafe {
        let layout = layout(input.0)?;
        let (tiles, decoder, stream) = decode(input, &layout)?;
        let notes = (layout.notes, layout.count);
        let whole = assemble(&layout, &tiles)?;
        let (width, height) = whole.size();
        let reduced = width.max(height) > within;
        let mut frame = whole.fitted(within).ok_or(OpenError::Unreadable)?;
        if is_display_p3(notes) || frame.in_display_p3() {
            frame = frame
                .converted_from_display_p3()
                .ok_or(OpenError::Unreadable)?;
        }
        Ok(Photo {
            frame,
            reduced,
            orientation: Orientation::from_side_data(notes.0, notes.1),
            decoder,
            stream,
        })
    }
}

/// The tile grid that is the main picture, or else the single main picture.
/// Thumbnails, depth maps and the like are never taken instead.
unsafe fn layout(format: *const ff::AVFormatContext) -> Result<Layout, OpenError> {
    unsafe {
        let groups =
            (0..(*format).nb_stream_groups).map(|i| &**(*format).stream_groups.add(i as usize));
        for group in groups {
            let grid = ff::AVStreamGroupParamsType::AV_STREAM_GROUP_PARAMS_TILE_GRID;
            if group.type_ != grid || group.disposition & ff::AV_DISPOSITION_DEFAULT == 0 {
                continue;
            }
            let grid = &*group.params.tile_grid;
            let tiles = slice::from_raw_parts(grid.offsets, grid.nb_tiles as usize)
                .iter()
                .map(|tile| {
                    (tile.idx < group.nb_streams).then(|| {
                        let stream = *group.streams.add(tile.idx as usize);
                        (stream, i64::from(tile.horizontal), i64::from(tile.vertical))
                    })
                })
                .collect::<Option<Vec<_>>>()
                .ok_or(OpenError::Unreadable)?;
            return Ok(Layout {
                tiles,
                left: grid.horizontal_offset.into(),
                top: grid.vertical_offset.into(),
                width: grid.width.into(),
                height: grid.height.into(),
                notes: group.coded_side_data,
                count: group.nb_coded_side_data,
            });
        }

        let stream = (0..(*format).nb_streams)
            .map(|i| *(*format).streams.add(i as usize))
            .find(|&stream| (*stream).disposition & ff::AV_DISPOSITION_DEFAULT != 0)
            // The main picture is of a kind that FFmpeg does not know.
            .ok_or(OpenError::UnsupportedCodec)?;
        let parameters = &*(*stream).codecpar;
        let [top, bottom, left, right] = cropping(parameters);
        Ok(Layout {
            tiles: vec![(stream, 0, 0)],
            left,
            top,
            width: i64::from(parameters.width) - left - right,
            height: i64::from(parameters.height) - top - bottom,
            notes: parameters.coded_side_data,
            count: parameters.nb_coded_side_data,
        })
    }
}

/// The bytes of one kind of note that the file makes about a picture.
unsafe fn note<'a>(
    (notes, count): (*const ff::AVPacketSideData, c_int),
    kind: ff::AVPacketSideDataType,
) -> Option<&'a [u8]> {
    unsafe {
        let data = ff::av_packet_side_data_get(notes, count, kind);
        (!data.is_null()).then(|| slice::from_raw_parts((*data).data, (*data).size))
    }
}

/// What to cut off at the top, bottom, left and right.
unsafe fn cropping(parameters: &ff::AVCodecParameters) -> [i64; 4] {
    let notes = (
        parameters.coded_side_data.cast_const(),
        parameters.nb_coded_side_data,
    );
    let kind = ff::AVPacketSideDataType::AV_PKT_DATA_FRAME_CROPPING;
    let data = unsafe { note(notes, kind) }.unwrap_or_default();
    std::array::from_fn(|i| {
        let bytes = data.get(i * 4..i * 4 + 4);
        bytes.map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()).into())
    })
}

/// The data of one tile, waiting to be decoded.
struct Coded {
    packet: *mut ff::AVPacket,
    parameters: *const ff::AVCodecParameters,
}

// Only read while decoding; the file it belongs to stays open for as long.
unsafe impl Sync for Coded {}

impl Drop for Coded {
    fn drop(&mut self) {
        unsafe { ff::av_packet_free(&mut self.packet) }
    }
}

/// Decodes every tile once. The pictures are in the order of `layout.tiles`.
unsafe fn decode(
    input: &Input,
    layout: &Layout,
) -> Result<(Vec<Frame>, Decoder, c_int), OpenError> {
    unsafe {
        // The streams of the tiles, each once.
        let mut streams: Vec<c_int> = layout.tiles.iter().map(|t| (*t.0).index).collect();
        streams.sort_unstable();
        streams.dedup();
        let coded = read_tiles(input, &streams)?;

        // A large photo has dozens of tiles, which do not depend on each other.
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        let share = coded.len().div_ceil(workers).max(1);
        let done: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = coded
                .chunks(share)
                .map(|tiles| scope.spawn(move || decode_in_turn(tiles)))
                .collect();
            threads.into_iter().map(|t| t.join()).collect()
        });
        let mut decoded = Vec::with_capacity(coded.len());
        let mut decoder = None;
        for result in done {
            let (frames, last) = result.map_err(|_| OpenError::Unreadable)??;
            decoded.extend(frames);
            decoder = last;
        }

        let tiles = layout
            .tiles
            .iter()
            .map(|tile| {
                let at = streams.binary_search(&(*tile.0).index).ok()?;
                decoded.get(at)?.share()
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(OpenError::Unreadable)?;
        let decoder = decoder.ok_or(OpenError::Unreadable)?;
        let last = *streams.last().ok_or(OpenError::Unreadable)?;
        Ok((tiles, decoder, last))
    }
}

/// The data of the given streams, which hold one picture each, in their order.
unsafe fn read_tiles(input: &Input, streams: &[c_int]) -> Result<Vec<Coded>, OpenError> {
    unsafe {
        for i in 0..(*input.0).nb_streams {
            let stream = *(*input.0).streams.add(i as usize);
            (*stream).discard = if streams.binary_search(&(i as c_int)).is_ok() {
                ff::AVDiscard::AVDISCARD_DEFAULT
            } else {
                ff::AVDiscard::AVDISCARD_ALL
            };
        }
        let mut found: Vec<Option<Coded>> = streams.iter().map(|_| None).collect();
        while found.iter().any(Option::is_none) {
            let mut coded = Coded {
                packet: ff::av_packet_alloc(),
                parameters: null(),
            };
            if ff::av_read_frame(input.0, coded.packet) < 0 {
                return Err(OpenError::Unreadable);
            }
            let index = (*coded.packet).stream_index;
            let Ok(at) = streams.binary_search(&index) else {
                continue;
            };
            // The file ends in the middle of the tile.
            if (*coded.packet).flags & ff::AV_PKT_FLAG_CORRUPT != 0 {
                return Err(OpenError::Unreadable);
            }
            let stream = *(*input.0).streams.add(index as usize);
            coded.parameters = (*stream).codecpar;
            found[at] = Some(coded);
        }
        Ok(found.into_iter().flatten().collect())
    }
}

/// Decodes tiles on one thread. Also returns the decoder of the last one.
fn decode_in_turn(tiles: &[Coded]) -> Result<(Vec<Frame>, Option<Decoder>), OpenError> {
    // Tiles usually share their settings, so one decoder does for all of them.
    let mut decoder: Option<(Decoder, *const ff::AVCodecParameters)> = None;
    let mut frames = Vec::with_capacity(tiles.len());
    for tile in tiles {
        unsafe {
            let decoder = match &mut decoder {
                Some((decoder, like)) if same_settings(*like, tile.parameters) => decoder,
                other => {
                    let new =
                        Decoder::for_picture(tile.parameters).ok_or(OpenError::UnsupportedCodec)?;
                    &mut other.insert((new, tile.parameters)).0
                }
            };
            let mut frame = Frame::empty();
            let sent = decoder.send(tile.packet) >= 0 && decoder.send(null()) >= 0;
            if !sent || decoder.receive(&mut frame) < 0 {
                return Err(OpenError::Unreadable);
            }
            decoder.flush();
            take_colours(&mut frame, tile.parameters);
            frames.push(frame);
        }
    }
    Ok((frames, decoder.map(|(decoder, _)| decoder)))
}

/// Whether one decoder can take the pictures of both streams.
unsafe fn same_settings(a: *const ff::AVCodecParameters, b: *const ff::AVCodecParameters) -> bool {
    unsafe {
        let extra = |p: *const ff::AVCodecParameters| match (*p).extradata_size {
            size if size > 0 => slice::from_raw_parts((*p).extradata, size as usize),
            _ => &[],
        };
        (*a).codec_id == (*b).codec_id
            && (*a).width == (*b).width
            && (*a).height == (*b).height
            && extra(a) == extra(b)
    }
}

/// What the file says about colours counts, not what the coded picture says.
unsafe fn take_colours(frame: &mut Frame, parameters: *const ff::AVCodecParameters) {
    unsafe {
        let (frame, stored) = (frame.as_mut_ptr(), &*parameters);
        if stored.color_space != ff::AVColorSpace::AVCOL_SPC_UNSPECIFIED {
            (*frame).colorspace = stored.color_space;
        }
        if stored.color_range != ff::AVColorRange::AVCOL_RANGE_UNSPECIFIED {
            (*frame).color_range = stored.color_range;
        }
        if stored.color_primaries != ff::AVColorPrimaries::AVCOL_PRI_UNSPECIFIED {
            (*frame).color_primaries = stored.color_primaries;
        }
    }
}

/// One picture from the tiles, cut to the size of the photo.
unsafe fn assemble(layout: &Layout, tiles: &[Frame]) -> Result<Frame, OpenError> {
    let (width, height) = (layout.width, layout.height);
    if width <= 0 || height <= 0 || width.saturating_mul(height) > MOST_PIXELS {
        return Err(OpenError::Unreadable);
    }
    let mut photo = Frame::empty();
    unsafe {
        let out = photo.as_mut_ptr();
        let first = tiles.first().ok_or(OpenError::Unreadable)?.as_ptr();
        let format: ff::AVPixelFormat = std::mem::transmute((*first).format);
        let layout_of = ff::av_pix_fmt_desc_get(format);
        if layout_of.is_null() {
            return Err(OpenError::UnsupportedCodec);
        }
        let layout_of = &*layout_of;
        // Each colour channel in a plane of its own, as the decoders of HEVC and AV1 give it.
        let planar = u64::from(ff::AV_PIX_FMT_FLAG_PLANAR as u32);
        if layout_of.nb_components > 1 && layout_of.flags & planar == 0 {
            return Err(OpenError::UnsupportedCodec);
        }
        (*out).format = (*first).format;
        (*out).width = width as c_int;
        (*out).height = height as c_int;
        if ff::av_frame_get_buffer(out, 0) < 0 || ff::av_frame_copy_props(out, first) < 0 {
            return Err(OpenError::Unreadable);
        }
        // Black where no tile lies.
        let strides: [isize; 4] = std::array::from_fn(|i| (*out).linesize[i] as isize);
        ff::av_image_fill_black(
            (*out).data.as_mut_ptr(),
            strides.as_ptr(),
            format,
            (*first).color_range,
            width as c_int,
            height as c_int,
        );

        // Colour planes are often half as wide and high, so the cuts have to be even.
        let (across, down) = (layout_of.log2_chroma_w, layout_of.log2_chroma_h);
        let left = layout.left >> across << across;
        let top = layout.top >> down << down;
        let bytes = i64::from(layout_of.comp[0].step);
        for (tile, &(_, x, y)) in tiles.iter().zip(&layout.tiles) {
            let tile = tile.as_ptr();
            if (*tile).format != (*first).format || x % (1 << across) != 0 || y % (1 << down) != 0 {
                return Err(OpenError::UnsupportedCodec);
            }
            // Where the tile starts in the photo; negative if it is cut there.
            let (x, y) = (x - left, y - top);
            let (to_x, to_y) = (x.max(0), y.max(0));
            let columns = (i64::from((*tile).width) - (to_x - x)).min(width - to_x);
            let rows = (i64::from((*tile).height) - (to_y - y)).min(height - to_y);
            if columns <= 0 || rows <= 0 {
                continue;
            }
            for plane in 0..4 {
                if (*out).data[plane].is_null() || (*tile).data[plane].is_null() {
                    continue;
                }
                let (across, down) = match plane {
                    1 | 2 => (across, down),
                    _ => (0, 0),
                };
                let length = (-((-columns) >> across) * bytes) as usize;
                for row in 0..-((-rows) >> down) {
                    let from = (*tile).data[plane]
                        .offset(
                            (((to_y - y) >> down) + row) as isize
                                * (*tile).linesize[plane] as isize,
                        )
                        .offset((((to_x - x) >> across) * bytes) as isize);
                    let to = (*out).data[plane]
                        .offset(((to_y >> down) + row) as isize * (*out).linesize[plane] as isize)
                        .offset(((to_x >> across) * bytes) as isize);
                    std::ptr::copy_nonoverlapping(from, to, length);
                }
            }
        }
    }
    Ok(photo)
}

/// Whether the colour profile is one of Display P3, as iPhones write it. It is recognised
/// by its red, green and blue.
unsafe fn is_display_p3(notes: (*const ff::AVPacketSideData, c_int)) -> bool {
    let kind = ff::AVPacketSideDataType::AV_PKT_DATA_ICC_PROFILE;
    let Some(profile) = (unsafe { note(notes, kind) }) else {
        return false;
    };
    let number = |at: usize| {
        let bytes = profile.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(bytes.try_into().unwrap()))
    };
    let tags = number(128).unwrap_or(0).min(1000);
    // Where a tag says X, Y and Z of one of the three colours.
    let colour = |name: &[u8; 4], expected: [f64; 3]| {
        let tag = (0..tags as usize)
            .map(|i| 132 + 12 * i)
            .find(|&entry| number(entry) == Some(u32::from_be_bytes(*name)));
        let Some(start) = tag.and_then(|entry| number(entry + 4)) else {
            return false;
        };
        (0..3).all(|i| {
            number(start as usize + 8 + 4 * i)
                .is_some_and(|fixed| (f64::from(fixed as i32) / 65536.0 - expected[i]).abs() < 0.01)
        })
    };
    colour(b"rXYZ", [0.515, 0.241, -0.001])
        && colour(b"gXYZ", [0.292, 0.692, 0.042])
        && colour(b"bXYZ", [0.157, 0.067, 0.784])
}
