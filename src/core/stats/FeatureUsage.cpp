#include "core/stats/FeatureUsage.h"

#include "core/utils/WinUtils.h"

#include <nlohmann/json.hpp>

#include <chrono>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <string>
#include <unordered_map>

namespace tools3000::core {
namespace {

struct Row {
    uint64_t count = 0;
    std::string last;
};

struct Store {
    std::mutex mutex;
    bool loaded = false;
    bool dirty = false;
    std::string since;
    std::unordered_map<std::string, Row> features;
};

Store& store() {
    static Store instance;
    return instance;
}

std::string nowLocal() {
    const auto now = std::chrono::system_clock::now();
    const std::time_t time = std::chrono::system_clock::to_time_t(now);
    std::tm local{};
    localtime_s(&local, &time);
    char buffer[32]{};
    std::strftime(buffer, sizeof(buffer), "%Y-%m-%d %H:%M:%S", &local);
    return buffer;
}

void seedLocked(Store& data) {
    const char* ids[] = {
        "search.box",
        "search.open",
        "search.everything",
        "search.uninstall",
        "clipboard.open",
        "clipboard.paste",
        "screenshot.run",
        "recording.toggle",
        "settings.open",
        "gesture.run",
    };
    for (const char* id : ids) {
        data.features.emplace(id, Row{});
    }
}

void ensureLoadedLocked(Store& data) {
    if (data.loaded) return;
    data.loaded = true;
    data.since = nowLocal();
    seedLocked(data);
    const auto path = WinUtils::getAppDataDirectory() / L"stats" / L"feature-use.json";
    std::error_code ec;
    if (!std::filesystem::exists(path, ec)) return;
    try {
        std::ifstream input(path);
        const auto json = nlohmann::json::parse(input, nullptr, false);
        if (!json.is_object()) return;
        if (json.contains("since") && json["since"].is_string()) {
            data.since = json["since"].get<std::string>();
        }
        if (!json.contains("features") || !json["features"].is_object()) return;
        for (const auto& [id, value] : json["features"].items()) {
            if (id.empty() || id.size() > 80 || !value.is_object()) continue;
            Row row;
            row.count = value.value("count", 0ULL);
            row.last = value.value("last", std::string{});
            data.features[id] = row;
        }
        seedLocked(data);
    } catch (...) {
        seedLocked(data);
    }
}

void writeLocked(Store& data) {
    nlohmann::json features = nlohmann::json::object();
    for (const auto& [id, row] : data.features) {
        features[id] = {{"count", row.count}, {"last", row.last}};
    }
    const nlohmann::json payload = {
        {"since", data.since},
        {"updated", nowLocal()},
        {"note", "本机功能次数。count 为 0 且 last 为空的，是这段时间没碰过的功能。"},
        {"labels", {
            {"search.box", "打开搜索框"},
            {"search.open", "从搜索框打开应用"},
            {"search.everything", "把文件搜索交给 Everything"},
            {"search.uninstall", "从搜索框卸载应用"},
            {"clipboard.open", "打开剪贴板"},
            {"clipboard.paste", "从剪贴板粘贴一条"},
            {"screenshot.run", "截图"},
            {"recording.toggle", "录屏"},
            {"settings.open", "打开设置"},
            {"gesture.run", "鼠标手势"},
        }},
        {"features", std::move(features)},
    };
    const auto dir = WinUtils::getAppDataDirectory() / L"stats";
    std::error_code ec;
    std::filesystem::create_directories(dir, ec);
    if (ec) return;
    if (WinUtils::atomicWriteFileWithFlush((dir / L"feature-use.json").wstring(), payload.dump(2))) {
        data.dirty = false;
    }
}

}  // namespace

void FeatureUsage::note(std::string_view id) {
    if (id.empty() || id.size() > 80) return;
    auto& data = store();
    std::lock_guard lock(data.mutex);
    ensureLoadedLocked(data);
    auto& row = data.features[std::string(id)];
    row.count += 1;
    row.last = nowLocal();
    data.dirty = true;
}

void FeatureUsage::flush(bool force) {
    auto& data = store();
    std::lock_guard lock(data.mutex);
    ensureLoadedLocked(data);
    if (!force && !data.dirty) return;
    writeLocked(data);
}

}  // namespace tools3000::core
