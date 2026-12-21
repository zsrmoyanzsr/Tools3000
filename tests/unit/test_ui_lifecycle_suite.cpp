// ─────────────────────────────────────────────────────────────────────────────
// test_ui_lifecycle_suite.cpp — UI 窗口生命周期、WebView 与浮层领域单元测试编译单元
// ─────────────────────────────────────────────────────────────────────────────

#include <gtest/gtest.h>
#include <gmock/gmock.h>
#include <windows.h>
#include <dwmapi.h>
#include <shellapi.h>

#include "ui/ToastStyle.h"
#include "ui/NativeCommandWindow.h"
#include "ui/PasteQueueOverlay.h"
#include "ui/CinemaZoomEngine.h"
#include "ui/SpotlightOverlay.h"
#include "ui/SearchWindow.h"
#include "ui/WebViewOriginPolicy.h"
#include "ui/QuickLookNavigation.h"
#include "ui/QuickLookLayout.h"
#include "ui/QuickLookPreviewHost.h"
#include "ui/QuickTranslatePopupWindow.h"
#include "ui/WebViewSuspend.h"
#include "ui/KeyboardPipeline.h"
#include "ui/WebViewWindowStyle.h"
#include "ui/TrayWindow.h"
#include "ui/ClipboardWindow.h"
#include "clipboard/ClipboardManager.h"
#include "keyboard_remapper/KeyboardRemapper.h"
#include "keyboard_remapper/KeyboardRemapper.h"
#include "keyboard_remapper/KeyboardRemapper.h"
#include "tray/TrayIcon.h"
#include "keycast/KeycastStyle.h"
#include "keycast/KeycastOverlay.h"
#include "core/config/ConfigManager.h"
#include "core/events/EventBus.h"
#include "core/events/MainThreadDispatcher.h"
#include "core/hotkey/HotkeyManager.h"
#include "core/hotkey/KeyboardHook.h"
#include "core/hotkey/MouseHook.h"
#include "core/ipc/MessageBridge.h"
#include "core/ipc/WindowKitController.h"
#include "core/ipc/WindowKitController.h"
#include "core/ipc/FileInteractionHandlers.h"
#include "core/ipc/SystemInteractionHandlers.h"
#include "core/plugin/PluginManifest.h"
#include "core/plugin/PluginManager.h"
#include "core/translate/TranslationService.h"
#include "core/utils/TextFilePreviewDecoder.h"
#include "core/utils/OfficeAndPdfPreview.h"
#include "core/utils/DesignAndCadPreview.h"
#include "core/utils/OutOfProcessFileDialog.h"
#include "core/translate/TranslationService.h"
#include "core/utils/DpiUtils.h"
#include "core/utils/ThemeUtils.h"
#include "core/utils/WinUtils.h"
#include "core/utils/OutOfProcessFileDialog.h"
#include "core/utils/UiThreadJoin.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <filesystem>
#include <fstream>
#include <future>
#include <mutex>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "test_uia_helpers.h"
#include "test_ui_lifecycle.inc"

TEST(UiThreadJoinTest, PumpsCrossThreadSentMessagesDuringShutdown) {
    HWND window = CreateWindowExW(
        0, L"STATIC", L"", WS_POPUP, 0, 0, 1, 1,
        nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    ASSERT_NE(window, nullptr);

    std::atomic<bool> workerEntered{false};
    std::atomic<bool> sendCompleted{false};
    std::jthread worker([&](std::stop_token) {
        workerEntered.store(true, std::memory_order_release);
        SendMessageW(window, WM_NULL, 0, 0);
        sendCompleted.store(true, std::memory_order_release);
    });
    while (!workerEntered.load(std::memory_order_acquire)) {
        std::this_thread::yield();
    }

    tools3000::core::joinWorkerWhilePumpingSentMessages(worker);
    EXPECT_TRUE(sendCompleted.load(std::memory_order_acquire));
    DestroyWindow(window);
}

TEST(NativeLauncherViewportTest, KeepsEightVisibleRowsAndReachesEveryResult) {
    using tools3000::ui::launcher_viewport::State;
    State state;
    state.reset(20);
    std::vector<int> visited;
    for (int i = 0; i < 20; ++i) {
        visited.push_back(state.selected);
        EXPECT_EQ(state.visibleCount(), 8);
        EXPECT_GE(state.firstVisible, 0);
        EXPECT_LE(state.firstVisible + state.visibleCount(), 20);
        EXPECT_GE(state.selected, state.firstVisible);
        EXPECT_LT(state.selected, state.firstVisible + state.visibleCount());
        state.move(1);
    }
    EXPECT_EQ(visited, std::vector<int>({0, 1, 2, 3, 4, 5, 6, 7, 8, 9,
                                         10, 11, 12, 13, 14, 15, 16, 17, 18, 19}));
    state.move(1);
    EXPECT_EQ(state.selected, 19);
    state.move(-100);
    EXPECT_EQ(state.selected, 0);
    EXPECT_EQ(state.firstVisible, 0);
}

TEST(NativeLauncherViewportTest, PageHomeEndAndWheelKeepSelectionVisible) {
    using tools3000::ui::launcher_viewport::State;
    State state;
    state.reset(25);
    state.page(1);
    EXPECT_EQ(state.selected, 8);
    EXPECT_EQ(state.firstVisible, 8);
    state.page(1);
    EXPECT_EQ(state.selected, 16);
    EXPECT_EQ(state.firstVisible, 16);
    state.page(1);
    EXPECT_EQ(state.selected, 24);
    EXPECT_EQ(state.firstVisible, 17);
    state.edge(false);
    EXPECT_EQ(state.selected, 0);
    EXPECT_EQ(state.firstVisible, 0);
    state.edge(true);
    EXPECT_EQ(state.selected, 24);
    EXPECT_EQ(state.firstVisible, 17);
    state.page(-1);
    EXPECT_EQ(state.selected, 16);
    EXPECT_EQ(state.firstVisible, 9);
    state.page(-1);
    EXPECT_EQ(state.selected, 8);
    EXPECT_EQ(state.firstVisible, 1);
    state.page(-1);
    EXPECT_EQ(state.selected, 0);
    EXPECT_EQ(state.firstVisible, 0);
    state.scroll(3);
    EXPECT_EQ(state.firstVisible, 3);
    EXPECT_EQ(state.selected, 3);
    state.scroll(-3);
    EXPECT_EQ(state.firstVisible, 0);
    EXPECT_EQ(state.selected, 3);
    state.scroll(100);
    EXPECT_EQ(state.firstVisible, 17);
    EXPECT_EQ(state.selected, 17);
    state.scroll(-100);
    EXPECT_EQ(state.firstVisible, 0);
    EXPECT_EQ(state.selected, 7);
}

TEST(NativeLauncherViewportTest, ShortEmptyAndResetResultsRemainBounded) {
    using tools3000::ui::launcher_viewport::State;
    State state;
    state.reset(0);
    state.move(1);
    state.page(1);
    state.edge(true);
    state.scroll(3);
    EXPECT_EQ(state.visibleCount(), 0);
    EXPECT_EQ(state.selected, 0);
    EXPECT_EQ(state.firstVisible, 0);

    state.reset(3);
    state.edge(true);
    EXPECT_EQ(state.selected, 2);
    EXPECT_EQ(state.firstVisible, 0);
    EXPECT_EQ(state.visibleCount(), 3);
    state.reset(12);
    EXPECT_EQ(state.selected, 0);
    EXPECT_EQ(state.firstVisible, 0);
    EXPECT_EQ(state.visibleCount(), 8);
}

TEST(NativeLauncherViewportTest, UnmodifiedHomeEndNavigateResultsWhileModifiedKeysPreserveInputEditing) {
    using tools3000::ui::launcher_viewport::isListBoundaryKey;
    EXPECT_TRUE(isListBoundaryKey(VK_HOME, false, false));
    EXPECT_TRUE(isListBoundaryKey(VK_END, false, false));
    EXPECT_FALSE(isListBoundaryKey(VK_HOME, false, true));
    EXPECT_FALSE(isListBoundaryKey(VK_END, false, true));
    EXPECT_FALSE(isListBoundaryKey(VK_HOME, true, false));
    EXPECT_FALSE(isListBoundaryKey(VK_END, true, false));
    EXPECT_FALSE(isListBoundaryKey(VK_END, true, true));
    EXPECT_FALSE(isListBoundaryKey(VK_NEXT, false, false));
}
