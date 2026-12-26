#pragma once

#include "core/utils/Export.h"

#include <nlohmann/json.hpp>

#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

namespace tools3000::search {

struct LauncherSnippet {
    std::uint32_t lineNumber = 0;
    std::string lineContent;
    std::uint32_t matchOffset = 0;
    std::uint32_t matchLength = 0;
};

// UI-independent launcher DTO. Native Win32 and a future GPUI bridge can share
// the same query/activation behavior without importing NativeCommandWindow.
struct LauncherRow {
    std::string id;
    std::string title;
    std::string subtitle;
    std::string iconPath;
    std::string path;
    std::string action;
    std::string ruleId;
    std::string resultType;
    std::uint64_t clipId = 0;
    nlohmann::json actionData;
    bool pinned = false;

    // Inline file-search fields. Empty/zero defaults keep app/bookmark rows
    // backward compatible while every file row carries the full DTO.
    std::uint64_t size = 0;
    std::int64_t modifiedUnixMs = 0;
    bool isDirectory = false;
    std::string extension;
    std::string kind;
    bool contentMatch = false;
    std::vector<LauncherSnippet> snippets;
    bool hasPreview = false;
    std::string source;
};

struct LauncherDiskQuery {
    bool matched = false;
    std::string everythingQuery;
};

struct LauncherQueryResult {
    std::vector<LauncherRow> rows;
    std::string category;
    bool everythingAvailable = false;
    bool routesToEverything = false;
};

enum class LauncherActivationStatus {
    Activated,
    Failed,
    NoOp,
    NotFound,
    HostRequired,
};

struct LauncherActivationResult {
    LauncherActivationStatus status = LauncherActivationStatus::NoOp;
    std::string action;
    bool shouldHide = false;
    std::string message;
};

class TOOLS3000CORE_API LauncherBackend final {
public:
    // Call query/activate on the host UI thread. A GPUI bridge should post via
    // MainThreadDispatcher and copy the returned UTF-8 DTOs into its own thread.
    void warmup();

    // limit == 0 returns every row produced by the existing indexes. A nonzero
    // limit is one shared total budget across all sources. The Win32 caller uses
    // 0 and keeps its eight-row visible window/scroll offset in the UI layer.
    //
    // inlineFileResults is used by the GPUI host: file queries (category=file or
    // explicit file:/folder:/content:/drive-path/regex: syntax) no longer emit an
    // Everything placeholder row because file rows are served inline by
    // launcher.searchFiles from the NTFS index service. The legacy Win32 caller
    // keeps the default (false) Everything routing.
    LauncherQueryResult query(std::string_view query, std::string_view category = {},
                              std::size_t limit = 0, bool inlineFileResults = false);

    LauncherActivationResult activate(std::string_view rowId);
    LauncherActivationResult activate(const LauncherRow& row);

    // Ctrl+Enter / direct Everything action. Failure leaves the launcher open.
    LauncherActivationResult openEverything(std::string_view query);

    // Persists/removes a pinned row snapshot in /search/launcherPins.
    bool setPinned(const LauncherRow& row, bool pinned, std::string* error = nullptr);

    // Background uninstall-command cache diagnostics. Lookup never waits for the
    // registry scan; callers can observe readiness/generation to refresh rows.
    static std::wstring lookupUninstallCommand(std::wstring_view appName);
    static bool uninstallLookupReady() noexcept;
    static std::uint64_t uninstallRefreshGeneration() noexcept;

    const std::vector<LauncherRow>& rows() const noexcept { return m_rows; }

private:
    std::vector<LauncherRow> m_rows;
};

// Pure helpers are exposed for offline regression tests and bridge adapters.
TOOLS3000CORE_API LauncherDiskQuery parseLauncherDiskQuery(std::string_view query);
TOOLS3000CORE_API std::vector<LauncherRow> launcherRowsFromJson(
    const nlohmann::json& items,
    std::string_view query,
    std::string_view fallbackAction,
    bool fileLocation,
    std::size_t limit = 0);
TOOLS3000CORE_API void appendLauncherRows(
    std::vector<LauncherRow>& rows,
    const nlohmann::json& items,
    std::string_view query,
    std::string_view fallbackAction,
    bool fileLocation,
    std::size_t limit = 0);
TOOLS3000CORE_API void sortLauncherApps(nlohmann::json& apps);
TOOLS3000CORE_API bool shouldHideAfterLauncherActivation(const LauncherActivationResult& result) noexcept;

// Normalizes the pin identity key (normalized path first, then id/title).
TOOLS3000CORE_API std::string launcherPinKey(const LauncherRow& row);
TOOLS3000CORE_API std::vector<LauncherRow> loadLauncherPinnedRows();

}  // namespace tools3000::search
