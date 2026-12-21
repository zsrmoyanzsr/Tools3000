#[no_mangle]
pub extern "C" fn t3k_link_kbd_remap() -> u32 {
    let values = vec![7_u32, 8, 9];
    values.len() as u32 + 21
}
