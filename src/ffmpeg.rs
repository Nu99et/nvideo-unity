use ffmpeg_sys_next as ffi;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use crate::frame::DecodedFrame;

const AVIO_BUFFER_SIZE: i32 = 4096;
const DECODER_THREAD_COUNT: i32 = 2;

pub struct VideoPlayer {
    fmt_ctx: *mut ffi::AVFormatContext,
    io_ctx: *mut ffi::AVIOContext,
    #[allow(dead_code)]
    buffer: Vec<u8>,
    video_stream: i32,
    codec_ctx: *mut ffi::AVCodecContext,
    sws_ctx: *mut ffi::SwsContext,
    output_buffer: *mut u8,
    eof: bool,
    width: i32,
    height: i32,
    stride: i32,
    pts_multiplier: f64,
    time_base_den: i32,
    frame_rate_num: i32,
    frame_rate_den: i32,
    duration_ts: i64,
    position: f64,
    pkt: *mut ffi::AVPacket,
    pkt_pending: bool,
    frame: *mut ffi::AVFrame,
}

#[repr(C)]
struct IoOpaque {
    ptr: *const u8,
    len: usize,
    pos: AtomicUsize,
}

extern "C" fn read_packet(
    opaque: *mut std::os::raw::c_void,
    buf: *mut u8,
    buf_size: i32,
) -> i32 {
    unsafe {
        let io = &mut *(opaque as *mut IoOpaque);
        let pos = io.pos.load(Ordering::Relaxed);
        let remaining = io.len.saturating_sub(pos);
        let to_read = buf_size.min(remaining as i32);
        if to_read <= 0 { return ffi::AVERROR_EOF; }
        ptr::copy_nonoverlapping(io.ptr.add(pos), buf, to_read as usize);
        io.pos.store(pos + to_read as usize, Ordering::Relaxed);
        to_read
    }
}

extern "C" fn seek_packet(
    opaque: *mut std::os::raw::c_void,
    offset: i64,
    whence: i32,
) -> i64 {
    unsafe {
        let io = &mut *(opaque as *mut IoOpaque);
        let new_pos = match whence {
            ffi::SEEK_SET => offset,
            ffi::SEEK_CUR => io.pos.load(Ordering::Relaxed) as i64 + offset,
            ffi::SEEK_END => io.len as i64 - offset.max(0),
            _ => return -1,
        };
        let new_pos = new_pos.max(0).min(io.len as i64) as usize;
        io.pos.store(new_pos, Ordering::Relaxed);
        new_pos as i64
    }
}

impl VideoPlayer {
    pub fn open_from_memory(buffer: Vec<u8>) -> Option<Self> {
        unsafe {
            let slice = buffer.as_slice();
            let opaque = Box::new(IoOpaque {
                ptr: slice.as_ptr(),
                len: buffer.len(),
                pos: AtomicUsize::new(0),
            });

            let avio_buffer = ffi::av_malloc(AVIO_BUFFER_SIZE as usize) as *mut u8;
            let mut io_ctx = ffi::avio_alloc_context(
                avio_buffer, AVIO_BUFFER_SIZE, 0,
                Box::into_raw(opaque) as *mut _,
                Some(read_packet), None, Some(seek_packet),
            );

            let mut fmt_ctx = ffi::avformat_alloc_context();
            (*fmt_ctx).pb = io_ctx;
            (*fmt_ctx).flags |= ffi::AVFMT_FLAG_CUSTOM_IO;

            if ffi::avformat_open_input(&mut fmt_ctx, ptr::null(), ptr::null_mut(), ptr::null_mut()) < 0 {
                ffi::avformat_close_input(&mut fmt_ctx);
                let opaque_ptr = (*io_ctx).opaque;
                ffi::avio_context_free(&mut io_ctx);
                if !opaque_ptr.is_null() { let _ = Box::from_raw(opaque_ptr as *mut IoOpaque); }
                return None;
            }

            ffi::avformat_find_stream_info(fmt_ctx, ptr::null_mut());

            let video_stream = ffi::av_find_best_stream(
                fmt_ctx, ffi::AVMediaType::AVMEDIA_TYPE_VIDEO,
                -1, -1, ptr::null_mut(), 0,
            );

            if video_stream < 0 {
                ffi::avformat_close_input(&mut fmt_ctx);
                let opaque_ptr = (*io_ctx).opaque;
                ffi::avio_context_free(&mut io_ctx);
                if !opaque_ptr.is_null() { let _ = Box::from_raw(opaque_ptr as *mut IoOpaque); }
                return None;
            }

            let stream_ptr = *(*fmt_ctx).streams.offset(video_stream as isize);
            let codec_params = (*stream_ptr).codecpar;
            let codec = ffi::avcodec_find_decoder((*codec_params).codec_id);
            if codec.is_null() {
                ffi::avformat_close_input(&mut fmt_ctx);
                let opaque_ptr = (*io_ctx).opaque;
                ffi::avio_context_free(&mut io_ctx);
                if !opaque_ptr.is_null() { let _ = Box::from_raw(opaque_ptr as *mut IoOpaque); }
                return None;
            }

            let mut codec_ctx = ffi::avcodec_alloc_context3(codec);
            ffi::avcodec_parameters_to_context(codec_ctx, codec_params);

            // 多线程解码
            (*codec_ctx).thread_count = DECODER_THREAD_COUNT;
            (*codec_ctx).thread_type = ffi::FF_THREAD_FRAME | ffi::FF_THREAD_SLICE;

            if ffi::avcodec_open2(codec_ctx, codec, ptr::null_mut()) < 0 {
                ffi::avcodec_free_context(&mut codec_ctx);
                ffi::avformat_close_input(&mut fmt_ctx);
                let opaque_ptr = (*io_ctx).opaque;
                ffi::avio_context_free(&mut io_ctx);
                if !opaque_ptr.is_null() { let _ = Box::from_raw(opaque_ptr as *mut IoOpaque); }
                return None;
            }

            let sws_ctx = ffi::sws_getContext(
                (*codec_ctx).width, (*codec_ctx).height, (*codec_ctx).pix_fmt,
                (*codec_ctx).width, (*codec_ctx).height,
                ffi::AVPixelFormat::AV_PIX_FMT_BGRA,
                ffi::SwsFlags::SWS_FAST_BILINEAR as i32,
                ptr::null_mut(), ptr::null_mut(), ptr::null_mut(),
            );

            let time_base = (*stream_ptr).time_base;
            let avg_frame_rate = (*stream_ptr).avg_frame_rate;
            let r_frame_rate = (*stream_ptr).r_frame_rate;
            let duration_ts = (*stream_ptr).duration;
            let width = (*codec_ctx).width;
            let height = (*codec_ctx).height;
            let stride = width * 4;
            let pts_multiplier = if time_base.den > 0 {
                time_base.num as f64 / time_base.den as f64
            } else { 0.0 };

            let (frame_rate_num, frame_rate_den) =
                if avg_frame_rate.num > 0 && avg_frame_rate.den > 0 {
                    (avg_frame_rate.num, avg_frame_rate.den)
                } else if r_frame_rate.num > 0 && r_frame_rate.den > 0 {
                    (r_frame_rate.num, r_frame_rate.den)
                } else { (30, 1) };

            // 预分配 output_buffer，避免首帧热路径上分配
            let output_buffer = ffi::av_malloc((width * height * 4) as usize) as *mut u8;

            Some(VideoPlayer {
                fmt_ctx, io_ctx, buffer, video_stream,
                codec_ctx, sws_ctx,
                output_buffer,
                eof: false,
                width, height, stride, pts_multiplier,
                time_base_den: time_base.den,
                frame_rate_num, frame_rate_den, duration_ts,
                position: 0.0,
                pkt: ffi::av_packet_alloc(),
                pkt_pending: false,
                frame: ffi::av_frame_alloc(),
            })
        }
    }

    /// 主线程调用：接收解码帧并直接写入 dst 缓冲区（负 stride 翻转 → Unity bottom-up）
    pub fn receive_frame_into(&mut self, dst: *mut u8, dst_size: i32) -> Option<(i32, i32, f64)> {
        unsafe {
            // avcodec_receive_frame 内部已 av_frame_unref，无需显式调用
            let ret = ffi::avcodec_receive_frame(self.codec_ctx, self.frame);
            if ret != 0 { return None; }

            let needed = self.width * self.height * 4;
            if dst.is_null() || dst_size < needed { return None; }

            let pts_raw = (*self.frame).pts;
            let pts = if pts_raw >= 0 {
                pts_raw as f64 * self.pts_multiplier
            } else { 0.0 };

            // 负 stride：从最后一行开始写，Unity 期望 bottom-up BGRA
            let dst_data: [*mut u8; 4] = [
                dst.offset((self.height as isize - 1) * self.stride as isize),
                ptr::null_mut(), ptr::null_mut(), ptr::null_mut(),
            ];
            let dst_linesize: [i32; 4] = [-self.stride, 0, 0, 0];

            ffi::sws_scale(
                self.sws_ctx,
                (*self.frame).data.as_ptr() as *const *const u8,
                (*self.frame).linesize.as_ptr(),
                0, self.height,
                dst_data.as_ptr() as *mut *mut u8,
                dst_linesize.as_ptr(),
            );

            self.position = pts;
            Some((self.width, self.height, pts))
        }
    }

    /// 后台线程调用：读取一个 packet 并喂给解码器
    /// Returns: 1=fed, 0=EOF, -1=EAGAIN (decoder full, packet retained for retry)
    pub fn fetch_packet(&mut self) -> i32 {
        unsafe {
            if self.eof { return 0; }

            // 有未发送成功的 video packet，直接重试发送
            if self.pkt_pending {
                let send_ret = ffi::avcodec_send_packet(self.codec_ctx, self.pkt);
                if send_ret == 0 {
                    self.pkt_pending = false;
                    return 1;
                }
                return -1;
            }

            loop {
                let ret = ffi::av_read_frame(self.fmt_ctx, self.pkt);
                if ret < 0 {
                    self.eof = true;
                    ffi::avcodec_send_packet(self.codec_ctx, ptr::null());
                    return 0;
                }
                if (*self.pkt).stream_index == self.video_stream {
                    let send_ret = ffi::avcodec_send_packet(self.codec_ctx, self.pkt);
                    if send_ret == 0 {
                        return 1;
                    }
                    self.pkt_pending = true;
                    return -1;
                }
            }
        }
    }

    /// 旧接口（保持兼容）：读包→送解码→取帧，单次调用完成
    pub fn decode_next_frame(&mut self) -> Option<DecodedFrame> {
        unsafe {
            if self.eof {
                let recv_ret = ffi::avcodec_receive_frame(self.codec_ctx, self.frame);
                if recv_ret != 0 { return None; }
                return self.process_decoded_frame();
            }

            loop {
                let ret = ffi::av_read_frame(self.fmt_ctx, self.pkt);
                if ret < 0 {
                    self.eof = true;
                    ffi::avcodec_send_packet(self.codec_ctx, ptr::null());
                    let recv_ret = ffi::avcodec_receive_frame(self.codec_ctx, self.frame);
                    if recv_ret != 0 { return None; }
                    return self.process_decoded_frame();
                }
                if (*self.pkt).stream_index == self.video_stream {
                    ffi::avcodec_send_packet(self.codec_ctx, self.pkt);
                    let recv_ret = ffi::avcodec_receive_frame(self.codec_ctx, self.frame);
                    if recv_ret == 0 {
                        let result = self.process_decoded_frame();
                        self.position = result.as_ref().map(|f| f.pts).unwrap_or(self.position);
                        return result;
                    }
                }
            }
        }
    }

    unsafe fn process_decoded_frame(&mut self) -> Option<DecodedFrame> {
        let pts_raw = unsafe { (*self.frame).pts };
        let pts = if pts_raw >= 0 {
            pts_raw as f64 * self.pts_multiplier
        } else { 0.0 };

        let mut dst_data: [*mut u8; 4] = [
            unsafe { self.output_buffer.offset((self.height as isize - 1) * self.stride as isize) },
            ptr::null_mut(), ptr::null_mut(), ptr::null_mut(),
        ];
        let dst_linesize: [i32; 4] = [-self.stride, 0, 0, 0];

        unsafe {
            ffi::sws_scale(
                self.sws_ctx,
                (*self.frame).data.as_ptr() as *const *const u8,
                (*self.frame).linesize.as_ptr(),
                0, self.height,
                dst_data.as_mut_ptr(),
                dst_linesize.as_ptr(),
            );
        }

        let size = (self.width * self.height * 4) as i32;
        Some(DecodedFrame { width: self.width, height: self.height, pts, data: self.output_buffer as *const u8, size })
    }

    pub fn seek_to_start(&mut self) -> bool {
        unsafe {
            let ret = ffi::av_seek_frame(self.fmt_ctx, self.video_stream, 0, ffi::AVSEEK_FLAG_BACKWARD);
            if ret < 0 { return false; }
            ffi::avcodec_flush_buffers(self.codec_ctx);
            self.eof = false;
            self.pkt_pending = false;
            self.position = 0.0;
            true
        }
    }

    pub fn seek_to_time(&mut self, seconds: f64) -> bool {
        if self.pts_multiplier <= 0.0 { return false; }
        let timestamp = (seconds / self.pts_multiplier) as i64;
        unsafe {
            if ffi::av_seek_frame(self.fmt_ctx, self.video_stream, timestamp, ffi::AVSEEK_FLAG_BACKWARD) < 0 {
                return false;
            }
            ffi::avcodec_flush_buffers(self.codec_ctx);
        }
        self.eof = false;
        self.pkt_pending = false;
        self.position = seconds;
        true
    }

    pub fn get_width(&self) -> i32 { self.width }
    pub fn get_height(&self) -> i32 { self.height }
    pub fn get_frame_rate(&self) -> f64 {
        if self.frame_rate_den > 0 { self.frame_rate_num as f64 / self.frame_rate_den as f64 } else { 30.0 }
    }
    pub fn get_duration(&self) -> f64 {
        if self.duration_ts > 0 && self.time_base_den > 0 {
            self.duration_ts as f64 * self.pts_multiplier
        } else { -1.0 }
    }
    pub fn get_position(&self) -> f64 { self.position }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        unsafe {
            if !self.codec_ctx.is_null() { ffi::avcodec_free_context(&mut self.codec_ctx); }
            if !self.sws_ctx.is_null() { ffi::sws_freeContext(self.sws_ctx); }
            let opaque = (*self.io_ctx).opaque;
            if !self.fmt_ctx.is_null() { ffi::avformat_close_input(&mut self.fmt_ctx); }
            ffi::avio_context_free(&mut self.io_ctx);
            if !opaque.is_null() { let _ = Box::from_raw(opaque as *mut IoOpaque); }
            if !self.output_buffer.is_null() { ffi::av_free(self.output_buffer as *mut std::ffi::c_void); }
            if !self.pkt.is_null() { ffi::av_packet_free(&mut self.pkt); }
            if !self.frame.is_null() { ffi::av_frame_free(&mut self.frame); }
        }
    }
}