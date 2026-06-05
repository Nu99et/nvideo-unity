use std::ptr;

mod ffmpeg;
mod frame;

use ffmpeg::VideoPlayer;

#[repr(C)]
pub struct VideoFrame {
    pub width: i32,
    pub height: i32,
    pub pts: f64,
    pub data: *const u8,
    pub size: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn video_create(
    data_ptr: *const u8,
    length: usize,
) -> *mut VideoPlayer {
    if data_ptr.is_null() || length == 0 {
        return ptr::null_mut();
    }

    let data: &[u8] = unsafe { std::slice::from_raw_parts(data_ptr, length) };
    let buffer = data.to_vec();

    match VideoPlayer::open_from_memory(buffer) {
        Some(player) => Box::into_raw(Box::new(player)),
        None => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn video_destroy(player: *mut VideoPlayer) {
    if !player.is_null() {
        unsafe {
            let _ = Box::from_raw(player);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn video_decode_frame(
    player: *mut VideoPlayer,
    out: *mut VideoFrame,
) -> i32 {
    if player.is_null() || out.is_null() {
        return 0;
    }

    let player = unsafe { &mut *player };
    let out = unsafe { &mut *out };

    match player.decode_next_frame() {
        Some(frame) => {
            out.width = frame.width;
            out.height = frame.height;
            out.pts = frame.pts;
            out.data = frame.data;
            out.size = frame.size;
            1
        }
        None => 0,
    }
}

/// Seek to the first frame. Call this when playback ends to loop seamlessly.
/// Returns 1 on success, 0 on failure.
#[unsafe(no_mangle)]
pub extern "C" fn video_seek_to_start(player: *mut VideoPlayer) -> i32 {
    if player.is_null() {
        return 0;
    }
    let player = unsafe { &mut *player };
    if player.seek_to_start() {
        1
    } else {
        0
    }
}

/// Video width in pixels.
#[unsafe(no_mangle)]
pub extern "C" fn video_get_width(player: *mut VideoPlayer) -> i32 {
    if player.is_null() {
        return 0;
    }
    let player = unsafe { &*player };
    player.get_width()
}

/// Video height in pixels.
#[unsafe(no_mangle)]
pub extern "C" fn video_get_height(player: *mut VideoPlayer) -> i32 {
    if player.is_null() {
        return 0;
    }
    let player = unsafe { &*player };
    player.get_height()
}

/// Frame rate (fps), e.g. 30.0. Returns 0.0 on error.
#[unsafe(no_mangle)]
pub extern "C" fn video_get_frame_rate(player: *mut VideoPlayer) -> f64 {
    if player.is_null() {
        return 0.0;
    }
    let player = unsafe { &*player };
    player.get_frame_rate()
}

/// Duration in seconds, or -1.0 if unknown.
#[unsafe(no_mangle)]
pub extern "C" fn video_get_duration(player: *mut VideoPlayer) -> f64 {
    if player.is_null() {
        return -1.0;
    }
    let player = unsafe { &*player };
    player.get_duration()
}

/// Seek to a specific time in seconds. Returns 1 on success, 0 on failure.
#[unsafe(no_mangle)]
pub extern "C" fn video_seek_to_time(player: *mut VideoPlayer, seconds: f64) -> i32 {
    if player.is_null() {
        return 0;
    }
    let player = unsafe { &mut *player };
    if player.seek_to_time(seconds) {
        1
    } else {
        0
    }
}

/// Current playback position in seconds (PTS of last decoded frame).
/// Returns 0.0 if player is null.
#[unsafe(no_mangle)]
pub extern "C" fn video_get_position(player: *mut VideoPlayer) -> f64 {
    if player.is_null() {
        return 0.0;
    }
    let player = unsafe { &*player };
    player.get_position()
}

/// Fetch a packet from the video and feed it to the decoder. For use with the
/// split decode path (background thread calls this, main thread calls receive).
/// Returns 1 (packet fed), 0 (EOF/drain/no-more), or negative (error).
#[unsafe(no_mangle)]
pub extern "C" fn video_fetch_packet(player: *mut VideoPlayer) -> i32 {
    if player.is_null() { return -1; }
    unsafe { (&mut *player).fetch_packet() }
}

/// Receive a decoded frame directly into a target buffer (typically the Unity
/// texture CPU memory). Returns 1 (frame decoded and written to dst), 0 (no
/// frame ready yet), or negative (error).
/// Output parameters are written to out_width/out_height/out_pts on success.
#[unsafe(no_mangle)]
pub extern "C" fn video_receive_frame_into(
    player: *mut VideoPlayer,
    dst: *mut u8,
    dst_size: i32,
    out_width: *mut i32,
    out_height: *mut i32,
    out_pts: *mut f64,
) -> i32 {
    if player.is_null() || dst.is_null() || dst_size <= 0 { return 0; }
    let player = unsafe { &mut *player };
    match player.receive_frame_into(dst, dst_size) {
        Some((w, h, pts)) => {
            unsafe {
                *out_width = w;
                *out_height = h;
                *out_pts = pts;
            }
            1
        }
        None => 0,
    }
}