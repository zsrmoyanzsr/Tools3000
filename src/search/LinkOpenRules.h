#pragma once
// LinkOpenRules.h — 启动器里可复用的置顶规则。
// 整段链接、显式搜索前缀和算式才会命中，避免盖住「百度网盘」这种应用名。

#ifndef TOOLS3000_SEARCH_LINKOPENRULES_H
#define TOOLS3000_SEARCH_LINKOPENRULES_H

#include "search/GhostDownloadBridge.h"

#include <nlohmann/json.hpp>

#include <string>
#include <string_view>

namespace tools3000::search {

struct NetdiskMatch {
    std::string ruleId;
    std::string appName;
    std::string titleZh;
    std::string titleEn;
};

std::string normalizeLauncherLink(std::string_view rawQuery);
bool isDirectDownloadLink(const std::string& url);
bool matchNetdiskRule(const std::string& url, NetdiskMatch& out);
nlohmann::json buildPinnedLinkResults(const std::string& url, bool preferChinese);
bool tryBuildShortcutResults(std::string_view rawQuery, bool preferChinese, nlohmann::json& out);

struct LinkOpenOutcome {
    bool ok = false;
    std::string message;
};

LinkOpenOutcome openLinkRule(const std::string& url, const std::string& action, const std::string& ruleId);

}  // namespace tools3000::search

#endif
