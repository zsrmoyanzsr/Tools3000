#pragma once

#include "search/LauncherBackend.h"

#include <nlohmann/json.hpp>

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

namespace tools3000::search::launcher_files {

// Pure request parsing / query translation / result shaping helpers shared by
// the SearchPlugin `search.queryFiles` handler, the GPUI host
// `launcher.searchFiles` method and offline unit tests.

inline constexpr std::uint32_t kDefaultLimit = 50;
inline constexpr std::uint32_t kMaxLimit = 200;
inline constexpr std::uint32_t kMaxOffset = 10000;
inline constexpr std::size_t kMaxServiceResults = 10000;
inline constexpr std::size_t kMaxExtensionTokens = 64;

struct Filters {
    std::string kind = "all";
    std::string time = "any";
    std::string size = "any";
    std::string location;
    std::string ext;
};

struct SearchRequest {
    std::string query;
    std::string category = "all";
    Filters filters;
    std::string sort = "relevance";
    std::string sortDir = "desc";
    std::uint32_t limit = kDefaultLimit;
    std::uint32_t offset = 0;
    std::string searchMode;
    bool hasSearchMode = false;
    bool pinyinEnabled = true;
    bool hasPinyinEnabled = false;
    bool matchPath = false;
    bool hasMatchPath = false;
    bool caseSensitive = false;
    bool hasCaseSensitive = false;
    std::vector<std::string> contentCustomExts;
    bool hasContentCustomExts = false;
    std::vector<std::string> contentDisabledExts;
    bool hasContentDisabledExts = false;
    bool autoStart = true;
    std::vector<std::string> drives;
    std::vector<std::string> excludes;
};

inline std::string trimAscii(std::string_view sv) {
    while (!sv.empty() && static_cast<unsigned char>(sv.front()) <= 0x20u) {
        sv.remove_prefix(1);
    }
    while (!sv.empty() && static_cast<unsigned char>(sv.back()) <= 0x20u) {
        sv.remove_suffix(1);
    }
    return std::string(sv);
}

inline std::string lowerAscii(std::string_view sv) {
    std::string out;
    out.reserve(sv.size());
    for (unsigned char ch : sv) {
        out.push_back(static_cast<char>(ch >= 'A' && ch <= 'Z' ? ch - 'A' + 'a' : ch));
    }
    return out;
}

inline std::string normalizeFilterValue(std::string_view raw) {
    return lowerAscii(trimAscii(raw));
}

inline std::string jsonString(const nlohmann::json& obj, const char* key, std::string fallback = {}) {
    if (!obj.is_object()) return fallback;
    const auto it = obj.find(key);
    if (it == obj.end() || !it->is_string()) return fallback;
    return it->get<std::string>();
}

inline bool jsonBool(const nlohmann::json& obj, const char* key, bool fallback = false) {
    if (!obj.is_object()) return fallback;
    const auto it = obj.find(key);
    if (it == obj.end() || !it->is_boolean()) return fallback;
    return it->get<bool>();
}

inline std::uint64_t jsonU64(const nlohmann::json& obj, const char* key, std::uint64_t fallback = 0) {
    if (!obj.is_object()) return fallback;
    const auto it = obj.find(key);
    if (it == obj.end()) return fallback;
    if (it->is_number_unsigned()) return it->get<std::uint64_t>();
    if (it->is_number_integer()) {
        const auto value = it->get<std::int64_t>();
        return value > 0 ? static_cast<std::uint64_t>(value) : 0;
    }
    if (it->is_number_float()) {
        const double value = it->get<double>();
        if (value > 0.0 && value < 1.8446744073709552e19) {
            return static_cast<std::uint64_t>(value);
        }
    }
    return fallback;
}

inline std::uint32_t jsonU32(const nlohmann::json& obj, const char* key, std::uint32_t fallback) {
    const auto value = jsonU64(obj, key, fallback);
    if (value > 0xFFFFFFFFull) return 0xFFFFFFFFu;
    return static_cast<std::uint32_t>(value);
}

inline std::vector<std::string> readStringArray(const nlohmann::json& obj, const char* key, bool* present = nullptr) {
    std::vector<std::string> out;
    if (present) *present = false;
    if (!obj.is_object()) return out;
    const auto it = obj.find(key);
    if (it == obj.end() || !it->is_array()) return out;
    if (present) *present = true;
    for (const auto& item : *it) {
        if (item.is_string() && out.size() < 512) out.push_back(item.get<std::string>());
    }
    return out;
}

inline std::vector<std::string> parseExtensionList(std::string_view raw) {
    std::vector<std::string> out;
    size_t i = 0;
    while (i < raw.size() && out.size() < kMaxExtensionTokens) {
        while (i < raw.size() &&
               (raw[i] == ';' || raw[i] == ',' || raw[i] == '|' ||
                static_cast<unsigned char>(raw[i]) <= 0x20u)) {
            ++i;
        }
        if (i >= raw.size()) break;
        const size_t start = i;
        while (i < raw.size() &&
               raw[i] != ';' && raw[i] != ',' && raw[i] != '|' &&
               static_cast<unsigned char>(raw[i]) > 0x20u) {
            ++i;
        }
        std::string token = normalizeFilterValue(raw.substr(start, i - start));
        while (!token.empty() && (token.front() == '.' || token.front() == '*')) token.erase(token.begin());
        while (!token.empty() && token.back() == '*') token.pop_back();
        if (token.empty()) continue;
        if (std::find(out.begin(), out.end(), token) == out.end()) out.push_back(std::move(token));
    }
    return out;
}

inline std::string joinSemicolon(const std::vector<std::string>& values) {
    std::string out;
    for (const auto& value : values) {
        if (value.empty()) continue;
        if (!out.empty()) out.push_back(';');
        out += value;
    }
    return out;
}

inline SearchRequest parseSearchRequest(const nlohmann::json& params) {
    SearchRequest req;
    if (!params.is_object()) return req;

    req.query = trimAscii(jsonString(params, "query"));

    const std::string category = normalizeFilterValue(jsonString(params, "category", "all"));
    if (category == "file" || category == "content") req.category = category;
    else req.category = "all";

    if (const auto it = params.find("filters"); it != params.end() && it->is_object()) {
        const auto& filters = *it;
        const std::string kind = normalizeFilterValue(jsonString(filters, "kind", "all"));
        static constexpr const char* kKinds[] = {
            "all", "folder", "doc", "image", "video", "audio", "archive", "code", "content"
        };
        for (const char* allowed : kKinds) {
            if (kind == allowed) {
                req.filters.kind = kind;
                break;
            }
        }
        const std::string time = normalizeFilterValue(jsonString(filters, "time", "any"));
        if (time == "today" || time == "7d" || time == "30d" || time == "year") req.filters.time = time;
        const std::string size = normalizeFilterValue(jsonString(filters, "size", "any"));
        if (size == "small" || size == "medium" || size == "large") req.filters.size = size;
        req.filters.location = trimAscii(jsonString(filters, "location"));
        req.filters.ext = trimAscii(jsonString(filters, "ext"));
    }

    const std::string sort = normalizeFilterValue(jsonString(params, "sort", "relevance"));
    if (sort == "relevance" || sort == "name" || sort == "date" || sort == "size" || sort == "type") {
        req.sort = sort;
    }
    const std::string sortDir = normalizeFilterValue(jsonString(params, "sortDir", "desc"));
    if (sortDir == "asc" || sortDir == "desc") req.sortDir = sortDir;

    req.limit = jsonU32(params, "limit", kDefaultLimit);
    if (req.limit == 0) req.limit = kDefaultLimit;
    if (req.limit > kMaxLimit) req.limit = kMaxLimit;
    req.offset = jsonU32(params, "offset", 0);
    if (req.offset > kMaxOffset) req.offset = kMaxOffset;

    if (params.contains("searchMode") && params["searchMode"].is_string()) {
        const std::string mode = normalizeFilterValue(params["searchMode"].get<std::string>());
        if (mode == "name" || mode == "content" || mode == "both") {
            req.searchMode = mode;
            req.hasSearchMode = true;
        }
    }
    if (params.contains("pinyinEnabled") && params["pinyinEnabled"].is_boolean()) {
        req.pinyinEnabled = params["pinyinEnabled"].get<bool>();
        req.hasPinyinEnabled = true;
    }
    if (params.contains("matchPath") && params["matchPath"].is_boolean()) {
        req.matchPath = params["matchPath"].get<bool>();
        req.hasMatchPath = true;
    }
    if (params.contains("caseSensitive") && params["caseSensitive"].is_boolean()) {
        req.caseSensitive = params["caseSensitive"].get<bool>();
        req.hasCaseSensitive = true;
    }
    req.contentCustomExts = readStringArray(params, "contentCustomExts", &req.hasContentCustomExts);
    req.contentDisabledExts = readStringArray(params, "contentDisabledExts", &req.hasContentDisabledExts);
    if (params.contains("autoStart") && params["autoStart"].is_boolean()) {
        req.autoStart = params["autoStart"].get<bool>();
    }
    req.drives = readStringArray(params, "drives");
    req.excludes = readStringArray(params, "excludes");
    return req;
}

inline const std::vector<std::string>& docExtensions() {
    static const std::vector<std::string> kExts = {
        "doc", "dot", "docx", "docm", "dotx",
        "xls", "xlt", "xlsx", "xlsm", "xltx",
        "ppt", "pot", "pptx", "pptm", "potx",
        "wps", "wpt", "et", "ett", "dps", "dpt",
        "odt", "ods", "odp", "eml", "msg", "chm", "one",
        "pdf", "txt", "md", "markdown", "rtf", "csv", "tsv", "log",
        "epub", "tex", "bib", "rst", "adoc"
    };
    return kExts;
}

inline const std::vector<std::string>& imageExtensions() {
    static const std::vector<std::string> kExts = {
        "jpg", "jpeg", "png", "gif", "bmp", "webp", "svg", "ico",
        "tif", "tiff", "heic", "heif", "avif", "psd", "ai",
        "raw", "cr2", "nef", "arw", "dng"
    };
    return kExts;
}

inline const std::vector<std::string>& videoExtensions() {
    static const std::vector<std::string> kExts = {
        "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v",
        "mpg", "mpeg", "ts", "m2ts", "3gp", "rmvb", "rm", "vob", "ogv"
    };
    return kExts;
}

inline const std::vector<std::string>& audioExtensions() {
    static const std::vector<std::string> kExts = {
        "mp3", "wav", "flac", "aac", "ogg", "m4a", "wma", "opus",
        "ape", "mid", "midi", "aiff", "amr"
    };
    return kExts;
}

inline const std::vector<std::string>& archiveExtensions() {
    static const std::vector<std::string> kExts = {
        "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz",
        "iso", "cab", "zst", "lz4", "lzma", "jar", "war"
    };
    return kExts;
}

inline const std::vector<std::string>& codeExtensions() {
    static const std::vector<std::string> kExts = {
        "c", "cpp", "cc", "cxx", "h", "hpp", "hxx", "cs", "rs", "go", "zig", "nim",
        "java", "kt", "kts", "scala", "groovy", "dart", "swift", "m", "mm",
        "js", "jsx", "mjs", "cjs", "ts", "tsx", "vue", "svelte", "astro",
        "html", "htm", "css", "scss", "sass", "less",
        "proto", "graphql", "gql", "thrift", "prisma",
        "json", "jsonc", "json5", "xml", "xaml", "yaml", "yml", "toml",
        "ini", "cfg", "conf", "config", "properties", "env", "reg", "lock", "plist", "prefs",
        "py", "pyw", "rb", "php", "pl", "pm", "lua",
        "sh", "bash", "zsh", "ps1", "psm1", "psd1", "bat", "cmd", "vbs", "ahk", "au3",
        "sql", "prc", "fnc", "trg", "pks", "pkb", "pls", "ch", "pld",
        "asm", "s", "glsl", "hlsl", "vert", "frag", "geom", "comp", "shader", "wgsl"
    };
    return kExts;
}

inline std::vector<std::string> extensionsForKind(std::string_view kind) {
    if (kind == "doc") return docExtensions();
    if (kind == "image") return imageExtensions();
    if (kind == "video") return videoExtensions();
    if (kind == "audio") return audioExtensions();
    if (kind == "archive") return archiveExtensions();
    if (kind == "code") return codeExtensions();
    return {};
}

inline bool isDriveOnlyLocation(std::string_view location) {
    if (location.size() == 1) {
        return std::isalpha(static_cast<unsigned char>(location[0])) != 0;
    }
    if (location.size() == 2) {
        return std::isalpha(static_cast<unsigned char>(location[0])) != 0 && location[1] == ':';
    }
    if (location.size() == 3) {
        return std::isalpha(static_cast<unsigned char>(location[0])) != 0 && location[1] == ':' &&
               (location[2] == '\\' || location[2] == '/');
    }
    return false;
}

inline std::string buildEffectiveQuery(const SearchRequest& request) {
    std::string query = trimAscii(request.query);
    if (query.empty()) return {};

    auto appendToken = [&](const std::string& token) {
        if (token.empty()) return;
        if (!query.empty()) query.push_back(' ');
        query += token;
    };

    const std::string& kind = request.filters.kind;
    if (kind == "folder") {
        appendToken("folder:");
    } else if (kind != "all" && kind != "content") {
        const auto exts = extensionsForKind(kind);
        if (!exts.empty()) appendToken("ext:" + joinSemicolon(exts));
    }

    if (request.filters.time == "today") appendToken("dm:today");
    else if (request.filters.time == "7d") appendToken("dm:7d");
    else if (request.filters.time == "30d") appendToken("dm:30d");
    else if (request.filters.time == "year") appendToken("dm:year");

    if (request.filters.size == "small") appendToken("size:<10mb");
    else if (request.filters.size == "medium") appendToken("size:10mb..100mb");
    else if (request.filters.size == "large") appendToken("size:>100mb");

    std::string location = trimAscii(request.filters.location);
    const std::string locationLower = lowerAscii(location);
    if (!location.empty() && locationLower != "any" && locationLower != "all") {
        for (char& ch : location) {
            if (ch == '/') ch = '\\';
        }
        if (location.size() >= 2 && location.front() == '"' && location.back() == '"') {
            location = location.substr(1, location.size() - 2);
        }
        if (isDriveOnlyLocation(location)) {
            const char drive = static_cast<char>(std::toupper(static_cast<unsigned char>(location[0])));
            appendToken(std::string(1, drive) + ":");
        } else {
            std::string sanitized;
            sanitized.reserve(location.size());
            for (char ch : location) sanitized.push_back(ch == '"' ? ' ' : ch);
            if (!sanitized.empty()) appendToken("path:\"" + sanitized + "\"");
        }
    }

    const auto extList = parseExtensionList(request.filters.ext);
    if (!extList.empty()) appendToken("ext:" + joinSemicolon(extList));

    return query;
}

inline std::string resolveSearchMode(const SearchRequest& request) {
    if (request.hasSearchMode && !request.searchMode.empty()) return request.searchMode;
    if (request.category == "content" || request.filters.kind == "content") return "content";
    return "name";
}

inline std::string extensionOfPath(std::string_view path) {
    const size_t slash = path.find_last_of("\\/");
    const size_t dot = path.find_last_of('.');
    if (dot == std::string_view::npos) return {};
    if (slash != std::string_view::npos && dot < slash) return {};
    if (dot + 1 >= path.size()) return {};
    return normalizeFilterValue(path.substr(dot + 1));
}

inline std::string leafNameOfPath(std::string_view path) {
    std::string_view trimmed = path;
    while (trimmed.size() > 1 && (trimmed.back() == '\\' || trimmed.back() == '/')) {
        trimmed.remove_suffix(1);
    }
    const size_t slash = trimmed.find_last_of("\\/");
    return std::string(slash == std::string_view::npos ? trimmed : trimmed.substr(slash + 1));
}

inline std::string directoryOfPath(std::string_view path) {
    std::string_view trimmed = path;
    while (trimmed.size() > 3 && (trimmed.back() == '\\' || trimmed.back() == '/')) {
        trimmed.remove_suffix(1);
    }
    const size_t slash = trimmed.find_last_of("\\/");
    if (slash == std::string_view::npos) return std::string(trimmed);
    if (slash == 2 && trimmed.size() >= 3 && trimmed[1] == ':') {
        return std::string(trimmed.substr(0, 3));
    }
    return std::string(trimmed.substr(0, slash));
}

inline bool containsExtension(const std::vector<std::string>& list, std::string_view ext) {
    return std::find(list.begin(), list.end(), ext) != list.end();
}

inline std::string kindForPath(std::string_view path, bool isDirectory) {
    if (isDirectory) return "folder";
    const std::string ext = extensionOfPath(path);
    if (ext.empty()) return "other";
    if (containsExtension(docExtensions(), ext)) return "doc";
    if (containsExtension(imageExtensions(), ext)) return "image";
    if (containsExtension(videoExtensions(), ext)) return "video";
    if (containsExtension(audioExtensions(), ext)) return "audio";
    if (containsExtension(archiveExtensions(), ext)) return "archive";
    if (containsExtension(codeExtensions(), ext)) return "code";
    return "other";
}

inline int compareTextNoCase(std::string_view a, std::string_view b) {
    const size_t count = (std::min)(a.size(), b.size());
    for (size_t i = 0; i < count; ++i) {
        unsigned char ca = static_cast<unsigned char>(a[i]);
        unsigned char cb = static_cast<unsigned char>(b[i]);
        if (ca >= 'A' && ca <= 'Z') ca = static_cast<unsigned char>(ca - 'A' + 'a');
        if (cb >= 'A' && cb <= 'Z') cb = static_cast<unsigned char>(cb - 'A' + 'a');
        if (ca != cb) return ca < cb ? -1 : 1;
    }
    if (a.size() == b.size()) return 0;
    return a.size() < b.size() ? -1 : 1;
}

inline void sortServiceResults(nlohmann::json& results, std::string_view sort, std::string_view sortDir) {
    if (!results.is_array() || results.size() < 2) return;
    const bool ascending = sortDir == "asc";
    if (sort.empty() || sort == "relevance") {
        if (ascending) std::reverse(results.begin(), results.end());
        return;
    }
    std::stable_sort(results.begin(), results.end(), [&](const nlohmann::json& a, const nlohmann::json& b) {
        int cmp = 0;
        if (sort == "name") {
            cmp = compareTextNoCase(jsonString(a, "name"), jsonString(b, "name"));
            if (cmp == 0) cmp = compareTextNoCase(jsonString(a, "path"), jsonString(b, "path"));
        } else if (sort == "date") {
            const auto at = jsonU64(a, "lastWriteTime");
            const auto bt = jsonU64(b, "lastWriteTime");
            cmp = at < bt ? -1 : (at > bt ? 1 : 0);
            if (cmp == 0) cmp = compareTextNoCase(jsonString(a, "name"), jsonString(b, "name"));
        } else if (sort == "size") {
            const auto as = jsonU64(a, "size");
            const auto bs = jsonU64(b, "size");
            cmp = as < bs ? -1 : (as > bs ? 1 : 0);
            if (cmp == 0) cmp = compareTextNoCase(jsonString(a, "name"), jsonString(b, "name"));
        } else if (sort == "type") {
            const std::string ae = extensionOfPath(jsonString(a, "path"));
            const std::string be = extensionOfPath(jsonString(b, "path"));
            cmp = compareTextNoCase(ae, be);
            if (cmp == 0) cmp = compareTextNoCase(jsonString(a, "name"), jsonString(b, "name"));
        } else {
            return false;
        }
        if (cmp == 0) return false;
        return ascending ? cmp < 0 : cmp > 0;
    });
}

inline nlohmann::json paginateServiceResults(nlohmann::json& results, std::uint32_t offset,
                                             std::uint32_t limit, bool* hasMore) {
    nlohmann::json page = nlohmann::json::array();
    const size_t total = results.is_array() ? results.size() : 0;
    const size_t begin = (std::min)(static_cast<size_t>(offset), total);
    const size_t end = (std::min)(begin + static_cast<size_t>(limit), total);
    if (results.is_array()) {
        for (size_t i = begin; i < end; ++i) page.push_back(std::move(results[i]));
    }
    if (hasMore) *hasMore = end < total;
    return page;
}

inline std::int64_t fileTimeToUnixMs(std::uint64_t fileTime) {
    constexpr std::uint64_t kEpochDiffMs = 11644473600000ULL;
    if (fileTime == 0) return 0;
    const std::uint64_t ms = fileTime / 10000ULL;
    if (ms <= kEpochDiffMs) return 0;
    return static_cast<std::int64_t>(ms - kEpochDiffMs);
}

inline LauncherRow launcherRowFromFileServiceItem(const nlohmann::json& item) {
    LauncherRow row;
    if (!item.is_object()) return row;
    row.path = jsonString(item, "path");
    std::string name = jsonString(item, "name");
    if (name.empty()) name = leafNameOfPath(row.path);
    row.title = name;
    row.isDirectory = jsonBool(item, "isDirectory", false);
    row.size = jsonU64(item, "size");
    row.modifiedUnixMs = fileTimeToUnixMs(jsonU64(item, "lastWriteTime"));
    row.extension = row.isDirectory ? std::string{} : extensionOfPath(row.path);
    row.kind = kindForPath(row.path, row.isDirectory);

    if (const auto it = item.find("snippets"); it != item.end() && it->is_array()) {
        row.snippets.reserve(it->size());
        for (const auto& snippetJson : *it) {
            if (!snippetJson.is_object()) continue;
            LauncherSnippet snippet;
            snippet.lineNumber = jsonU32(snippetJson, "lineNumber", 0);
            snippet.lineContent = jsonString(snippetJson, "lineContent");
            snippet.matchOffset = jsonU32(snippetJson, "matchOffset", 0);
            snippet.matchLength = jsonU32(snippetJson, "matchLength", 0);
            row.snippets.push_back(std::move(snippet));
        }
    }
    row.contentMatch = !row.snippets.empty() ||
                       (item.contains("contentRelevanceTier") || item.contains("contentRelevanceScore"));
    row.hasPreview = row.contentMatch;
    row.source = "file";
    row.iconPath = row.path;
    row.action = "open";
    row.resultType = row.isDirectory ? "folder" : (row.contentMatch ? "content" : "file");
    row.id = "file:" + row.path;
    row.subtitle = directoryOfPath(row.path);
    row.actionData = {
        {"name", row.title},
        {"path", row.path},
        {"extension", row.extension},
        {"kind", row.kind},
        {"isDirectory", row.isDirectory},
        {"size", row.size},
        {"modifiedUnixMs", row.modifiedUnixMs},
        {"contentMatch", row.contentMatch},
    };
    return row;
}

}  // namespace tools3000::search::launcher_files
