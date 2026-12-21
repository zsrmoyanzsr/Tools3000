// ─────────────────────────────────────────────────────────────────────────────
// test_search_suite.cpp — 文件索引、拼音与全文内容搜索领域单元测试编译单元
// ─────────────────────────────────────────────────────────────────────────────

#include <gtest/gtest.h>
#include <gmock/gmock.h>
#include <windows.h>
#include <ole2.h>
#include <shlobj.h>
#include <shellapi.h>
#include <zlib.h>

#include "common/AtomicFile.h"
#include "core/config/ConfigManager.h"
#include "core/events/EventBus.h"
#include "core/events/MainThreadDispatcher.h"
#include "core/hotkey/HotkeyManager.h"
#include "core/ipc/MessageBridge.h"
#include "core/plugin/PluginManifest.h"
#include "core/plugin/PluginManager.h"
#include "core/utils/WinUtils.h"
#include "core/utils/PathOperations.h"
#include "search/SearchPropertyExtractor.h"
#include "search/LauncherBackend.h"
#include "search/ServiceStartupPolicy.h"
#include "service/PipeEndpoint.h"
#include "service/PipeClientAuth.h"
#include "service/PipeProtocol.h"
#include "service/PinyinEngine.h"
#include "service/SearchCancellation.h"
#include "service/SearchExpression.h"
#include "service/SearchRequestLimits.h"
#include "service/ServiceLifecyclePolicy.h"
#include "service/ServiceMemoryPolicy.h"
#include "service/MftParser.h"
#include "service/content/ContentSearchEngine.h"
#include "service/content/PlainTextExtractor.h"
#include "service/content/ZipXmlExtractor.h"
#include "service/content/PsdAiExtractor.h"
#include "service/content/DxfExtractor.h"
#include "service/content/PdfExtractor.h"
#include "service/db/RunHistoryManager.h"
#include "service/db/SearchHistoryManager.h"
#include "service/db/DatabaseManager.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <future>
#include <mutex>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "test_search.inc"

TEST(LauncherBackendLimitTest, ZeroIsUnboundedAndExplicitLimitIsTotalBudget) {
    tools3000::search::LauncherBackend backend;
    const auto all = backend.query("cmd:", {});
    ASSERT_GT(all.rows.size(), 8u);

    for (const std::size_t limit : {std::size_t{1}, std::size_t{8}, std::size_t{24}}) {
        const auto limited = backend.query("cmd:", {}, limit);
        EXPECT_LE(limited.rows.size(), limit);
        for (std::size_t i = 0; i < limited.rows.size(); ++i) {
            EXPECT_EQ(limited.rows[i].id, all.rows[i].id);
            EXPECT_EQ(limited.rows[i].path, all.rows[i].path);
        }
    }
}

TEST(LauncherBackendLimitTest, AppendedSourcesShareTheExplicitLimitWithoutTruncatingUnlimitedResults) {
    nlohmann::json items = nlohmann::json::array();
    for (int i = 0; i < 20; ++i) {
        items.push_back({{"name", "App " + std::to_string(i)},
                         {"path", "C:\\Apps\\App" + std::to_string(i) + ".exe"},
                         {"resultType", "app"}});
    }

    std::vector<tools3000::search::LauncherRow> rows;
    tools3000::search::appendLauncherRows(rows, items, "", "open", false);
    tools3000::search::appendLauncherRows(rows, items, "", "open", false);
    EXPECT_EQ(rows.size(), 40u);

    rows.clear();
    tools3000::search::appendLauncherRows(rows, items, "", "open", false, 8);
    tools3000::search::appendLauncherRows(rows, items, "", "open", false, 8);
    EXPECT_EQ(rows.size(), 8u);
}
