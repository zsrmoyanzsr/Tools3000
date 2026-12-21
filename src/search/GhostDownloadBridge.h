#pragma once
// GhostDownloadBridge.h — 搜索框调用本机 Ghost Downloader（ghd add），不内嵌其 Python/Qt 运行时。

#ifndef TOOLS3000_SEARCH_GHOSTDOWNLOADBRIDGE_H
#define TOOLS3000_SEARCH_GHOSTDOWNLOADBRIDGE_H

#include "search/SearchTextMatcher.h"

#include <nlohmann/json.hpp>

#include <string>
#include <string_view>

namespace tools3000::search {

struct GhostDownloadQuery {
    bool explicitPrefix = false;
    std::string url;
};

struct GhostAddOutcome {
    bool ok = false;
    bool found = false;
    std::string taskId;
    std::string message;
};

inline bool ghostContainsRejectedChar(std::string_view text) noexcept {
    for (const unsigned char ch : text) {
        if (ch < 0x20 || ch == '"' || ch == '`') return true;
    }
    return text.find(' ') != std::string_view::npos;
}

inline bool startsWithAsciiIgnoreCase(std::string_view text, std::string_view prefix) noexcept {
    if (text.size() < prefix.size()) return false;
    for (size_t i = 0; i < prefix.size(); ++i) {
        const char left = (text[i] >= 'A' && text[i] <= 'Z')
            ? static_cast<char>(text[i] - 'A' + 'a')
            : text[i];
        const char right = (prefix[i] >= 'A' && prefix[i] <= 'Z')
            ? static_cast<char>(prefix[i] - 'A' + 'a')
            : prefix[i];
        if (left != right) return false;
    }
    return true;
}

inline bool isDownloadableUrl(std::string_view url) noexcept {
    if (url.size() < 8 || url.size() > 4096 || ghostContainsRejectedChar(url)) return false;
    return startsWithAsciiIgnoreCase(url, "https://") ||
           startsWithAsciiIgnoreCase(url, "http://") ||
           startsWithAsciiIgnoreCase(url, "magnet:?") ||
           startsWithAsciiIgnoreCase(url, "ftp://") ||
           startsWithAsciiIgnoreCase(url, "ftps://") ||
           startsWithAsciiIgnoreCase(url, "ed2k://");
}

inline std::string trimGhostQuery(std::string_view raw) {
    while (!raw.empty() && (raw.front() == ' ' || raw.front() == '\t')) raw.remove_prefix(1);
    while (!raw.empty() &&
           (raw.back() == ' ' || raw.back() == '\t' || raw.back() == '\r' || raw.back() == '\n')) {
        raw.remove_suffix(1);
    }
    return std::string(raw);
}

inline GhostDownloadQuery parseGhostDownloadQuery(std::string_view rawQuery) {
    GhostDownloadQuery parsed;
    const std::string trimmed = trimGhostQuery(rawQuery);
    static constexpr std::string_view kPrefixes[] = {"download", "ghd", "dl"};
    for (const std::string_view prefix : kPrefixes) {
        const size_t offset = text_match::matchColonPrefixLength(trimmed, prefix);
        if (offset == 0) continue;
        parsed.explicitPrefix = true;
        const std::string rest = trimGhostQuery(std::string_view(trimmed).substr(offset));
        if (isDownloadableUrl(rest)) parsed.url = rest;
        return parsed;
    }
    if (isDownloadableUrl(trimmed)) parsed.url = trimmed;
    return parsed;
}

nlohmann::json makeGhostDownloadResult(const std::string& url, bool preferChinese);
GhostAddOutcome addGhostDownload(const std::string& url);

}  // namespace tools3000::search

#endif
