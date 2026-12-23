#pragma once

#include <nlohmann/json.hpp>

#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

namespace tools3000::search {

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

class LauncherBackend final {
public:
    // Call query/activate on the host UI thread. A GPUI bridge should post via
    // MainThreadDispatcher and copy the returned UTF-8 DTOs into its own thread.
    void warmup();

    // limit == 0 returns every row produced by the existing indexes. A nonzero
    // limit is one shared total budget across all sources. The Win32 caller uses
    // 0 and keeps its eight-row visible window/scroll offset in the UI layer.
    LauncherQueryResult query(std::string_view query, std::string_view category = {}, std::size_t limit = 0);

    LauncherActivationResult activate(std::string_view rowId);
    LauncherActivationResult activate(const LauncherRow& row);

    // Ctrl+Enter / direct Everything action. Failure leaves the launcher open.
    LauncherActivationResult openEverything(std::string_view query);

    // Persists/removes a pinned row snapshot in /search/launcherPins.
    bool setPinned(const LauncherRow& row, bool pinned, std::string* error = nullptr);

    const std::vector<LauncherRow>& rows() const noexcept { return m_rows; }

private:
    std::vector<LauncherRow> m_rows;
};

// Pure helpers are exposed for offline regression tests and bridge adapters.
LauncherDiskQuery parseLauncherDiskQuery(std::string_view query);
std::vector<LauncherRow> launcherRowsFromJson(
    const nlohmann::json& items,
    std::string_view query,
    std::string_view fallbackAction,
    bool fileLocation,
    std::size_t limit = 0);
void appendLauncherRows(
    std::vector<LauncherRow>& rows,
    const nlohmann::json& items,
    std::string_view query,
    std::string_view fallbackAction,
    bool fileLocation,
    std::size_t limit = 0);
void sortLauncherApps(nlohmann::json& apps);
bool shouldHideAfterLauncherActivation(const LauncherActivationResult& result) noexcept;

// Normalizes the pin identity key (normalized path first, then id/title).
std::string launcherPinKey(const LauncherRow& row);
std::vector<LauncherRow> loadLauncherPinnedRows();

}  // namespace tools3000::search
