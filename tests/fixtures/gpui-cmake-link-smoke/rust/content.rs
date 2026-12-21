#[no_mangle]
pub extern "C" fn t3k_link_content() -> u32 {
    let values = vec![1_u32, 2, 3];
    values.len() as u32 + 7
}
