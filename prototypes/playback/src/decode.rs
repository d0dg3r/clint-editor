//! The two ways to use FFmpeg that ADR 0003 compares, behind one small trait.
use crate::media::{FPS, H, W};
use ffmpeg_sys_next as ff;
use std::ffi::CString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Backend {
    /// FFmpeg linked as a library.
    Library,
    /// One `ffmpeg` process per track, raw frames through a pipe.
    Program,
}

#[derive(Clone, PartialEq, Debug)]
pub struct DecodeConfig {
    pub backend: Backend,
    /// FFmpeg hwaccel name ("cuda", "vaapi", "vulkan", "d3d11va"), or None for the CPU.
    pub hw: Option<String>,
    /// Decoder threads per track, 0 = FFmpeg decides.
    pub threads: i32,
}

impl DecodeConfig {
    pub fn label(&self) -> String {
        let b = match self.backend { Backend::Library => "library", Backend::Program => "program" };
        format!("{b}/{}", self.hw.clone().unwrap_or(format!("cpu:{}", self.threads)))
    }
}

pub struct AvFrame(*mut ff::AVFrame);
unsafe impl Send for AvFrame {}
impl Drop for AvFrame {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.0) }
    }
}

pub enum Picture {
    Av(AvFrame),
    /// Tightly packed 1080p planes.
    Raw { data: Vec<u8>, nv12: bool },
}

pub struct Plane<'a> { pub data: &'a [u8], pub stride: usize }

impl Picture {
    pub fn is_nv12(&self) -> bool {
        match self {
            Picture::Av(f) => unsafe { (*f.0).format == ff::AVPixelFormat::AV_PIX_FMT_NV12 as i32 },
            Picture::Raw { nv12, .. } => *nv12,
        }
    }

    /// Y, U, V for yuv420p; Y, UV for nv12.
    pub fn planes(&self) -> Vec<Plane<'_>> {
        let n = if self.is_nv12() { 2 } else { 3 };
        match self {
            Picture::Av(f) => (0..n).map(|i| unsafe {
                let stride = (*f.0).linesize[i] as usize;
                let rows = if i == 0 { H } else { H / 2 };
                Plane { data: std::slice::from_raw_parts((*f.0).data[i], stride * rows), stride }
            }).collect(),
            Picture::Raw { data, nv12 } => {
                let (y, c) = data.split_at(W * H);
                if *nv12 {
                    vec![Plane { data: y, stride: W }, Plane { data: c, stride: W }]
                } else {
                    let (u, v) = c.split_at(W * H / 4);
                    vec![Plane { data: y, stride: W }, Plane { data: u, stride: W / 2 }, Plane { data: v, stride: W / 2 }]
                }
            }
        }
    }
}

pub trait Source: Send {
    /// After this, `next` returns frame `k` first, or with `keyframe` the key frame before it.
    fn seek(&mut self, k: usize, keyframe: bool);
    fn next(&mut self) -> Option<(usize, Picture)>;
}

pub fn open(path: &Path, config: &DecodeConfig) -> Box<dyn Source> {
    match config.backend {
        Backend::Library => Box::new(Library::open(path, config.hw.as_deref(), config.threads)),
        Backend::Program => Box::new(Program { path: path.into(), hw: config.hw.clone(), threads: config.threads, child: None, next: 0 }),
    }
}

struct Library {
    fmt: *mut ff::AVFormatContext,
    dec: *mut ff::AVCodecContext,
    pkt: *mut ff::AVPacket,
    stream: i32,
    /// Seconds per timestamp unit.
    unit: f64,
    /// Frames before this one are decoded but not returned.
    skip_until: usize,
    draining: bool,
}
unsafe impl Send for Library {}

unsafe extern "C" fn pick_hw(dec: *mut ff::AVCodecContext, mut list: *const ff::AVPixelFormat) -> ff::AVPixelFormat {
    unsafe {
        let want = (*dec).opaque as usize as i32;
        while *list != ff::AVPixelFormat::AV_PIX_FMT_NONE {
            if *list as i32 == want { return *list; }
            list = list.add(1);
        }
        panic!("the hardware decoder refused this stream");
    }
}

impl Library {
    fn open(path: &Path, hw: Option<&str>, threads: i32) -> Self {
        unsafe {
            let name = CString::new(path.to_str().unwrap()).unwrap();
            let mut fmt = null_mut();
            assert!(ff::avformat_open_input(&mut fmt, name.as_ptr(), null(), null_mut()) >= 0, "cannot open {path:?}");
            assert!(ff::avformat_find_stream_info(fmt, null_mut()) >= 0);
            let mut codec: *const ff::AVCodec = null();
            let stream = ff::av_find_best_stream(fmt, ff::AVMediaType::AVMEDIA_TYPE_VIDEO, -1, -1, &mut codec as *mut _ as *mut _, 0);
            assert!(stream >= 0);
            let st = *(*fmt).streams.add(stream as usize);
            let dec = ff::avcodec_alloc_context3(codec);
            assert!(ff::avcodec_parameters_to_context(dec, (*st).codecpar) >= 0);
            (*dec).thread_count = threads;
            if let Some(hw) = hw {
                let hw_name = CString::new(hw).unwrap();
                let kind = ff::av_hwdevice_find_type_by_name(hw_name.as_ptr());
                let mut device = null_mut();
                assert!(ff::av_hwdevice_ctx_create(&mut device, kind, null(), null_mut(), 0) >= 0, "no {hw} device");
                (*dec).hw_device_ctx = device;
                (*dec).thread_count = 1;
                let mut i = 0;
                loop {
                    let c = ff::avcodec_get_hw_config(codec, i);
                    assert!(!c.is_null(), "{hw} cannot decode this codec");
                    if (*c).device_type == kind && (*c).methods & ff::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32 != 0 {
                        (*dec).opaque = (*c).pix_fmt as i32 as usize as *mut _;
                        break;
                    }
                    i += 1;
                }
                (*dec).get_format = Some(pick_hw);
            }
            assert!(ff::avcodec_open2(dec, codec, null_mut()) >= 0);
            let tb = (*st).time_base;
            Library { fmt, dec, pkt: ff::av_packet_alloc(), stream, unit: tb.num as f64 / tb.den as f64, skip_until: 0, draining: false }
        }
    }

    fn seek_near(&mut self, k: usize) {
        unsafe {
            let ts = (k as f64 / FPS as f64 / self.unit).round() as i64;
            ff::av_seek_frame(self.fmt, self.stream, ts, ff::AVSEEK_FLAG_BACKWARD as i32);
            ff::avcodec_flush_buffers(self.dec);
            self.draining = false;
        }
    }
}

impl Source for Library {
    fn seek(&mut self, k: usize, keyframe: bool) {
        self.skip_until = if keyframe { 0 } else { k };
        self.seek_near(k);
    }

    fn next(&mut self) -> Option<(usize, Picture)> {
        unsafe {
            let mut frame = AvFrame(ff::av_frame_alloc());
            loop {
                let got = ff::avcodec_receive_frame(self.dec, frame.0);
                if got == 0 {
                    let k = ((*frame.0).best_effort_timestamp as f64 * self.unit * FPS as f64).round() as usize;
                    if k < self.skip_until { continue; }
                    if !(*frame.0).hw_frames_ctx.is_null() {
                        let sw = AvFrame(ff::av_frame_alloc());
                        let err = ff::av_hwframe_transfer_data(sw.0, frame.0, 0);
                        if err < 0 {
                            // Seen with VAAPI on Intel. One lost picture must not end playback.
                            eprintln!("GPU transfer failed: frame {k}, wanted {}, flags {:#x}, error {err}", self.skip_until, (*frame.0).flags);
                            continue;
                        }
                        frame = sw;
                    }
                    return Some((k, Picture::Av(frame)));
                }
                if self.draining { return None; }
                loop {
                    if ff::av_read_frame(self.fmt, self.pkt) < 0 {
                        ff::avcodec_send_packet(self.dec, null());
                        self.draining = true;
                        break;
                    }
                    let ours = (*self.pkt).stream_index == self.stream;
                    if ours { ff::avcodec_send_packet(self.dec, self.pkt); }
                    ff::av_packet_unref(self.pkt);
                    if ours { break; }
                }
            }
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            ff::av_packet_free(&mut self.pkt);
            ff::avcodec_free_context(&mut self.dec);
            ff::avformat_close_input(&mut self.fmt);
        }
    }
}

struct Program {
    path: PathBuf,
    hw: Option<String>,
    threads: i32,
    child: Option<Child>,
    next: usize,
}

impl Program {
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            // Reaping can take a while with a GPU context, so it must not delay the next start.
            std::thread::spawn(move || child.wait());
        }
    }
}

impl Source for Program {
    fn seek(&mut self, k: usize, keyframe: bool) {
        self.stop();
        self.next = k;
        let mut cmd = Command::new("ffmpeg");
        // Smallest possible probing: the best case for this approach.
        cmd.args(["-v", "error", "-nostdin", "-probesize", "32k", "-analyzeduration", "0", "-threads", &self.threads.to_string()]);
        if let Some(hw) = &self.hw { cmd.args(["-hwaccel", hw]); }
        if keyframe { cmd.arg("-noaccurate_seek"); }
        // Half a frame early, so rounding never skips the wanted frame.
        cmd.args(["-ss", &format!("{:.6}", ((k as f64 - 0.5) / FPS as f64).max(0.0))]).arg("-i").arg(&self.path)
            .args(["-an", "-sn", "-dn", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", self.pix_fmt(), "pipe:1"])
            .stdin(Stdio::null()).stdout(Stdio::piped());
        let child = cmd.spawn().expect("ffmpeg not found");
        #[cfg(target_os = "linux")]
        unsafe {
            use std::os::fd::AsRawFd;
            // 1 MiB instead of 64 KiB: fewer wake-ups per 3 MB frame.
            libc::fcntl(child.stdout.as_ref().unwrap().as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20);
        }
        self.child = Some(child);
    }

    fn next(&mut self) -> Option<(usize, Picture)> {
        if self.child.is_none() { self.seek(self.next, false); }
        let mut data = Vec::with_capacity(W * H * 3 / 2);
        let out = self.child.as_mut()?.stdout.as_mut()?;
        out.take((W * H * 3 / 2) as u64).read_to_end(&mut data).ok()?;
        if data.len() < W * H * 3 / 2 { return None; }
        self.next += 1;
        Some((self.next - 1, Picture::Raw { data, nv12: self.hw.is_some() }))
    }
}

impl Program {
    fn pix_fmt(&self) -> &'static str { if self.hw.is_some() { "nv12" } else { "yuv420p" } }
}

impl Drop for Program {
    fn drop(&mut self) { self.stop(); }
}
