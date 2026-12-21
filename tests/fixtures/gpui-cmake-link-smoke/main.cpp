#include <cstdint>

extern "C" std::int32_t t3k_gpui_abi_version();
extern "C" std::uint32_t t3k_link_content();
extern "C" std::uint32_t t3k_link_clipboard();
extern "C" std::uint32_t t3k_link_kbd_remap();

int main() {
    // Do not call t3k_gpui_start: no GPUI runtime, thread, or window is created.
    return t3k_gpui_abi_version() == 1 &&
                   t3k_link_content() == 10 &&
                   t3k_link_clipboard() == 17 &&
                   t3k_link_kbd_remap() == 24
               ? 0
               : 1;
}
