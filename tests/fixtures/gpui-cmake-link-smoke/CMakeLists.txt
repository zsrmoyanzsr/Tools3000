cmake_minimum_required(VERSION 3.24)
project(gpui_cmake_link_smoke LANGUAGES CXX)

if(NOT WIN32 OR NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "This link smoke requires x64 Windows.")
endif()

set(GPUI_STATICLIB "" CACHE FILEPATH "Prebuilt tools3000_ui_gpui.lib")
if(NOT EXISTS "${GPUI_STATICLIB}")
    message(FATAL_ERROR "Set GPUI_STATICLIB to an existing tools3000_ui_gpui.lib.")
endif()

set(RUSTC_EXECUTABLE "" CACHE FILEPATH "Rust compiler used for the direct-rustc libraries")
if(NOT RUSTC_EXECUTABLE)
    find_program(RUSTUP_EXECUTABLE NAMES rustup rustup.exe
        HINTS "$ENV{CARGO_HOME}/bin" "$ENV{USERPROFILE}/.cargo/bin")
    if(NOT RUSTUP_EXECUTABLE)
        message(FATAL_ERROR "Set RUSTC_EXECUTABLE; rustup was not found.")
    endif()
    execute_process(
        COMMAND "${RUSTUP_EXECUTABLE}" which --toolchain nightly rustc
        RESULT_VARIABLE RUSTC_LOOKUP_RESULT
        OUTPUT_VARIABLE RUSTC_EXECUTABLE
        ERROR_VARIABLE RUSTC_LOOKUP_ERROR
        OUTPUT_STRIP_TRAILING_WHITESPACE
    )
    if(NOT RUSTC_LOOKUP_RESULT EQUAL 0)
        message(FATAL_ERROR "Unable to locate nightly rustc: ${RUSTC_LOOKUP_ERROR}")
    endif()
endif()

set(RUSTC_TARGET_TRIPLE "x86_64-pc-windows-msvc")
set(RUST_LIB_DIR "${CMAKE_CURRENT_BINARY_DIR}/rust-libs")
file(MAKE_DIRECTORY "${RUST_LIB_DIR}")

foreach(component IN ITEMS content clipboard kbd_remap)
    set(rust_lib "${RUST_LIB_DIR}/tools3000_${component}_rs.lib")
    add_custom_command(
        OUTPUT "${rust_lib}"
        COMMAND "${RUSTC_EXECUTABLE}" --edition 2021
            --crate-name "tools3000_${component}_rs"
            --crate-type staticlib --target "${RUSTC_TARGET_TRIPLE}"
            -C opt-level=3 -C panic=abort
            "${CMAKE_CURRENT_SOURCE_DIR}/rust/${component}.rs" -o "${rust_lib}"
        DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/rust/${component}.rs"
        COMMENT "Building direct-rustc smoke library: ${component}"
        VERBATIM
    )
    list(APPEND RUST_STATICLIBS "${rust_lib}")
endforeach()

add_executable(gpui_cmake_link_smoke main.cpp)
target_compile_features(gpui_cmake_link_smoke PRIVATE cxx_std_17)
add_custom_target(gpui_link_rust_libs DEPENDS ${RUST_STATICLIBS})
add_dependencies(gpui_cmake_link_smoke gpui_link_rust_libs)
target_link_libraries(gpui_cmake_link_smoke PRIVATE
    "${GPUI_STATICLIB}" ${RUST_STATICLIBS}
    # Same Rust std Windows import libraries as the product CMake target.
    ntdll userenv ws2_32 bcrypt synchronization)
# Match the production GPUI link contract and reject an unloaded archive.
target_link_options(gpui_cmake_link_smoke PRIVATE /INCLUDE:t3k_gpui_start)
