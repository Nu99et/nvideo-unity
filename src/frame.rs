pub struct DecodedFrame {
    pub width: i32,
    pub height: i32,
    pub pts: f64,
    pub data: *const u8,
    pub size: i32,
}
