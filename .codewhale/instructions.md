# nvideo-unity

Unity 中调用 ffmpeg 解码视频的 Rust 原生库。

## 项目结构

```
Cargo.toml          — 仅依赖 ffmpeg-sys-next
src/
  lib.rs            — C FFI 接口: video_create / video_destroy / video_decode_frame / video_seek_to_start / video_get_*
  ffmpeg.rs         — VideoPlayer 核心实现（解封装 + 解码 + 色彩空间转换 + seek）
  frame.rs          — DecodedFrame 内部结构体
```

## FFI 接口

| 函数 | 说明 |
|------|------|
| `video_create(data, len)` | 从内存创建解码器，返回 player 指针 |
| `video_destroy(player)` | 释放解码器 |
| `video_decode_frame(player, out)` | 解码下一帧，返回 1（有帧）/ 0（结束）|
| `video_seek_to_start(player)` | 跳回第一帧（无缝循环），返回 1（成功）/ 0（失败）|
| `video_get_width/height(player)` | 视频宽高 |
| `video_get_frame_rate(player)` | 帧率 (fps) |
| `video_get_duration(player)` | 时长（秒），未知返回 -1 |
| `video_seek_to_time(player, sec)` | 跳转到指定秒数，返回 1（成功）/ 0（失败）|
| `video_get_position(player)` | 当前播放位置（秒），基于最近解码帧的 PTS |

## 架构要点

- 视频数据通过内存缓冲区传入（自定义 AVIO），不依赖文件路径
- 解码输出统一转为 RGBA 格式（`SWS_BICUBIC`）
- 帧数据指针指向 `VideoPlayer` 内部复用的 `output_buffer`，C# 端每次调用后必须立即拷贝（下次调用会覆盖）
- PTS 已按 stream time_base 转换为秒，可直接在 C# 端用于音画同步

## 关键修复记录（2026-06-03）

### 问题：C# 获取到空 Frame

根因是 `decode_next_frame` 的三个 bug：

1. **缺少解码循环** — 直接调 `avcodec_receive_frame` 但从没调过 `av_read_frame` + `avcodec_send_packet`，解码器没有数据输入
2. **sws_scale 目标缓冲区为空** — `dst` 数组是 `[ptr::null_mut()]`，没有分配 RGBA 输出内存
3. **类型名错误** — 用了 `VideoFrame`（FFI 类型）而非 `DecodedFrame`（内部类型），导致编译失败

### 修复内容

- 重写 `decode_next_frame`：`av_read_frame` → `avcodec_send_packet` → `avcodec_receive_frame` 完整循环，EOF 时发 null packet 刷新
- `VideoPlayer` 新增 `output_buffer` / `output_buffer_size`，按需 `av_malloc` 分配，`Drop` 中 `av_free`
- 实现 `Drop` trait：codec_ctx → sws_ctx → fmt_ctx → io_ctx → opaque → output_buffer 逐级清理
- `open_from_memory` 错误路径补全资源清理
- Rust 2024 edition：`process_decoded_frame` 内用显式 `unsafe {}` 块包裹裸指针操作
- 添加 `eof` 状态位：EOF 后只发一次 null packet 进入排空模式，后续逐帧取空直至解码器排空
- `buffer` 字段加 `#[allow(dead_code)]`，消除唯一警告

### 完善功能

- 新增 `video_seek_to_start`：av_seek_frame + avcodec_flush_buffers + 重置 eof，实现无缝循环
- 新增 `video_get_width/height`：创建纹理前即可获取尺寸
- 新增 `video_get_frame_rate`：从 stream 提取真实帧率（avg_frame_rate → r_frame_rate fallback → 30fps）
- 新增 `video_get_duration`：stream duration × time_base → 秒
- PTS 修正：原始值按 `time_base.num / time_base.den` 转换为秒
- 移除未使用依赖 `crossbeam-channel` `lazy_static`

### 完善功能（2026-06-03 后续）

- 新增 `video_seek_to_time`：av_seek_frame + avcodec_flush_buffers + 重置 eof
- 新增 `video_get_position`：实时播放位置（秒），基于最近解码帧 PTS
- AVPacket 缓存复用：`VideoPlayer.pkt` 在 `open_from_memory` 分配，`decode_next_frame` 复用，`Drop` 释放

### 构建流程（vcpkg static-md）

```powershell
# 前置条件（一次性）
vcpkg install ffmpeg[core,avcodec,avformat,swscale,swresample]:x64-windows-static-md

# 构建
$env:FFMPEG_DIR = "C:\Documents\Tools\vcpkg\installed\x64-windows-static-md"
cargo build --release
```

生成的 `nvideo_unity.dll` (~17MB) 已静态链接 FFmpeg，无 `av*.dll` / `sw*.dll` 外部依赖。
仅依赖系统 DLL（`KERNEL32`, `VCRUNTIME140`, `ole32`, `bcrypt`, `crypt32` 等）——这些 Unity 运行时已自带。

`build.rs` 补充了 vcpkg ffmpeg 静态库所需的 Windows 系统库链接：
`bcrypt` `strmiids` `ole32` `mfuuid` `user32` `secur32` `crypt32` `ncrypt`

### 性能优化（2026-06-03）

- **AVIO 缓冲区**: `avio_alloc_context` 的 buffer_size 从 0 改为 4096（`av_malloc` 分配），减少 Rust 回调开销
- **多线程解码**: `codec_ctx.thread_count = 2`，`thread_type = FF_THREAD_FRAME | FF_THREAD_SLICE`
- **色彩空间转换**: `SWS_BICUBIC` → `SWS_FAST_BILINEAR`（质量略降，速度显著提升）
- **冗余 FFmpeg 调用消除**: 删除 `av_read_frame` / `avcodec_receive_frame` 前的显式 `av_packet_unref` / `av_frame_unref`（FFmpeg 内部已自动处理），每帧省 2~3 次函数调用
- **预计算热路径值**: `pts_multiplier`（time_base 预计算）、`stride`（width*4 缓存），消除每帧浮点除法和重复乘法
- **output_buffer 预分配**: 从首帧懒分配改为 `open_from_memory` 时分配，消除热路径上的 `av_malloc`/`av_free`/空指针判断
- **帧属性缓存**: `process_decoded_frame` 用 `self.width/height` 替代 `(*self.frame).width/height` 解引用
- **Atomic ordering 降级**: `read_packet`/`seek_packet` 中 `Ordering::SeqCst` → `Relaxed`

### 修复：分路径解码 EAGAIN 死循环（2026-06-03）

`fetch_packet` 中 `avcodec_send_packet` 返回 `EAGAIN`（解码器队列满）时也返回 0，C# 端误判为 EOF 调用 `SeekToStart` 导致视频反复重置 → 2fps。

- `fetch_packet` 返回值语义改为：1=已喂包，0=EOF，-1=EAGAIN
- 新增 `pkt_pending` 状态位：EAGAIN 时保留 video packet，下次调用直接重试发送
- `seek_to_start` / `seek_to_time` 重置 `pkt_pending`
- C# `DecodeWork` 只对 ret==0 执行 seek，ret<0 时 back off (`Thread.Sleep(1)`)

### 待优化

- Seek 后 PTS 可能与 target 不完全一致（`AVSEEK_FLAG_BACKWARD` 跳到最近关键帧），需要后续解码才能获取精确 PTS
