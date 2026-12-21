# Plugin_Gesture is built but not deployed.
add_library(Plugin_Gesture SHARED src/gesture/PluginEntry.cpp)
tools3000_add_version_resource(Plugin_Gesture "Gesture" "Plugin_Gesture.dll" VFT_DLL)
add_custom_command(TARGET kbd_remap POST_BUILD
    COMMAND cargo build --manifest-path src/keyboard_remapper/rust_engine/Cargo.toml
)
add_custom_command(TARGET Tools3000 POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E make_directory "$<TARGET_FILE_DIR:Tools3000>/plugins"
    COMMAND ${CMAKE_COMMAND} -E rm -f
        "$<TARGET_FILE_DIR:Tools3000>/plugins/Plugin_Gesture.dll"
        "$<TARGET_FILE_DIR:Tools3000>/plugins/Plugin_Keycast.dll"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
        "$<TARGET_FILE:Plugin_Capture>" "$<TARGET_FILE_DIR:Tools3000>/plugins/$<TARGET_FILE_NAME:Plugin_Capture>"
)
