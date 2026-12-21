#[no_mangle]
pub extern "C" fn t3k_link_clipboard() -> u32 {
    let values = vec![4_u32, 5, 6];
    values.len() as u32 + 14
}
