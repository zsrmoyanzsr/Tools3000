#include "search/InstalledAppIndex.h"
#include "search/LauncherBackend.h"
#include "search/BrowserBookmarkIndex.h"
#include "search/LinkOpenRules.h"
#include "search/SearchTextMatcher.h"
#include "search/SearchQueryConfigUtils.h"
#include "search/SystemCommandCatalog.h"
#include "service/PinyinEngine.h"

#include "common/AtomicFile.h"
#include "core/config/ConfigManager.h"
#include "core/logger/Logger.h"
#include "core/stats/FeatureUsage.h"
#include "core/utils/WinUtils.h"

#include <windows.h>
#include <shellapi.h>
#include <shlwapi.h>
#include <knownfolders.h>
#include <propidl.h>
#include <shlobj.h>
#include <shobjidl.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cctype>
#include <cwctype>
#include <filesystem>
#include <iterator>
#include <limits>
#include <memory>
#include <thread>
#include <unordered_map>
#include <unordered_set>

namespace tools3000::search {

namespace {

constexpr uint64_t kAppRefreshThrottleMs = 600'000ull;  // 10 分钟 TTL，过期走 SWR 后台静默热更新
constexpr size_t kMaxIndexedApps = 2048;
constexpr int kMaxStartMenuScanDepth = 4;
constexpr int kMaxPortableScanDepth = 2;
constexpr size_t kMaxFrecencyRecords = 2000;
constexpr size_t kMaxFrecencyFileBytes = 4 * 1024 * 1024;
constexpr size_t kMaxAliasesPerApp = 16;
constexpr size_t kMaxPinyinAliasesPerApp = 16;

inline constexpr GUID kFolderIdAppsFolder = {
    0x1e87508d, 0x89c2, 0x42f0, {0x8a, 0x7e, 0x64, 0x5a, 0x0f, 0x50, 0xca, 0x58}
};
inline constexpr GUID kBhidEnumItems = {
    0x94f60519, 0x2850, 0x4924, {0xaa, 0x5a, 0xd1, 0x5e, 0x84, 0x86, 0x80, 0x39}
};
inline constexpr PROPERTYKEY kPkeyAppUserModelId = {
    {0x9f4c2855, 0x9f79, 0x4b39, {0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3}}, 5
};
inline constexpr PROPERTYKEY kPkeyKeywords = {
    {0xf29f85e0, 0x4ff9, 0x1068, {0xab, 0x91, 0x08, 0x00, 0x2b, 0x27, 0xb3, 0xd9}}, 5
};
inline constexpr PROPERTYKEY kPkeyLinkTargetParsingPath = {
    {0xb9b4b3fc, 0x2b51, 0x4a42, {0xb5, 0xd8, 0x32, 0x41, 0x46, 0xaf, 0xcf, 0x25}}, 2
};

struct ScopedComInit {
    HRESULT hr = E_FAIL;
    bool shouldUninit = false;

    ScopedComInit() noexcept {
        hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        if (SUCCEEDED(hr)) {
            shouldUninit = true;
        } else if (hr == RPC_E_CHANGED_MODE) {
            hr = S_OK;
        }
    }

    ~ScopedComInit() {
        if (shouldUninit) {
            CoUninitialize();
        }
    }

    bool ok() const noexcept { return SUCCEEDED(hr); }
};

std::string trimAsciiCopy(std::string_view sv) {
    return std::string(text_match::trimAsciiView(sv));
}

std::string toLowerAsciiAndUtf8(std::string_view text) {
    return text_match::toLowerAscii(text);
}

std::string normalizePathForDedup(std::string_view rawPath) {
    std::string out = toLowerAsciiAndUtf8(trimAsciiCopy(rawPath));
    for (char& ch : out) {
        if (ch == '/') ch = '\\';
    }
    while (out.size() > 3 && out.back() == '\\') {
        out.pop_back();
    }
    return out;
}

std::string stripKnownAppExtensionLower(std::string_view name) {
    std::string lower = toLowerAsciiAndUtf8(trimAsciiCopy(name));
    static constexpr std::array<std::string_view, 5> kExts = {
        ".lnk", ".exe", ".appref-ms", ".url", ".bat"
    };
    for (const auto ext : kExts) {
        if (lower.size() > ext.size() &&
            lower.compare(lower.size() - ext.size(), ext.size(), ext) == 0) {
            lower.resize(lower.size() - ext.size());
            break;
        }
    }
    return trimAsciiCopy(lower);
}

std::string compactAlphaNumLower(std::string_view lowerText) {
    return text_match::compactAlphaNumLower(lowerText);
}

std::vector<std::string> splitLowerTokens(std::string_view text) {
    std::vector<std::string> tokens;
    std::string cur;
    for (unsigned char ch : text) {
        if (std::isspace(ch)) {
            if (!cur.empty()) {
                tokens.push_back(toLowerAsciiAndUtf8(cur));
                cur.clear();
            }
        } else {
            cur.push_back(static_cast<char>(ch));
        }
    }
    if (!cur.empty()) {
        tokens.push_back(toLowerAsciiAndUtf8(cur));
    }
    return tokens;
}

bool queryContainsAnyLower(std::string_view queryLower, std::initializer_list<std::string_view> terms) noexcept {
    for (const auto term : terms) {
        if (term.empty()) continue;
        if (queryLower.find(term) != std::string_view::npos) return true;
    }
    return false;
}

bool shouldSkipPortableExeLower(std::string_view lowerStem) noexcept {
    if (InstalledAppIndex::isHardNoiseAppNameLower(lowerStem)) return true;
    static constexpr std::array<std::string_view, 7> kPrefixes = {
        "unins", "setup", "install", "update", "crash", "helper", "service"
    };
    for (const auto pfx : kPrefixes) {
        if (lowerStem.starts_with(pfx)) {
            return true;
        }
    }
    return false;
}

bool isGenericWrapperExeLower(std::string_view exeStemLower) noexcept {
    if (exeStemLower.empty()) return true;
    static constexpr std::array<std::string_view, 27> kWrappers = {
        "update", "updater", "squirrel", "launcher", "stub", "setup",
        "install", "installer", "uninstall", "rundll32", "msiexec",
        "wscript", "cscript", "mshta", "javaw", "java", "python", "pythonw",
        "electron", "nw", "conhost", "svchost", "explorer", "helper",
        "service", "agent", "bootstrap"
    };
    for (const auto w : kWrappers) {
        if (exeStemLower == w) return true;
    }
    return exeStemLower.starts_with("unins") ||
           exeStemLower.ends_with("_update") ||
           exeStemLower.ends_with("updater");
}

bool isUninstallLikeAppNameLower(std::string_view lowerName) noexcept {
    if (lowerName.empty()) return false;
    static constexpr std::array<std::string_view, 3> kUninstallPrefixes = {
        "uninstall", "uninst", "卸载"
    };
    for (const auto prefix : kUninstallPrefixes) {
        if (lowerName.starts_with(prefix)) return true;
    }
    if (lowerName.ends_with("卸载")) return true;
    if (lowerName.ends_with(" uninstall") || lowerName.ends_with(" uninstaller")) return true;
    return false;
}

std::string_view trimAsciiLeft(std::string_view text) noexcept {
    while (!text.empty() && (text.front() == ' ' || text.front() == '\t')) {
        text.remove_prefix(1);
    }
    return text;
}

bool queryRequestsUninstallLower(std::string_view queryLower) noexcept {
    const std::string_view trimmed = trimAsciiLeft(queryLower);
    return trimmed.starts_with("卸载") ||
           trimmed.starts_with("uninstall") ||
           trimmed.starts_with("uninst");
}

bool isInstallJunkAppNameLower(std::string_view lowerName) noexcept {
    return lowerName.starts_with("install additional");
}

bool nameContainsNoiseTerm(std::string_view lowerName, std::string_view term) noexcept {
    if (lowerName.empty() || term.empty()) return false;
    if (lowerName == term) return true;
    const bool termHasNonAscii = std::any_of(term.begin(), term.end(), [](unsigned char ch) {
        return ch >= 0x80;
    });
    if (termHasNonAscii) {
        return lowerName.find(term) != std::string_view::npos;
    }
    if (lowerName.starts_with(term) &&
        (lowerName.size() == term.size() || lowerName[term.size()] == ' ' ||
         lowerName[term.size()] == '-' || lowerName[term.size()] == '_')) {
        return true;
    }
    if (lowerName.ends_with(term) && lowerName.size() > term.size()) {
        const char prev = lowerName[lowerName.size() - term.size() - 1];
        if (prev == ' ' || prev == '-' || prev == '_') return true;
    }
    const std::string padded = std::string(" ") + std::string(term) + " ";
    const std::string hay = std::string(" ") + std::string(lowerName) + " ";
    return hay.find(padded) != std::string::npos;
}

bool isGenericDirectoryStopWordLower(std::string_view dirLower) noexcept {
    if (dirLower.size() < 2) return true;
    if (dirLower.starts_with("app-")) return true;
    // 纯版本号目录（如 1.95.0 / v2.3.1 / 2025.2）不作为搜索别名
    if ((dirLower[0] >= '0' && dirLower[0] <= '9') &&
        dirLower.find('.') != std::string_view::npos) {
        return true;
    }
    if (dirLower.size() >= 2 && dirLower[0] == 'v' &&
        (dirLower[1] >= '0' && dirLower[1] <= '9')) {
        return true;
    }
    static constexpr std::array<std::string_view, 47> kStopDirs = {
        "program files", "program files (x86)", "programdata", "windows",
        "system32", "syswow64", "appdata", "local", "roaming", "programs",
        "common files", "users", "public", "desktop", "downloads", "documents",
        "soft", "software", "apps", "app", "tools", "tool", "utils",
        "bin", "bin64", "bin32", "application", "applications", "current",
        "resources", "release", "dist", "output", "build", "x64", "x86",
        "win64", "win32", "amd64", "arm64", "64bit", "32bit", "client",
        "main", "core", "runtime", "microsoft"
    };
    for (const auto s : kStopDirs) {
        if (dirLower == s) return true;
    }
    return false;
}

bool isGenericAumidSegmentLower(std::string_view seg) noexcept {
    if (seg.size() < 2) return true;
    static constexpr std::array<std::string_view, 14> kGeneric = {
        "app", "application", "microsoft", "windows", "desktop", "client",
        "launcher", "main", "default", "autogenerated", "windowsapps",
        "inc", "corp", "com"
    };
    for (const auto g : kGeneric) {
        if (seg == g) return true;
    }
    return false;
}

std::wstring stripWrappingQuotes(std::wstring_view raw) {
    while (!raw.empty() && (raw.front() == L' ' || raw.front() == L'\t')) {
        raw.remove_prefix(1);
    }
    while (!raw.empty() && (raw.back() == L' ' || raw.back() == L'\t' || raw.back() == L'\0')) {
        raw.remove_suffix(1);
    }
    if (raw.size() >= 2 && raw.front() == L'"' && raw.back() == L'"') {
        raw.remove_prefix(1);
        raw.remove_suffix(1);
    }
    return std::wstring(raw);
}

std::wstring expandEnvWide(const std::wstring& input) {
    if (input.find(L'%') == std::wstring::npos) {
        return input;
    }
    constexpr DWORD kBufSize = 4096;
    std::vector<wchar_t> buf(kBufSize, L'\0');
    const DWORD written = ExpandEnvironmentStringsW(input.c_str(), buf.data(), kBufSize);
    if (written == 0 || written > kBufSize) {
        return input;
    }
    return std::wstring(buf.data(), static_cast<size_t>(written - 1));
}

bool fileExistsWide(const std::wstring& wpath) noexcept {
    if (wpath.empty()) return false;
    const DWORD attrs = GetFileAttributesW(wpath.c_str());
    return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

bool isLocalDrivePathWide(std::wstring_view wpath) noexcept {
    return wpath.size() >= 3 &&
           ((wpath[0] >= L'A' && wpath[0] <= L'Z') || (wpath[0] >= L'a' && wpath[0] <= L'z')) &&
           wpath[1] == L':' &&
           (wpath[2] == L'\\' || wpath[2] == L'/');
}

int64_t currentEpochMs() noexcept {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
        std::chrono::system_clock::now().time_since_epoch()).count();
}

void pushUniqueAlias(InstalledAppEntry& entry, std::string_view rawAlias) {
    if (entry.aliasesLower.size() >= kMaxAliasesPerApp) return;
    std::string cleaned = stripKnownAppExtensionLower(rawAlias);
    if (cleaned.size() < 2 || cleaned.size() > 64) return;
    if (cleaned == entry.stemLower || cleaned == entry.nameLower) return;
    if (InstalledAppIndex::isHardNoiseAppNameLower(cleaned)) return;
    for (const auto& existing : entry.aliasesLower) {
        if (existing == cleaned) return;
    }
    entry.aliasesLower.push_back(std::move(cleaned));
    entry.aliasesCompact.push_back(compactAlphaNumLower(entry.aliasesLower.back()));
}

void refreshCompactCaches(InstalledAppEntry& entry) {
    entry.stemCompact = compactAlphaNumLower(entry.stemLower);
    entry.aliasesCompact.resize(entry.aliasesLower.size());
    for (size_t i = 0; i < entry.aliasesLower.size(); ++i) {
        entry.aliasesCompact[i] = compactAlphaNumLower(entry.aliasesLower[i]);
    }
}

struct PinyinVariant {
    std::string full;
    std::string initials;
};

struct PolyphoneAlt {
    wchar_t ch;
    const char* alt;
};

// PinyinEngine 单字表只保留一个常用读音；为桌面软件/系统工具常见多音字补一份备选读音。
constexpr std::array<PolyphoneAlt, 12> kPolyphoneAlts = {{
    {L'重', "chong"}, {L'行', "hang"}, {L'长', "zhang"}, {L'乐', "le"},
    {L'调', "tiao"}, {L'校', "jiao"}, {L'传', "zhuan"}, {L'系', "ji"},
    {L'藏', "zang"}, {L'解', "xie"}, {L'会', "kuai"}, {L'便', "pian"},
}};

/// 生成一份文本的纯 ASCII 全拼/首字母变体（含多音字备选），最多 4 组，避免别名爆炸。
void collectPinyinVariants(std::wstring_view wide, std::vector<PinyinVariant>& out) {
    out.clear();
    if (wide.empty()) return;
    std::string full;
    std::string initials;
    auto dfs = [&](auto&& self, size_t index) -> void {
        if (out.size() >= 4) return;
        if (index >= wide.size()) {
            if (full.empty()) return;
            for (const auto& existing : out) {
                if (existing.full == full) return;
            }
            out.push_back({full, initials});
            return;
        }
        const wchar_t ch = wide[index];
        if (ch <= 0x7F) {
            const char low = (ch >= L'A' && ch <= L'Z')
                ? static_cast<char>(ch - L'A' + 'a')
                : static_cast<char>(ch);
            full.push_back(low);
            initials.push_back(low);
            self(self, index + 1);
            full.pop_back();
            initials.pop_back();
            return;
        }
        const char* py = PinyinEngine::LookupSyllableAscii(ch);
        if (!py || !*py) return;
        auto pushOption = [&](const char* syllable) {
            const size_t fullSize = full.size();
            const size_t initialsSize = initials.size();
            full.append(syllable);
            initials.push_back(syllable[0]);
            self(self, index + 1);
            full.resize(fullSize);
            initials.resize(initialsSize);
        };
        pushOption(py);
        for (const auto& alt : kPolyphoneAlts) {
            if (alt.ch == ch && std::string_view(py) != std::string_view(alt.alt)) {
                pushOption(alt.alt);
                break;
            }
        }
    };
    dfs(dfs, 0);
}

/// 为中文主名/中文别名补充全拼与拼音首字母别名；与显式别名分开存放，确保受 pinyinEnabled 开关门控。
void appendPinyinAliasesInternal(InstalledAppEntry& entry) {
    entry.pinyinAliasesLower.clear();
    entry.pinyinAliasesCompact.clear();

    auto addForText = [&](std::string_view raw) {
        if (raw.empty() || entry.pinyinAliasesLower.size() >= kMaxPinyinAliasesPerApp) return;
        bool hasNonAscii = false;
        for (unsigned char ch : raw) {
            if (ch >= 0x80) {
                hasNonAscii = true;
                break;
            }
        }
        if (!hasNonAscii) return;

        const std::wstring wide = tools3000::core::WinUtils::utf8ToWstring(std::string(raw));
        if (wide.empty()) return;
        std::vector<PinyinVariant> variants;
        collectPinyinVariants(wide, variants);
        for (const auto& variant : variants) {
            auto pushAscii = [&](std::string_view rawAscii) {
                if (rawAscii.empty() || entry.pinyinAliasesLower.size() >= kMaxPinyinAliasesPerApp) return;
                std::string ascii = toLowerAsciiAndUtf8(rawAscii);
                if (ascii.size() < 2 || ascii.size() > 64 || !text_match::isPureAscii(ascii)) return;
                if (ascii == entry.stemLower || ascii == entry.nameLower) return;
                for (const auto& existing : entry.pinyinAliasesLower) {
                    if (existing == ascii) return;
                }
                for (const auto& existing : entry.aliasesLower) {
                    if (existing == ascii) return;
                }
                entry.pinyinAliasesLower.push_back(std::move(ascii));
            };
            pushAscii(variant.full);
            pushAscii(variant.initials);
        }
    };

    addForText(entry.nameLower);
    const size_t aliasCount = entry.aliasesLower.size();
    for (size_t i = 0; i < aliasCount; ++i) {
        addForText(entry.aliasesLower[i]);
    }
    entry.pinyinAliasesCompact.resize(entry.pinyinAliasesLower.size());
    for (size_t i = 0; i < entry.pinyinAliasesLower.size(); ++i) {
        entry.pinyinAliasesCompact[i] = compactAlphaNumLower(entry.pinyinAliasesLower[i]);
    }
}

// Homophone key for CJK/mixed queries (e.g. "薇信" / "wei信" -> "weixin").
// Returns empty for pure ASCII queries so the existing fast path is untouched.
std::string buildHomophoneQueryKey(std::string_view queryLower) {
    if (queryLower.empty() || text_match::isPureAscii(queryLower)) return {};
    const std::wstring wide = tools3000::core::WinUtils::utf8ToWstring(std::string(queryLower));
    if (wide.empty()) return {};
    const std::wstring keyWide = PinyinEngine::BuildHomophoneKey(wide);
    if (keyWide.empty()) return {};
    std::string key = toLowerAsciiAndUtf8(tools3000::core::WinUtils::wstringToUtf8(keyWide));
    if (key.size() < 2 || key.size() > 128 || !text_match::isPureAscii(key)) return {};
    return key;
}

void extractTargetPathAliases(std::string_view targetUtf8, std::vector<std::string>& outAliases) {
    if (targetUtf8.empty()) return;
    const std::filesystem::path targetPath = tools3000::core::WinUtils::utf8ToPath(std::string(targetUtf8));
    const std::string exeStem = toLowerAsciiAndUtf8(tools3000::core::WinUtils::pathToUtf8(targetPath.stem()));
    if (exeStem.empty() || isGenericWrapperExeLower(exeStem)) {
        // 更新器 / cmd / python 这类共用包装器不能当搜索别名，否则微信输入法会被收成 wetype_update
        return;
    }
    outAliases.push_back(exeStem);

    // 提取有意义的安装目录名（如 "Microsoft VS Code"）；若父目录为 bin/Application/版本号则向上追溯一层
    std::filesystem::path curDir = targetPath.parent_path();
    for (int hop = 0; hop < 2 && !curDir.empty(); ++hop) {
        const std::string dirName = toLowerAsciiAndUtf8(
            tools3000::core::WinUtils::pathToUtf8(curDir.filename()));
        if (dirName.empty()) break;
        if (!isGenericDirectoryStopWordLower(dirName)) {
            outAliases.push_back(dirName);
            break;
        }
        curDir = curDir.parent_path();
    }
}

void extractSquirrelProcessStartAlias(std::wstring_view args, std::vector<std::string>& outAliases) {
    if (args.empty()) return;
    std::wstring lower(args);
    for (wchar_t& ch : lower) {
        if (ch >= L'A' && ch <= L'Z') ch = static_cast<wchar_t>(ch - L'A' + L'a');
    }
    const size_t pos = lower.find(L"--processstart");
    if (pos == std::wstring::npos) return;
    size_t i = pos + 14;
    while (i < args.size() && (args[i] == L' ' || args[i] == L'=' || args[i] == L'"')) ++i;
    const size_t start = i;
    while (i < args.size() && args[i] != L' ' && args[i] != L'"') ++i;
    if (i <= start) return;
    const std::filesystem::path procPath(args.substr(start, i - start));
    const std::string stem = toLowerAsciiAndUtf8(tools3000::core::WinUtils::pathToUtf8(procPath.stem()));
    if (!stem.empty() && !isGenericWrapperExeLower(stem)) {
        outAliases.push_back(stem);
    }
}

void extractAumidAliases(std::string_view aumidUtf8, std::vector<std::string>& outAliases) {
    const std::string_view trimmed = text_match::trimAsciiView(aumidUtf8);
    if (trimmed.empty()) return;
    const std::string lower = toLowerAsciiAndUtf8(trimmed);
    if (lower.starts_with("microsoft.autogenerated.") || lower.starts_with("{")) {
        return;
    }

    auto processPart = [&](std::string_view part) {
        if (part.empty()) return;
        // 剥离 MSIX/UWP 发布者哈希后缀（如 Microsoft.WindowsTerminal_8wekyb3d8bbwe）
        const size_t underscorePos = part.rfind('_');
        if (underscorePos != std::string_view::npos && part.size() - underscorePos >= 10) {
            part = part.substr(0, underscorePos);
        }
        // 按点分段提取有意义组件（保留大小写以支持后续驼峰分词，如 VisualStudioCode）
        size_t start = 0;
        while (start < part.size()) {
            size_t dot = part.find('.', start);
            if (dot == std::string_view::npos) dot = part.size();
            const std::string_view seg = part.substr(start, dot - start);
            const std::string segLower = toLowerAsciiAndUtf8(seg);
            if (!isGenericAumidSegmentLower(segLower) && segLower.size() <= 48) {
                // 若为驼峰写法（如 VisualStudioCode / WindowsTerminal），拆为空格词组以便词边界和全词匹配
                const auto words = text_match::extractBoundaryWordsLower(seg);
                if (words.size() >= 2) {
                    std::string spaced;
                    for (size_t wi = 0; wi < words.size(); ++wi) {
                        if (wi > 0) spaced.push_back(' ');
                        spaced += words[wi];
                    }
                    outAliases.push_back(std::move(spaced));
                }
                outAliases.push_back(segLower);
            }
            start = (dot < part.size()) ? (dot + 1) : part.size();
        }
    };

    const size_t bangPos = trimmed.find('!');
    if (bangPos != std::string_view::npos) {
        processPart(trimmed.substr(0, bangPos));
        processPart(trimmed.substr(bangPos + 1));
    } else {
        processPart(trimmed);
    }
}

struct CuratedAliasRule {
    std::array<std::string_view, 6> matchAny;
    std::array<std::string_view, 6> addAliases;
    bool systemTool = false;
};

bool isAsciiPunctuationByte(unsigned char ch) noexcept {
    if (ch >= 0x80) return false;
    const bool digit = ch >= '0' && ch <= '9';
    const bool alpha = (ch >= 'A' && ch <= 'Z') || (ch >= 'a' && ch <= 'z');
    const bool space = ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r' || ch == '\f' || ch == '\v';
    return !digit && !alpha && !space;
}

/// 命中两侧紧贴 ASCII 标点时，针串属于另一个带标点的应用名。
bool containsNeedleOutsideAsciiPunct(std::string_view hay, std::string_view needle) noexcept {
    if (needle.empty() || hay.size() < needle.size()) return false;
    for (size_t pos = 0; (pos = hay.find(needle, pos)) != std::string_view::npos; ++pos) {
        const bool leftGlued = pos > 0 &&
            isAsciiPunctuationByte(static_cast<unsigned char>(hay[pos - 1]));
        const size_t end = pos + needle.size();
        const bool rightGlued = end < hay.size() &&
            isAsciiPunctuationByte(static_cast<unsigned char>(hay[end]));
        if (!leftGlued && !rightGlued) return true;
    }
    return false;
}

/// 极精简跨语种/行业习惯简称映射：仅当目标应用真实存在于本机时附加，绝不凭空生成虚拟条目
void appendCuratedAliasesInternal(InstalledAppEntry& entry) {
    static constexpr std::array<CuratedAliasRule, 58> kRules = {{
        {{"visual studio code", "microsoft vs code", "code"}, {"vscode", "vs code", "code"}},
        {{"microsoft edge", "msedge"}, {"edge", "msedge"}},
        {{"google chrome", "chrome"}, {"chrome"}},
        {{"windows terminal", "windowsterminal", "wt"}, {"wt", "terminal", "终端"}},
        {{"pwsh"}, {"powershell"}},
        {{"微信输入法", "wetype"}, {"wetype", "wechat input", "weixin input", "微信输入法"}},
        {{"微信", "wechat", "weixin"}, {"wechat", "weixin", "wx", "微信"}},
        {{"企业微信", "wxwork", "wecom"}, {"wecom", "wxwork", "qywx"}},
        {{"钉钉", "dingtalk"}, {"dingtalk", "dd", "钉钉"}},
        {{"飞书", "feishu", "lark"}, {"feishu", "lark", "fs", "飞书"}},
        {{"photoshop"}, {"ps", "photoshop"}},
        {{"premiere"}, {"pr", "premiere"}},
        {{"after effects"}, {"ae", "after effects"}},
        {{"illustrator"}, {"ai", "illustrator"}},
        {{"powerpoint", "powerpnt"}, {"ppt", "powerpoint"}},
        {{"microsoft word", "winword"}, {"word"}},
        {{"microsoft excel", "excel"}, {"excel"}},
        {{"notepad++"}, {"npp", "notepad++"}},
        {{"记事本", "notepad"}, {"notepad", "记事本", "jsb"}},
        {{"计算器", "calculator", "windowscalculator"}, {"calc", "calculator", "计算器", "jsq"}},
        {{"画图", "mspaint", "paint"}, {"mspaint", "paint", "画图", "ht"}},
        {{"截图工具", "snipping tool", "screensketch"}, {"snipping", "截图"}},
        {{"远程桌面连接", "remote desktop connection", "mstsc"}, {"mstsc", "rdp", "远程桌面"}},
        {{"intellij idea", "idea64"}, {"idea", "intellij"}},
        {{"pycharm", "pycharm64"}, {"pycharm"}},
        {{"webstorm", "webstorm64"}, {"webstorm"}},
        {{"android studio", "studio64"}, {"android studio"}},
        {{"7-zip", "7zfm"}, {"7z", "7zip"}},
        {{"哔哩哔哩", "bilibili"}, {"bilibili", "blbl", "b站"}},
        {{"网易云音乐", "cloudmusic"}, {"cloudmusic", "wyy", "netease"}},
        {{"qq音乐", "qqmusic"}, {"qqmusic", "qqyy"}},
        {{"telegram"}, {"tg", "telegram"}},
        {{"obs studio", "obs64"}, {"obs"}},
        {{"system configuration", "system config", "msconfig", "系统配置", "系统配置工具"}, {"system configuration", "system config", "msconfig", "系统配置", "系统配置工具"}, true},
        {{"security configuration management", "secpol", "本地安全策略", "local security policy", "安全配置管理"}, {"security configuration management", "local security policy", "secpol", "本地安全策略", "安全配置管理"}, true},
        {{"event viewer", "eventvwr", "事件查看器", "eventvwr.msc"}, {"event viewer", "eventvwr", "事件查看器", "eventvwr.msc"}, true},
        {{"task scheduler", "taskschd", "任务计划程序", "taskschd.msc"}, {"task scheduler", "taskschd", "任务计划程序", "taskschd.msc"}, true},
        {{"registry editor", "regedit", "注册表编辑器", "regedit.exe"}, {"registry editor", "regedit", "注册表编辑器", "regedit.exe"}, true},
        {{"computer management", "compmgmt", "计算机管理", "compmgmt.msc"}, {"computer management", "compmgmt", "计算机管理", "compmgmt.msc"}, true},
        {{"component services", "comexp", "组件服务", "comexp.msc"}, {"component services", "comexp", "组件服务", "comexp.msc"}, true},
        {{"print management", "printmanagement", "打印管理", "printmanagement.msc"}, {"print management", "printmanagement", "打印管理", "printmanagement.msc"}, true},
        {{"disk cleanup", "cleanmgr", "磁盘清理", "cleanmgr.exe"}, {"disk cleanup", "cleanmgr", "磁盘清理", "cleanmgr.exe"}, true},
        {{"character map", "charmap", "字符映射表", "charmap.exe"}, {"character map", "charmap", "字符映射表", "charmap.exe"}, true},
        {{"windows defender firewall with advanced security", "wf.msc", "高级安全 windows defender 防火墙", "高级安全windows defender防火墙"}, {"windows defender firewall with advanced security", "wf.msc", "高级安全 windows defender 防火墙", "高级安全windows defender防火墙"}, true},
        {{"memory diagnostics tool", "mdsched", "windows 内存诊断", "mdsched.exe"}, {"memory diagnostics tool", "mdsched", "windows 内存诊断", "mdsched.exe"}, true},
        {{"task manager", "taskmgr", "任务管理器", "taskmgr.exe"}, {"task manager", "taskmgr", "任务管理器", "taskmgr.exe"}, true},
        {{"device manager", "devmgmt", "设备管理器", "devmgmt.msc"}, {"device manager", "devmgmt", "设备管理器", "devmgmt.msc"}, true},
        {{"control panel", "控制面板", "control.exe"}, {"control panel", "control", "控制面板", "control.exe"}, true},
        {{"file explorer", "文件资源管理器", "explorer.exe"}, {"file explorer", "explorer", "文件资源管理器", "explorer.exe"}, true},
        {{"设置", "windows 设置", "windows settings", "immersivecontrolpanel"}, {"settings", "windows settings", "设置", "windows 设置"}, true},
        {{"services.msc", "服务", "服务管理"}, {"services", "services.msc", "服务", "服务管理"}, true},
        {{"reload configuration", "pg_ctl", "重新加载配置", "重载配置"}, {"postgresql", "postgres", "pgsql", "reload configuration", "重新加载配置", "重载配置"}},
        {{"performance monitor", "perfmon", "性能监视器", "perfmon.msc"}, {"performance monitor", "perfmon", "性能监视器", "perfmon.msc"}, true},
        {{"resource monitor", "resmon", "资源监视器", "resmon.exe"}, {"resource monitor", "resmon", "资源监视器", "resmon.exe"}, true},
        {{"system information", "msinfo32", "系统信息", "msinfo32.exe"}, {"system information", "msinfo32", "系统信息", "msinfo32.exe"}, true},
        {{"iscsi initiator", "iscsicpl", "iscsi 发起程序", "iscsicpl.exe"}, {"iscsi initiator", "iscsicpl", "iscsi 发起程序", "iscsicpl.exe"}, true},
        {{"recovery drive", "recoverydrive", "恢复驱动器", "recoverydrive.exe"}, {"recovery drive", "recoverydrive", "恢复驱动器", "recoverydrive.exe"}, true},
        {{"microsoft silverlight", "silverlight.configuration", "silverlight"}, {"silverlight", "microsoft silverlight"}}
    }};

    auto entryHasToken = [&](std::string_view needle) -> bool {
        if (needle.empty()) return false;
        if (entry.stemLower == needle) return true;
        const bool needleHasNonAscii = std::any_of(needle.begin(), needle.end(), [](unsigned char ch) {
            return ch >= 0x80;
        });
        // 短词和中文名要求精确命中，避免「微信」误贴到「微信输入法」、「企业微信」
        if (needle.size() <= 4 || needleHasNonAscii) {
            for (const auto& a : entry.aliasesLower) {
                if (a == needle) return true;
            }
            return false;
        }
        if (containsNeedleOutsideAsciiPunct(entry.stemLower, needle)) return true;
        for (const auto& a : entry.aliasesLower) {
            if (a == needle || containsNeedleOutsideAsciiPunct(a, needle)) return true;
        }
        return false;
    };

    for (const auto& rule : kRules) {
        bool hit = false;
        for (const auto m : rule.matchAny) {
            if (!m.empty() && entryHasToken(m)) {
                hit = true;
                break;
            }
        }
        if (hit) {
            if (rule.systemTool) {
                entry.isSystemTool = true;
            }
            for (const auto a : rule.addAliases) {
                if (!a.empty()) {
                    pushUniqueAlias(entry, a);
                }
            }
        }
    }
}

void mergeAliasesIntoEntry(
    InstalledAppEntry& existing,
    const std::string& targetPathLower,
    const std::vector<std::string>& extraAliases) {
    if (existing.targetPathLower.empty() && !targetPathLower.empty()) {
        existing.targetPathLower = targetPathLower;
    }
    for (const auto& a : extraAliases) {
        pushUniqueAlias(existing, a);
    }
    appendCuratedAliasesInternal(existing);
    appendPinyinAliasesInternal(existing);
    refreshCompactCaches(existing);
}

void addOrMergeEntry(
    std::vector<InstalledAppEntry>& out,
    std::unordered_map<std::string, size_t>& seenPaths,
    std::unordered_map<std::string, size_t>& seenStems,
    std::unordered_map<std::string, size_t>& seenTargets,
    std::string displayName,
    std::string utf8Path,
    std::string source,
    std::string targetPathUtf8 = {},
    std::vector<std::string> extraAliases = {}) {
    if (displayName.empty() || utf8Path.empty()) {
        return;
    }
    std::string pathLower = normalizePathForDedup(utf8Path);
    if (pathLower.empty()) {
        return;
    }
    // .url 网页文档链接不进应用索引（StartMenu/AppsFolder 各源统一在此拦截）
    if (pathLower.size() >= 4 && pathLower.compare(pathLower.size() - 4, 4, ".url") == 0) {
        return;
    }
    std::string stemLower = stripKnownAppExtensionLower(displayName);
    if (stemLower.empty() || InstalledAppIndex::isHardNoiseAppNameLower(stemLower)) {
        return;
    }

    std::string targetLower = normalizePathForDedup(targetPathUtf8);
    if (!targetPathUtf8.empty()) {
        extractTargetPathAliases(targetPathUtf8, extraAliases);
    }

    // 1. 若同物理路径已索引：仅补充归并元数据，绝不重复建项
    if (auto it = seenPaths.find(pathLower); it != seenPaths.end()) {
        if (out[it->second].stemLower != stemLower) {
            extraAliases.push_back(stemLower);
        }
        mergeAliasesIntoEntry(out[it->second], targetLower, extraAliases);
        return;
    }

    // 2. 目标 exe 归并只用于跨源同应用（开始菜单「Visual Studio Code」对 App Paths「Code.exe」）。
    //    同一来源里多个快捷方式共用 exe 但名称不同，是不同启动项：微信输入法 / AI 录音笔、
    //    Cursor / Grok Build、LibreOffice / 故障排查模式，都不能并成一条。
    std::string targetExeStem;
    bool targetUsableForMerge = false;
    if (!targetLower.empty()) {
        targetExeStem = toLowerAsciiAndUtf8(
            tools3000::core::WinUtils::pathToUtf8(
                tools3000::core::WinUtils::utf8ToPath(targetPathUtf8).stem()));
        targetUsableForMerge = !isGenericWrapperExeLower(targetExeStem);
    }

    auto rememberPrimaryTarget = [&](size_t idx) {
        if (!targetUsableForMerge || targetLower.empty()) return;
        auto it = seenTargets.find(targetLower);
        if (it == seenTargets.end()) {
            seenTargets.emplace(targetLower, idx);
            return;
        }
        const bool currentIsExeName = out[it->second].stemLower == targetExeStem;
        const bool incomingIsExeName = out[idx].stemLower == targetExeStem;
        if (!currentIsExeName && incomingIsExeName) {
            it->second = idx;
        }
    };

    if (targetUsableForMerge && source != "portable") {
        if (auto it = seenTargets.find(targetLower); it != seenTargets.end()) {
            auto& existing = out[it->second];
            const bool sameStem = existing.stemLower == stemLower;
            const bool crossSource = existing.source != source;
            const bool exeNameBridge =
                stemLower == targetExeStem || existing.stemLower == targetExeStem;
            // 跨语种同名工具（如 System Configuration / 系统配置）在本地化名称或人工别名
            // 一侧已收录对方名称时也视为同一启动项，避免同一 msconfig 出现两条结果。
            bool aliasBridge = false;
            if (crossSource && !sameStem && !exeNameBridge) {
                if (std::find(existing.aliasesLower.begin(), existing.aliasesLower.end(), stemLower) !=
                    existing.aliasesLower.end()) {
                    aliasBridge = true;
                } else {
                    for (const auto& alias : extraAliases) {
                        if (toLowerAsciiAndUtf8(alias) == existing.stemLower) {
                            aliasBridge = true;
                            break;
                        }
                    }
                }
            }
            if (sameStem || (crossSource && (exeNameBridge || aliasBridge))) {
                if (existing.stemLower != stemLower) {
                    extraAliases.push_back(stemLower);
                }
                mergeAliasesIntoEntry(existing, targetLower, extraAliases);
                rememberPrimaryTarget(it->second);
                return;
            }
        }
    }

    if (source != "portable") {
        if (auto it = seenStems.find(stemLower); it != seenStems.end()) {
            mergeAliasesIntoEntry(out[it->second], targetLower, extraAliases);
            rememberPrimaryTarget(it->second);
            return;
        }
    }

    if (out.size() >= kMaxIndexedApps) {
        return;
    }

    InstalledAppEntry entry = InstalledAppIndex::buildEntryForMatching(
        std::move(displayName),
        std::move(utf8Path),
        std::move(source),
        std::move(targetPathUtf8),
        std::move(extraAliases));

    const size_t idx = out.size();
    seenPaths.emplace(entry.pathLower, idx);
    seenStems.try_emplace(entry.stemLower, idx);
    out.push_back(std::move(entry));
    rememberPrimaryTarget(idx);
}

struct ShortcutInspector {
    IShellLinkW* shellLink = nullptr;
    IPersistFile* persistFile = nullptr;

    ShortcutInspector() noexcept {
        if (SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER,
                                       IID_IShellLinkW, reinterpret_cast<void**>(&shellLink))) &&
            shellLink) {
            if (FAILED(shellLink->QueryInterface(IID_IPersistFile,
                                                 reinterpret_cast<void**>(&persistFile)))) {
                persistFile = nullptr;
            }
        }
    }

    ~ShortcutInspector() {
        if (persistFile) persistFile->Release();
        if (shellLink) shellLink->Release();
    }

    void inspect(
        const std::filesystem::path& lnkPath,
        std::string& outTargetUtf8,
        std::vector<std::string>& outAliases) {
        outTargetUtf8.clear();
        if (!shellLink || !persistFile) return;
        if (FAILED(persistFile->Load(lnkPath.c_str(), STGM_READ))) {
            return;
        }

        // 严禁调用 Resolve() 或打开目标 .exe（防断网/SMB 挂起、机械盘随机读与 Defender 扫描尖峰），
        // 仅做纯本地 .lnk 文件头解析，数百条快捷方式总耗时 < 15ms
        wchar_t targetBuf[MAX_PATH * 2] = {};
        if (SUCCEEDED(shellLink->GetPath(targetBuf, static_cast<int>(std::size(targetBuf)),
                                         nullptr, SLGP_RAWPATH)) &&
            targetBuf[0] != L'\0') {
            std::wstring expanded = expandEnvWide(stripWrappingQuotes(targetBuf));
            if (!expanded.empty()) {
                outTargetUtf8 = tools3000::core::WinUtils::wstringToUtf8(expanded);
            }
        }

        wchar_t argsBuf[512] = {};
        if (SUCCEEDED(shellLink->GetArguments(argsBuf, static_cast<int>(std::size(argsBuf)))) &&
            argsBuf[0] != L'\0') {
            extractSquirrelProcessStartAlias(argsBuf, outAliases);
        }

        wchar_t descBuf[256] = {};
        if (SUCCEEDED(shellLink->GetDescription(descBuf, static_cast<int>(std::size(descBuf)))) &&
            descBuf[0] != L'\0') {
            std::string descUtf8 = trimAsciiCopy(tools3000::core::WinUtils::wstringToUtf8(descBuf));
            if (descUtf8.size() >= 2 && descUtf8.size() <= 48 &&
                descUtf8.find("http://") == std::string::npos &&
                descUtf8.find("https://") == std::string::npos) {
                outAliases.push_back(std::move(descUtf8));
            }
        }
    }
};

std::wstring trimWideWhitespace(std::wstring_view text) {
    while (!text.empty() && (text.front() == L' ' || text.front() == L'\t' ||
                             text.front() == L'\r' || text.front() == L'\n')) {
        text.remove_prefix(1);
    }
    while (!text.empty() && (text.back() == L' ' || text.back() == L'\t' ||
                             text.back() == L'\r' || text.back() == L'\n')) {
        text.remove_suffix(1);
    }
    return std::wstring(text);
}

/// 读取目录 desktop.ini 的 [LocalizedFileNames] 段（如 System Configuration.lnk -> @...msconfig.exe,-5006），
/// 避免为每个快捷方式调用 SHGetFileInfo（实测 239 条 .lnk 约 0.7s，会拖慢 Phase 1 冷加载）。
std::unordered_map<std::wstring, std::wstring> readLocalizedFileNamesMap(
    const std::filesystem::path& dirPath) {
    std::unordered_map<std::wstring, std::wstring> map;
    const std::filesystem::path iniPath = dirPath / L"desktop.ini";
    std::error_code ec;
    if (!std::filesystem::exists(iniPath, ec) || !std::filesystem::is_regular_file(iniPath, ec)) {
        return map;
    }

    std::vector<wchar_t> buf(8192, L'\0');
    DWORD copied = GetPrivateProfileSectionW(
        L"LocalizedFileNames", buf.data(), static_cast<DWORD>(buf.size()), iniPath.c_str());
    if (copied == 0) return map;
    if (copied >= buf.size() - 2) {
        buf.assign(65536, L'\0');
        copied = GetPrivateProfileSectionW(
            L"LocalizedFileNames", buf.data(), static_cast<DWORD>(buf.size()), iniPath.c_str());
        if (copied == 0) return map;
    }

    const wchar_t* cursor = buf.data();
    while (*cursor) {
        std::wstring_view line(cursor);
        const size_t eq = line.find(L'=');
        if (eq != std::wstring_view::npos && eq > 0) {
            std::wstring key = trimWideWhitespace(line.substr(0, eq));
            std::wstring value = trimWideWhitespace(line.substr(eq + 1));
            if (!key.empty() && !value.empty()) {
                map.emplace(tools3000::core::WinUtils::toLower(std::move(key)), std::move(value));
            }
        }
        cursor += line.size() + 1;
    }
    return map;
}

std::string resolveLocalizedFileName(
    const std::unordered_map<std::wstring, std::wstring>& map,
    const std::filesystem::path& filePath) {
    if (map.empty()) return {};
    const std::wstring key = tools3000::core::WinUtils::toLower(filePath.filename().wstring());
    const auto it = map.find(key);
    if (it == map.end()) return {};
    const std::wstring& raw = it->second;
    std::wstring resolved;
    if (!raw.empty() && raw[0] == L'@') {
        wchar_t out[512] = {};
        if (SUCCEEDED(SHLoadIndirectString(
                raw.c_str(), out, static_cast<UINT>(std::size(out)), nullptr)) &&
            out[0] != L'\0') {
            resolved = out;
        }
    } else {
        resolved = raw;
    }
    if (resolved.empty()) return {};
    return trimAsciiCopy(tools3000::core::WinUtils::wstringToUtf8(resolved));
}

void scanDirectoryRecursive(
    const std::filesystem::path& root,
    int depth,
    int maxDepth,
    bool portableMode,
    std::string_view sourceName,
    ShortcutInspector* shortcutInspector,
    std::vector<InstalledAppEntry>& out,
    std::unordered_map<std::string, size_t>& seenPaths,
    std::unordered_map<std::string, size_t>& seenStems,
    std::unordered_map<std::string, size_t>& seenTargets) {
    if (depth > maxDepth || out.size() >= kMaxIndexedApps) {
        return;
    }
    std::error_code ec;
    if (!std::filesystem::exists(root, ec) || !std::filesystem::is_directory(root, ec)) {
        return;
    }
    std::filesystem::directory_iterator it(
        root, std::filesystem::directory_options::skip_permission_denied, ec);
    if (ec) {
        return;
    }
    const auto localizedNames = portableMode
        ? std::unordered_map<std::wstring, std::wstring>{}
        : readLocalizedFileNamesMap(root);
    for (const auto& entry : it) {
        if (out.size() >= kMaxIndexedApps) {
            break;
        }
        std::error_code entryEc;
        if (entry.is_symlink(entryEc)) {
            continue;
        }
        if (entry.is_directory(entryEc)) {
            if (depth < maxDepth) {
                scanDirectoryRecursive(
                    entry.path(), depth + 1, maxDepth, portableMode,
                    sourceName, shortcutInspector, out, seenPaths, seenStems, seenTargets);
            }
            continue;
        }
        if (!entry.is_regular_file(entryEc)) {
            continue;
        }
        const std::wstring extLower = tools3000::core::WinUtils::toLower(
            entry.path().extension().wstring());
        const bool allowed = portableMode
            ? (extLower == L".exe" || extLower == L".lnk")
            : (extLower == L".lnk" || extLower == L".appref-ms");
        if (!allowed) {
            continue;
        }
        const std::string fileStem = tools3000::core::WinUtils::pathToUtf8(entry.path().stem());
        std::string displayName = fileStem;
        std::vector<std::string> extraAliases;
        if (!portableMode && extLower == L".lnk") {
            const std::string localized = resolveLocalizedFileName(localizedNames, entry.path());
            if (!localized.empty() &&
                toLowerAsciiAndUtf8(localized) != toLowerAsciiAndUtf8(fileStem)) {
                displayName = localized;
                extraAliases.push_back(fileStem);
            }
        }
        const std::string stemLower = toLowerAsciiAndUtf8(displayName);
        if (portableMode && extLower == L".exe" && shouldSkipPortableExeLower(stemLower)) {
            continue;
        }
        const std::string utf8Path = tools3000::core::WinUtils::pathToUtf8(entry.path());
        std::string targetUtf8;
        if (extLower == L".lnk" && shortcutInspector) {
            shortcutInspector->inspect(entry.path(), targetUtf8, extraAliases);
        } else if (extLower == L".exe") {
            targetUtf8 = utf8Path;
        }
        addOrMergeEntry(
            out, seenPaths, seenStems, seenTargets,
            displayName, utf8Path, std::string(sourceName),
            std::move(targetUtf8), std::move(extraAliases));
    }
}

void scanAppPathsHive(
    HKEY rootHive,
    std::vector<InstalledAppEntry>& out,
    std::unordered_map<std::string, size_t>& seenPaths,
    std::unordered_map<std::string, size_t>& seenStems,
    std::unordered_map<std::string, size_t>& seenTargets) {
    HKEY hAppPaths = nullptr;
    constexpr const wchar_t* kSubKey = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths";
    if (RegOpenKeyExW(rootHive, kSubKey, 0, KEY_READ, &hAppPaths) != ERROR_SUCCESS || !hAppPaths) {
        return;
    }
    struct KeyGuard {
        HKEY handle;
        ~KeyGuard() { if (handle) RegCloseKey(handle); }
    } rootGuard{hAppPaths};

    wchar_t subKeyName[260] = {};
    for (DWORD idx = 0; out.size() < kMaxIndexedApps; ++idx) {
        DWORD nameLen = static_cast<DWORD>(std::size(subKeyName));
        const LONG enumRes = RegEnumKeyExW(
            hAppPaths, idx, subKeyName, &nameLen, nullptr, nullptr, nullptr, nullptr);
        if (enumRes == ERROR_NO_MORE_ITEMS) {
            break;
        }
        if (enumRes != ERROR_SUCCESS || nameLen == 0) {
            continue;
        }
        HKEY hSub = nullptr;
        if (RegOpenKeyExW(hAppPaths, subKeyName, 0, KEY_READ, &hSub) != ERROR_SUCCESS || !hSub) {
            continue;
        }
        KeyGuard subGuard{hSub};

        DWORD valueType = 0;
        DWORD byteSize = 0;
        if (RegQueryValueExW(hSub, nullptr, nullptr, &valueType, nullptr, &byteSize) != ERROR_SUCCESS ||
            (valueType != REG_SZ && valueType != REG_EXPAND_SZ) ||
            byteSize < sizeof(wchar_t) || byteSize > 8192) {
            continue;
        }
        std::wstring rawBuf(byteSize / sizeof(wchar_t) + 1, L'\0');
        if (RegQueryValueExW(
                hSub, nullptr, nullptr, &valueType,
                reinterpret_cast<LPBYTE>(rawBuf.data()), &byteSize) != ERROR_SUCCESS) {
            continue;
        }
        const size_t nullPos = rawBuf.find(L'\0');
        if (nullPos != std::wstring::npos) {
            rawBuf.resize(nullPos);
        }
        std::wstring targetPath = expandEnvWide(stripWrappingQuotes(rawBuf));
        if (targetPath.empty() || !fileExistsWide(targetPath)) {
            continue;
        }

        const std::filesystem::path targetFsPath(targetPath);
        std::string displayName = tools3000::core::WinUtils::pathToUtf8(
            std::filesystem::path(std::wstring(subKeyName, nameLen)).stem());
        if (displayName.empty()) {
            displayName = tools3000::core::WinUtils::pathToUtf8(targetFsPath.stem());
        }
        const std::string stemLower = toLowerAsciiAndUtf8(displayName);
        if (shouldSkipPortableExeLower(stemLower)) {
            continue;
        }
        const std::string utf8Path = tools3000::core::WinUtils::pathToUtf8(targetFsPath);
        addOrMergeEntry(
            out, seenPaths, seenStems, seenTargets,
            std::move(displayName), utf8Path, "app_paths", utf8Path);
    }
}

void appendPropVariantStrings(const PROPVARIANT& pv, std::vector<std::string>& out) {
    if (pv.vt == VT_LPWSTR && pv.pwszVal && pv.pwszVal[0] != L'\0') {
        out.push_back(tools3000::core::WinUtils::wstringToUtf8(pv.pwszVal));
    } else if (pv.vt == (VT_VECTOR | VT_LPWSTR)) {
        const ULONG cap = (std::min<ULONG>)(pv.calpwstr.cElems, 12u);
        for (ULONG i = 0; i < cap; ++i) {
            if (pv.calpwstr.pElems[i] && pv.calpwstr.pElems[i][0] != L'\0') {
                out.push_back(tools3000::core::WinUtils::wstringToUtf8(pv.calpwstr.pElems[i]));
            }
        }
    }
}

struct ScoredApp {
    const InstalledAppEntry* entry = nullptr;
    int score = 0;
    bool exactMatch = false;
};

bool utf8HasNonAscii(std::string_view text) noexcept {
    for (unsigned char ch : text) {
        if (ch >= 0x80) return true;
    }
    return false;
}

int scoreAliasMatch(
    std::string_view aliasLower,
    std::string_view aliasCompact,
    const std::string& fullLower,
    const std::string& fullCompact,
    bool pinyinEnabled,
    bool& outExactAlias) {
    outExactAlias = false;
    if (aliasLower == fullLower) {
        outExactAlias = (fullCompact.size() >= 2);
        return 925;
    }
    if (!fullCompact.empty() && aliasCompact == fullCompact) {
        if (text_match::sameStrippedNonAlphaNumSignature(aliasLower, fullLower)) {
            outExactAlias = (fullCompact.size() >= 2);
            return 925;
        }
        outExactAlias = false;
        return 900;
    }
    const auto aliasWords = text_match::extractBoundaryWordsLower(aliasLower);
    if ((pinyinEnabled || !utf8HasNonAscii(aliasLower)) &&
        !fullCompact.empty() && text_match::isPureAscii(fullCompact)) {
        const auto wb = text_match::matchWordBoundaryPrefix(aliasWords, fullCompact);
        if (wb.matched) {
            const int wbScore = text_match::scoreWordBoundaryMatch(wb);
            if (wbScore >= 900 && wb.coversAllWords && wb.fullLastWord && wb.matchedWords >= 2) {
                outExactAlias = true;
            }
            int adjusted = wbScore - 15;
            if (wb.matchedWords == 1 && aliasWords.size() > 1) {
                // 仅命中长别名中间某个词（如 config -> security configuration management）时，
                // 比从首词开始的命中略弱，避免多词系统工具压过更直接的应用名。
                const size_t extraWords = (std::min)(aliasWords.size(), size_t{4}) - 1;
                adjusted -= static_cast<int>(extraWords) * 4;
            }
            return (std::max)(0, adjusted);
        }
    }
    if (aliasLower.starts_with(fullLower) ||
        (!fullCompact.empty() && aliasCompact.starts_with(fullCompact))) {
        return 815;
    }
    if (fullLower.size() >= 3 &&
        (aliasLower.find(fullLower) != std::string_view::npos ||
         (!fullCompact.empty() && aliasCompact.find(fullCompact) != std::string::npos))) {
        return 705;
    }
    return 0;
}

std::string_view maintenanceVerbForLower(std::string_view lowerName) noexcept {
    static constexpr std::array<std::string_view, 4> kVerbs = {
        "reload", "restart", "rebuild", "reindex"
    };
    for (const auto verb : kVerbs) {
        if (lowerName.size() > verb.size() && lowerName.starts_with(verb) &&
            (lowerName[verb.size()] == ' ' || lowerName[verb.size()] == '-')) {
            return verb;
        }
    }
    return {};
}

ScoredApp evaluateAppEntry(
    const InstalledAppEntry& entry,
    const std::string& fullLower,
    const std::string& fullCompact,
    const std::vector<std::string>& tokens,
    const std::vector<std::string>& tokenCompacts,
    bool pinyinEnabled,
    std::string_view homophoneKey,
    const std::vector<std::string>& tokenHomophones) {
    ScoredApp best{};
    best.entry = &entry;

    auto consider = [&](int candScore, bool candExact) {
        if (candScore > best.score || (candScore == best.score && candExact && !best.exactMatch)) {
            best.score = candScore;
            best.exactMatch = candExact;
        }
    };

    const std::string_view stemCompact = entry.stemCompact.empty()
        ? std::string_view{}
        : std::string_view(entry.stemCompact);
    const std::string stemCompactFallback = entry.stemCompact.empty()
        ? compactAlphaNumLower(entry.stemLower)
        : std::string{};
    const std::string_view stemKey = stemCompact.empty() ? std::string_view(stemCompactFallback) : stemCompact;

    // 1. 主名称直接匹配（精确 / 首字母缩写 / 有序词边界前缀 DP / 前缀 / 子串）
    if (entry.stemLower == fullLower || entry.nameLower == fullLower) {
        consider(980, true);
    } else if (!fullCompact.empty() && stemKey == fullCompact) {
        if (text_match::sameStrippedNonAlphaNumSignature(fullLower, entry.stemLower)) {
            consider(980, true);
        } else {
            consider(900, false);
        }
    } else if (pinyinEnabled || !utf8HasNonAscii(entry.nameLower)) {
        if (!entry.acronymLower.empty() && entry.acronymLower == fullLower) {
            consider(940, true);
        }
    }

    if ((pinyinEnabled || !utf8HasNonAscii(entry.nameLower)) &&
        !fullCompact.empty() && text_match::isPureAscii(fullCompact)) {
        const auto wb = text_match::matchWordBoundaryPrefix(entry.nameWordsLower, fullCompact);
        if (wb.matched) {
            const int wbScore = text_match::scoreWordBoundaryMatch(wb);
            const bool isFullMultiWordExact =
                wb.coversAllWords && wb.fullLastWord && wb.matchedWords >= 2;
            consider(wbScore, isFullMultiWordExact);
        }
    }

    if (entry.stemLower.starts_with(fullLower) ||
        (!fullCompact.empty() && stemKey.starts_with(fullCompact))) {
        consider(850, false);
    }
    if ((pinyinEnabled || !utf8HasNonAscii(entry.nameLower)) &&
        !entry.acronymLower.empty() && entry.acronymLower.starts_with(fullLower)) {
        consider(810, false);
    }
    // 两字及更短的查询只认前缀/缩写，避免 "bc" 命中 ODBC、JDBC 这类夹在中间的字母
    if (fullLower.size() >= 3 &&
        (entry.stemLower.find(fullLower) != std::string::npos ||
         (!fullCompact.empty() && stemKey.find(fullCompact) != std::string_view::npos))) {
        consider(720, false);
    }
    if ((pinyinEnabled || !utf8HasNonAscii(entry.nameLower)) &&
        fullLower.size() >= 2 &&
        !entry.acronymLower.empty() &&
        entry.acronymLower.find(fullLower) != std::string::npos) {
        consider(670, false);
    }

    // 2. 多源附加别名匹配（目标 exe / 父目录 / AUMID / System.Keywords / ProductName / 跨语种简称）
    for (size_t aliasIndex = 0; aliasIndex < entry.aliasesLower.size(); ++aliasIndex) {
        const auto& alias = entry.aliasesLower[aliasIndex];
        const std::string_view aliasCompact = aliasIndex < entry.aliasesCompact.size()
            ? std::string_view(entry.aliasesCompact[aliasIndex])
            : std::string_view{};
        bool aliasExact = false;
        const int aliasScore = scoreAliasMatch(
            alias, aliasCompact, fullLower, fullCompact, pinyinEnabled, aliasExact);
        if (aliasScore > 0) {
            consider(aliasScore, aliasExact);
        }
    }

    // 2b. 中文全拼 / 拼音首字母别名（仅在拼音搜索开启时生效）
    if (pinyinEnabled) {
        for (size_t aliasIndex = 0; aliasIndex < entry.pinyinAliasesLower.size(); ++aliasIndex) {
            const auto& alias = entry.pinyinAliasesLower[aliasIndex];
            const std::string_view aliasCompact = aliasIndex < entry.pinyinAliasesCompact.size()
                ? std::string_view(entry.pinyinAliasesCompact[aliasIndex])
                : std::string_view{};
            bool aliasExact = false;
            const int aliasScore = scoreAliasMatch(
                alias, aliasCompact, fullLower, fullCompact, true, aliasExact);
            if (aliasScore > 0) {
                consider(aliasScore, aliasExact);
            }
        }
    }

    // 2c. 同音字容错：中文/混合查询（如 "薇信"、"wei信"）转成全拼后匹配拼音别名
    if (pinyinEnabled && !homophoneKey.empty()) {
        // Curated aliases (e.g. 微信 -> weixin/wx) may already cover the full
        // pinyin, in which case pinyinAliasesLower skips the duplicate; check both.
        const auto checkHomophoneAliases = [&](const std::vector<std::string>& aliases) {
            for (const auto& alias : aliases) {
                if (alias == homophoneKey) {
                    consider(950, true);
                } else if (homophoneKey.size() >= 3 && alias.find(homophoneKey) != std::string::npos) {
                    consider(700, false);
                } else if (alias.size() >= 3 && homophoneKey.find(alias) != std::string::npos) {
                    consider(680, false);
                }
            }
        };
        checkHomophoneAliases(entry.aliasesLower);
        checkHomophoneAliases(entry.pinyinAliasesLower);
    }

    // 3. 多词查询（如 "vs code"、"visual code"、"微信 电脑"）：每词均可命中主名或任一别名
    if (tokens.size() > 1) {
        const bool allowNamePinyin = pinyinEnabled || !utf8HasNonAscii(entry.nameLower);
        bool allMatched = true;
        int tokenScore = 690;
        for (size_t tokIndex = 0; tokIndex < tokens.size(); ++tokIndex) {
            const auto& tok = tokens[tokIndex];
            const std::string_view tokCompact = tokIndex < tokenCompacts.size()
                ? std::string_view(tokenCompacts[tokIndex])
                : std::string_view{};
            int tokBest = 0;
            if (entry.stemLower.find(tok) != std::string::npos ||
                (!tokCompact.empty() && stemKey.find(tokCompact) != std::string_view::npos)) {
                tokBest = 45;
            } else if (allowNamePinyin && !entry.acronymLower.empty() &&
                       entry.acronymLower.find(tok) != std::string::npos) {
                tokBest = 35;
            } else if (allowNamePinyin && !tokCompact.empty() && text_match::isPureAscii(tokCompact) &&
                       text_match::matchWordBoundaryPrefix(entry.nameWordsLower, tokCompact).matched) {
                tokBest = 40;
            } else {
                for (size_t aliasIndex = 0; aliasIndex < entry.aliasesLower.size(); ++aliasIndex) {
                    const auto& alias = entry.aliasesLower[aliasIndex];
                    if (alias.find(tok) != std::string::npos) {
                        tokBest = 35;
                        break;
                    }
                    const std::string_view ac = aliasIndex < entry.aliasesCompact.size()
                        ? std::string_view(entry.aliasesCompact[aliasIndex])
                        : std::string_view{};
                    if (!tokCompact.empty() && ac.find(tokCompact) != std::string_view::npos) {
                        tokBest = 30;
                        break;
                    }
                }
                if (tokBest == 0 && pinyinEnabled) {
                    for (size_t aliasIndex = 0; aliasIndex < entry.pinyinAliasesLower.size(); ++aliasIndex) {
                        const auto& alias = entry.pinyinAliasesLower[aliasIndex];
                        if (alias.find(tok) != std::string::npos) {
                            tokBest = 35;
                            break;
                        }
                        const std::string_view ac = aliasIndex < entry.pinyinAliasesCompact.size()
                            ? std::string_view(entry.pinyinAliasesCompact[aliasIndex])
                            : std::string_view{};
                        if (!tokCompact.empty() && ac.find(tokCompact) != std::string_view::npos) {
                            tokBest = 30;
                            break;
                        }
                    }
                }
                if (tokBest == 0 && pinyinEnabled && tokIndex < tokenHomophones.size() &&
                    !tokenHomophones[tokIndex].empty()) {
                    const auto& tokenKey = tokenHomophones[tokIndex];
                    const auto checkTokenHomophone = [&](const std::vector<std::string>& aliases) {
                        for (const auto& alias : aliases) {
                            if (alias == tokenKey || alias.find(tokenKey) != std::string::npos) {
                                tokBest = 35;
                                return;
                            }
                            if (alias.size() >= 3 && tokenKey.find(alias) != std::string::npos) {
                                tokBest = 30;
                            }
                        }
                    };
                    checkTokenHomophone(entry.aliasesLower);
                    if (tokBest == 0) checkTokenHomophone(entry.pinyinAliasesLower);
                }
            }
            if (tokBest == 0) {
                allMatched = false;
                break;
            }
            tokenScore += tokBest;
        }
        if (allMatched) {
            consider((std::min)(tokenScore, 930), false);
        }
    }

    if (best.score > 0) {
        if (entry.source == "start_menu" || entry.source == "desktop") {
            best.score += 20;
        } else if (entry.source == "apps_folder") {
            best.score += 15;
        } else if (entry.source == "app_paths") {
            best.score += 5;
        }
        if (entry.isSystemTool) {
            best.score += 20;
        }
        const std::string_view maintenanceVerb = maintenanceVerbForLower(entry.nameLower);
        if (!maintenanceVerb.empty() && !fullLower.starts_with(maintenanceVerb)) {
            // 维护/命令行快捷方式（如 PostgreSQL Reload Configuration）仍可被精确搜索，
            // 但不要在泛化查询（如 config）里压过真正的应用与系统工具。
            best.score = (std::max)(1, best.score - 90);
        }
    }
    return best;
}

bool isServiceAppShadowCandidate(const nlohmann::json& item) {
    const std::string path = item.value("path", "");
    if (path.empty()) return false;
    const std::string lower = normalizePathForDedup(path);
    if (lower.starts_with("shell:appsfolder")) {
        return true;
    }
    if (lower.ends_with(".lnk") &&
        (lower.find("\\start menu\\programs\\") != std::string::npos ||
         lower.find("\\microsoft\\windows\\start menu\\") != std::string::npos)) {
        return true;
    }
    return false;
}

bool readWholeFileUtf8Wide(const std::filesystem::path& path, std::string& outContent) {
    outContent.clear();
    HANDLE hFile = CreateFileW(
        path.wstring().c_str(),
        GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        nullptr,
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        nullptr);
    if (hFile == INVALID_HANDLE_VALUE) {
        return false;
    }
    struct HandleGuard {
        HANDLE h;
        ~HandleGuard() { if (h != INVALID_HANDLE_VALUE) CloseHandle(h); }
    } guard{hFile};

    LARGE_INTEGER fileSize{};
    if (!GetFileSizeEx(hFile, &fileSize) || fileSize.QuadPart <= 0 ||
        static_cast<uint64_t>(fileSize.QuadPart) > kMaxFrecencyFileBytes) {
        return false;
    }
    outContent.resize(static_cast<size_t>(fileSize.QuadPart));
    size_t totalRead = 0;
    while (totalRead < outContent.size()) {
        const DWORD chunk = static_cast<DWORD>(
            (std::min<size_t>)(outContent.size() - totalRead, 64 * 1024));
        DWORD readNow = 0;
        if (!ReadFile(hFile, outContent.data() + totalRead, chunk, &readNow, nullptr) || readNow == 0) {
            break;
        }
        totalRead += readNow;
    }
    outContent.resize(totalRead);
    return !outContent.empty();
}

}  // namespace

RankingProfile parseRankingProfile(std::string_view raw) noexcept {
    const std::string lower = toLowerAsciiAndUtf8(trimAsciiCopy(raw));
    if (lower == "files_first" || lower == "files-first" || lower == "filesfirst") {
        return RankingProfile::FilesFirst;
    }
    if (lower == "launcher_first" || lower == "launcher-first" || lower == "launcherfirst") {
        return RankingProfile::LauncherFirst;
    }
    return RankingProfile::BalancedFrecency;
}

const char* rankingProfileToString(RankingProfile profile) noexcept {
    switch (profile) {
        case RankingProfile::FilesFirst: return "files_first";
        case RankingProfile::LauncherFirst: return "launcher_first";
        case RankingProfile::BalancedFrecency:
        default:
            return "balanced_frecency";
    }
}

InstalledAppIndex& InstalledAppIndex::instance() {
    static InstalledAppIndex inst;
    return inst;
}

AppQueryParseResult InstalledAppIndex::parseAppQuery(std::string_view rawQuery) {
    AppQueryParseResult result{};
    const std::string trimmed = trimAsciiCopy(rawQuery);
    size_t prefixLen = text_match::matchColonPrefixLength(trimmed, "flow");
    if (prefixLen == 0) prefixLen = text_match::matchColonPrefixLength(trimmed, "app");
    if (prefixLen > 0) {
        result.isExplicitAppQuery = true;
        result.cleanQuery = trimAsciiCopy(std::string_view(trimmed).substr(prefixLen));
        return result;
    }
    result.cleanQuery = trimmed;
    return result;
}

bool InstalledAppIndex::looksLikeFlowLauncherQuery(std::string_view rawQuery) noexcept {
    while (!rawQuery.empty() && (rawQuery.front() == ' ' || rawQuery.front() == '\t')) rawQuery.remove_prefix(1);
    while (!rawQuery.empty() && (rawQuery.back() == ' ' || rawQuery.back() == '\t')) rawQuery.remove_suffix(1);
    if (rawQuery.size() < 2 || rawQuery.size() > 64) return false;
    if (rawQuery.find('\\') != std::string_view::npos ||
        rawQuery.find('/') != std::string_view::npos ||
        rawQuery.find(':') != std::string_view::npos ||
        rawQuery.find('*') != std::string_view::npos ||
        rawQuery.find('?') != std::string_view::npos) {
        return false;
    }
    const size_t dot = rawQuery.rfind('.');
    if (dot != std::string_view::npos && dot > 0 && rawQuery.size() - dot >= 2 && rawQuery.size() - dot <= 6) {
        bool extension = true;
        for (size_t i = dot + 1; i < rawQuery.size(); ++i) {
            const unsigned char ch = static_cast<unsigned char>(rawQuery[i]);
            if ((ch < '0' || ch > '9') && (ch < 'A' || ch > 'Z') && (ch < 'a' || ch > 'z')) {
                extension = false;
                break;
            }
        }
        if (extension) return false;
    }
    return true;
}

std::string InstalledAppIndex::buildInitialsAcronym(std::string_view utf8Name) {
    return text_match::buildInitialsAcronym(utf8Name);
}

InstalledAppEntry InstalledAppIndex::buildEntryForMatching(
    std::string displayName,
    std::string utf8Path,
    std::string source,
    std::string targetPath,
    std::vector<std::string> extraAliases) {
    InstalledAppEntry entry;
    entry.name = std::move(displayName);
    entry.path = std::move(utf8Path);
    entry.source = std::move(source);
    entry.nameLower = toLowerAsciiAndUtf8(entry.name);
    entry.stemLower = stripKnownAppExtensionLower(entry.name);
    entry.nameWordsLower = text_match::extractBoundaryWordsLower(entry.name);
    entry.acronymLower = text_match::buildInitialsAcronymFromWords(entry.nameWordsLower);
    entry.pathLower = normalizePathForDedup(entry.path);
    entry.targetPathLower = normalizePathForDedup(targetPath);

    if (!targetPath.empty()) {
        extractTargetPathAliases(targetPath, extraAliases);
    }
    for (const auto& a : extraAliases) {
        pushUniqueAlias(entry, a);
    }
    appendCuratedAliasesInternal(entry);
    appendPinyinAliasesInternal(entry);
    refreshCompactCaches(entry);
    return entry;
}

bool InstalledAppIndex::isHardNoiseAppNameLower(std::string_view lowerName) noexcept {
    if (lowerName.empty()) return true;
    static constexpr std::array<std::string_view, 3> kHardNoise = {
        "crashpad", "crashreporter", "vc_redist"
    };
    for (const auto term : kHardNoise) {
        if (lowerName.find(term) != std::string_view::npos) return true;
    }
    return false;
}

bool InstalledAppIndex::queryRequestsUninstall(std::string_view queryLower) noexcept {
    return queryRequestsUninstallLower(queryLower);
}

bool InstalledAppIndex::shouldHideAppFromLauncher(
    std::string_view lowerName, std::string_view queryLower) noexcept {
    if (lowerName.empty() || isHardNoiseAppNameLower(lowerName)) return true;
    if (isUninstallLikeAppNameLower(lowerName) && !queryRequestsUninstallLower(queryLower)) {
        return true;
    }
    if (isInstallJunkAppNameLower(lowerName) &&
        queryLower.find("install") == std::string_view::npos) {
        return true;
    }
    static constexpr std::array<std::string_view, 39> kContextNoise = {
        "help", "帮助", "readme", "说明", "manual", "manuals", "repair", "modify", "updater",
        "elevate", "license", "documentation", "changelog", "odbc", "jdbc",
        "website", "websites", "homepage", "home page", "release notes",
        "user guide", "user's guide", "user’s guide",
        "faq", "faqs", "tutorial", "tutorials", "troubleshooting",
        "故障排查", "故障排除", "网站", "官网", "使用说明", "用户手册", "用户指南",
        "发行说明", "常见问题", "support center", "installation notes"
    };
    for (const auto term : kContextNoise) {
        if (!nameContainsNoiseTerm(lowerName, term)) continue;
        if (queryLower.empty() || !queryContainsAnyLower(queryLower, {term})) return true;
    }
    if (nameContainsNoiseTerm(lowerName, "module docs") &&
        (queryLower.empty() || !queryContainsAnyLower(queryLower, {"module docs", "docs"}))) {
        return true;
    }
    return false;
}

InstalledAppIndex::~InstalledAppIndex() {
    shutdown();
}

void InstalledAppIndex::setPortableAppDirs(std::vector<std::string> dirs) {
    std::vector<std::string> cleaned;
    cleaned.reserve(dirs.size());
    for (auto& dir : dirs) {
        std::string trimmed = trimAsciiCopy(dir);
        if (!trimmed.empty() && cleaned.size() < 32) {
            cleaned.push_back(std::move(trimmed));
        }
    }
    std::lock_guard<std::mutex> lock(m_mutex);
    if (cleaned != m_portableDirs) {
        m_portableDirs = std::move(cleaned);
        ++m_configVersion;
        m_dirty = true;
    }
}

std::vector<std::string> InstalledAppIndex::getPortableAppDirs() const {
    std::lock_guard<std::mutex> lock(m_mutex);
    return m_portableDirs;
}

void InstalledAppIndex::clearCache() {
    std::thread workerToJoin;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        ++m_configVersion;
        if (!m_refreshInFlight && m_refreshWorker.joinable()) {
            workerToJoin = std::move(m_refreshWorker);
        }
        m_entries.clear();
        m_entries.shrink_to_fit();
        m_lastRefreshTickMs = 0;
        m_dirty = true;
    }
    if (workerToJoin.joinable()) {
        workerToJoin.join();
    }
}

void InstalledAppIndex::shutdown() {
    m_shuttingDown.store(true, std::memory_order_release);
    std::thread workerToJoin;
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        ++m_configVersion;
        if (m_refreshWorker.joinable()) {
            workerToJoin = std::move(m_refreshWorker);
        }
        m_entries.clear();
        m_entries.shrink_to_fit();
        m_lastRefreshTickMs = 0;
        m_dirty = true;
    }
    if (workerToJoin.joinable()) {
        workerToJoin.join();
    }
    {
        std::lock_guard<std::mutex> lock(m_mutex);
        m_refreshInFlight = false;
    }
    m_refreshCv.notify_all();
}

std::vector<InstalledAppEntry> InstalledAppIndex::buildFreshEntries(const std::vector<std::string>& portableDirs) {
    ScopedComInit comGuard;

    std::vector<InstalledAppEntry> fresh;
    fresh.reserve(320);
    std::unordered_map<std::string, size_t> seenPaths;
    std::unordered_map<std::string, size_t> seenStems;
    std::unordered_map<std::string, size_t> seenTargets;
    seenPaths.reserve(640);
    seenStems.reserve(640);
    seenTargets.reserve(512);

    scanKnownStartMenuFolders(fresh, seenPaths, seenStems, seenTargets);
    if (comGuard.ok()) {
        scanAppsFolderShell(fresh, seenPaths, seenStems, seenTargets);
    }
    scanAppPathsRegistry(fresh, seenPaths, seenStems, seenTargets);
    scanPortableDirectories(portableDirs, fresh, seenPaths, seenStems, seenTargets);

    fresh.shrink_to_fit();
    return fresh;
}

void InstalledAppIndex::launchAsyncRefreshLocked(
    uint64_t expectedVersion,
    std::vector<std::string> portableDirs) {
    if (m_refreshInFlight || m_shuttingDown.load(std::memory_order_acquire)) {
        return;
    }
    if (m_refreshWorker.joinable()) {
        m_refreshWorker.join();
    }
    const bool isInitialColdLoad = m_entries.empty();
    m_refreshInFlight = true;
    m_refreshWorker = std::thread([this, expectedVersion, isInitialColdLoad, dirs = std::move(portableDirs)]() {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        std::vector<InstalledAppEntry> fresh;
        try {
            if (!m_shuttingDown.load(std::memory_order_acquire)) {
                ScopedComInit comGuard;
                fresh.reserve(320);
                std::unordered_map<std::string, size_t> seenPaths;
                std::unordered_map<std::string, size_t> seenStems;
                std::unordered_map<std::string, size_t> seenTargets;
                seenPaths.reserve(640);
                seenStems.reserve(640);
                seenTargets.reserve(512);

                // Phase 1 (< 25ms)：先扫 Start Menu / App Paths / 便携目录，首次冷加载立即发布快照消灭首字等待
                scanKnownStartMenuFolders(fresh, seenPaths, seenStems, seenTargets);
                scanAppPathsRegistry(fresh, seenPaths, seenStems, seenTargets);
                scanPortableDirectories(dirs, fresh, seenPaths, seenStems, seenTargets);

                if (isInitialColdLoad && !fresh.empty() &&
                    !m_shuttingDown.load(std::memory_order_acquire)) {
                    {
                        std::lock_guard<std::mutex> lock(m_mutex);
                        if (!m_shuttingDown.load(std::memory_order_acquire) &&
                            m_configVersion == expectedVersion &&
                            m_entries.empty()) {
                            m_entries = fresh;
                            m_dirty = false;
                        }
                    }
                    m_refreshCv.notify_all();
                }

                // Phase 2：继续在低优先级后台线程合入 shell:AppsFolder（UWP/Store + 官方 AUMID/Keywords）
                if (comGuard.ok() && !m_shuttingDown.load(std::memory_order_acquire)) {
                    scanAppsFolderShell(fresh, seenPaths, seenStems, seenTargets);
                }
                fresh.shrink_to_fit();
            }
        } catch (...) {
            fresh.clear();
        }
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            if (!m_shuttingDown.load(std::memory_order_acquire) &&
                m_configVersion == expectedVersion) {
                if (!fresh.empty() || m_entries.empty()) {
                    m_entries = std::move(fresh);
                }
                m_lastRefreshTickMs = GetTickCount64();
                m_dirty = false;
            }
            m_refreshInFlight = false;
        }
        m_refreshCv.notify_all();
    });
}

void InstalledAppIndex::warmupAsync() {
    if (m_shuttingDown.load(std::memory_order_acquire)) {
        return;
    }
    std::lock_guard<std::mutex> lock(m_mutex);
    const uint64_t now = GetTickCount64();
    const bool expired = (m_lastRefreshTickMs == 0 || now < m_lastRefreshTickMs ||
                          (now - m_lastRefreshTickMs) >= kAppRefreshThrottleMs);
    if (!m_dirty && !m_entries.empty() && !expired) {
        return;
    }
    launchAsyncRefreshLocked(m_configVersion, m_portableDirs);
}

void InstalledAppIndex::scanKnownStartMenuFolders(
    std::vector<InstalledAppEntry>& out,
    std::unordered_map<std::string, size_t>& seenPaths,
    std::unordered_map<std::string, size_t>& seenStems,
    std::unordered_map<std::string, size_t>& seenTargets) {
    ShortcutInspector inspector;
    const KNOWNFOLDERID folders[] = {
        FOLDERID_CommonPrograms,
        FOLDERID_Programs
    };
    for (const auto& folderId : folders) {
        PWSTR rawPath = nullptr;
        if (SUCCEEDED(SHGetKnownFolderPath(folderId, 0, nullptr, &rawPath)) && rawPath) {
            const std::filesystem::path dirPath(rawPath);
            CoTaskMemFree(rawPath);
            scanDirectoryRecursive(
                dirPath, 0, kMaxStartMenuScanDepth, false,
                "start_menu", &inspector, out, seenPaths, seenStems, seenTargets);
        }
    }

    const KNOWNFOLDERID desktopFolders[] = {
        FOLDERID_Desktop,
        FOLDERID_PublicDesktop
    };
    for (const auto& folderId : desktopFolders) {
        PWSTR rawPath = nullptr;
        if (SUCCEEDED(SHGetKnownFolderPath(folderId, 0, nullptr, &rawPath)) && rawPath) {
            const std::filesystem::path dirPath(rawPath);
            CoTaskMemFree(rawPath);
            scanDirectoryRecursive(
                dirPath, 0, 1, false,
                "desktop", &inspector, out, seenPaths, seenStems, seenTargets);
        }
    }
}

void InstalledAppIndex::scanAppsFolderShell(
    std::vector<InstalledAppEntry>& out,
    std::unordered_map<std::string, size_t>& seenPaths,
    std::unordered_map<std::string, size_t>& seenStems,
    std::unordered_map<std::string, size_t>& seenTargets) {
    IShellItem* appsFolder = nullptr;
    if (FAILED(SHGetKnownFolderItem(
            kFolderIdAppsFolder,
            KF_FLAG_DONT_VERIFY,
            nullptr,
            __uuidof(IShellItem),
            reinterpret_cast<void**>(&appsFolder))) ||
        !appsFolder) {
        return;
    }

    IEnumShellItems* enumItems = nullptr;
    const HRESULT hrEnum = appsFolder->BindToHandler(
        nullptr,
        kBhidEnumItems,
        __uuidof(IEnumShellItems),
        reinterpret_cast<void**>(&enumItems));
    appsFolder->Release();
    if (FAILED(hrEnum) || !enumItems) {
        return;
    }

    IShellItem* item = nullptr;
    ULONG fetched = 0;
    while (enumItems->Next(1, &item, &fetched) == S_OK && item != nullptr) {
        PWSTR rawDisplay = nullptr;
        PWSTR rawParsing = nullptr;
        const HRESULT hrName = item->GetDisplayName(SIGDN_NORMALDISPLAY, &rawDisplay);
        HRESULT hrParse = item->GetDisplayName(SIGDN_PARENTRELATIVEPARSING, &rawParsing);
        if (FAILED(hrParse) || !rawParsing || rawParsing[0] == L'\0') {
            if (rawParsing) {
                CoTaskMemFree(rawParsing);
                rawParsing = nullptr;
            }
            hrParse = item->GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING, &rawParsing);
        }

        std::string aumidUtf8;
        std::string targetUtf8;
        std::vector<std::string> extraAliases;

        IShellItem2* item2 = nullptr;
        if (SUCCEEDED(item->QueryInterface(__uuidof(IShellItem2), reinterpret_cast<void**>(&item2))) && item2) {
            PROPVARIANT pv;
            PropVariantInit(&pv);
            if (SUCCEEDED(item2->GetProperty(kPkeyAppUserModelId, &pv))) {
                if (pv.vt == VT_LPWSTR && pv.pwszVal && pv.pwszVal[0] != L'\0') {
                    aumidUtf8 = tools3000::core::WinUtils::wstringToUtf8(pv.pwszVal);
                }
                PropVariantClear(&pv);
            }
            PropVariantInit(&pv);
            if (SUCCEEDED(item2->GetProperty(kPkeyKeywords, &pv))) {
                appendPropVariantStrings(pv, extraAliases);
                PropVariantClear(&pv);
            }
            PropVariantInit(&pv);
            if (SUCCEEDED(item2->GetProperty(kPkeyLinkTargetParsingPath, &pv))) {
                if (pv.vt == VT_LPWSTR && pv.pwszVal && pv.pwszVal[0] != L'\0') {
                    std::wstring expanded = expandEnvWide(stripWrappingQuotes(pv.pwszVal));
                    if (!expanded.empty()) {
                        targetUtf8 = tools3000::core::WinUtils::wstringToUtf8(expanded);
                    }
                }
                PropVariantClear(&pv);
            }
            item2->Release();
        }

        item->Release();
        item = nullptr;

        std::wstring displayWide = (SUCCEEDED(hrName) && rawDisplay) ? rawDisplay : L"";
        std::wstring parsingWide = (SUCCEEDED(hrParse) && rawParsing) ? rawParsing : L"";
        if (rawDisplay) CoTaskMemFree(rawDisplay);
        if (rawParsing) CoTaskMemFree(rawParsing);

        while (!displayWide.empty() && std::iswspace(displayWide.back())) {
            displayWide.pop_back();
        }
        if (displayWide.empty() || parsingWide.empty()) {
            continue;
        }

        std::string displayName = tools3000::core::WinUtils::wstringToUtf8(displayWide);
        if (!aumidUtf8.empty()) {
            extractAumidAliases(aumidUtf8, extraAliases);
        }

        std::wstring_view appIdView = parsingWide;
        if (appIdView.starts_with(L"::{")) {
            const size_t closePos = appIdView.find(L"}\\");
            if (closePos != std::wstring_view::npos) {
                appIdView = appIdView.substr(closePos + 2);
            }
        }
        if (appIdView.empty()) {
            continue;
        }

        std::string launchPathUtf8;
        if (isLocalDrivePathWide(appIdView) || appIdView.starts_with(L"\\\\")) {
            launchPathUtf8 = tools3000::core::WinUtils::wstringToUtf8(std::wstring(appIdView));
            if (targetUtf8.empty()) {
                targetUtf8 = launchPathUtf8;
            }
        } else {
            const std::string appIdUtf8 = tools3000::core::WinUtils::wstringToUtf8(std::wstring(appIdView));
            if (toLowerAsciiAndUtf8(appIdUtf8).starts_with("shell:")) {
                launchPathUtf8 = appIdUtf8;
            } else {
                launchPathUtf8 = "shell:AppsFolder\\" + appIdUtf8;
            }
            if (aumidUtf8.empty()) {
                extractAumidAliases(appIdUtf8, extraAliases);
            }
        }

        addOrMergeEntry(
            out, seenPaths, seenStems, seenTargets,
            std::move(displayName),
            std::move(launchPathUtf8),
            "apps_folder",
            std::move(targetUtf8),
            std::move(extraAliases));
    }
    enumItems->Release();
}

void InstalledAppIndex::scanAppPathsRegistry(
    std::vector<InstalledAppEntry>& out,
    std::unordered_map<std::string, size_t>& seenPaths,
    std::unordered_map<std::string, size_t>& seenStems,
    std::unordered_map<std::string, size_t>& seenTargets) {
    scanAppPathsHive(HKEY_LOCAL_MACHINE, out, seenPaths, seenStems, seenTargets);
    scanAppPathsHive(HKEY_CURRENT_USER, out, seenPaths, seenStems, seenTargets);
}

void InstalledAppIndex::scanPortableDirectories(
    const std::vector<std::string>& dirs,
    std::vector<InstalledAppEntry>& out,
    std::unordered_map<std::string, size_t>& seenPaths,
    std::unordered_map<std::string, size_t>& seenStems,
    std::unordered_map<std::string, size_t>& seenTargets) {
    ShortcutInspector inspector;
    for (const auto& dirUtf8 : dirs) {
        if (dirUtf8.empty() || out.size() >= kMaxIndexedApps) {
            continue;
        }
        const std::filesystem::path dirPath = tools3000::core::WinUtils::utf8ToPath(dirUtf8);
        scanDirectoryRecursive(
            dirPath, 0, kMaxPortableScanDepth, true,
            "portable", &inspector, out, seenPaths, seenStems, seenTargets);
    }
}

void InstalledAppIndex::ensureFreshLocked(std::unique_lock<std::mutex>& lock) {
    const uint64_t now = GetTickCount64();
    const bool expired = (m_lastRefreshTickMs == 0 || now < m_lastRefreshTickMs ||
                          (now - m_lastRefreshTickMs) >= kAppRefreshThrottleMs);

    // 1. 缓存有效：0ms 命中
    if (!m_dirty && !m_entries.empty() && !expired) {
        return;
    }

    // 2. Stale-While-Revalidate (SWR)：已有历史缓存且非配置主动变更脏态 ->
    //    立刻 0ms 返回旧缓存，同时在后台低优先级线程静默热更新，彻底消灭 60s 周期同步卡顿。
    if (!m_dirty && !m_entries.empty()) {
        launchAsyncRefreshLocked(m_configVersion, m_portableDirs);
        return;
    }

    // 3. 若后台预热正好正在跑冷扫描，汇合等待至 Phase 1 (Start Menu < 25ms) 发布或整轮完成即立即返回
    if (m_refreshInFlight) {
        m_refreshCv.wait(lock, [this]() {
            return !m_entries.empty() || !m_refreshInFlight || m_shuttingDown.load(std::memory_order_acquire);
        });
        if (!m_entries.empty() && !m_dirty) {
            return;
        }
    }

    // 4. 首次冷启动或便携目录刚变更：释放锁执行磁盘/注册表扫描，再在版本匹配时原子提交
    const uint64_t expectedVersion = m_configVersion;
    const std::vector<std::string> dirsSnapshot = m_portableDirs;
    lock.unlock();
    auto fresh = buildFreshEntries(dirsSnapshot);
    lock.lock();
    if (m_configVersion == expectedVersion) {
        m_entries = std::move(fresh);
        m_lastRefreshTickMs = GetTickCount64();
        m_dirty = false;
    }
}

nlohmann::json InstalledAppIndex::searchEntriesToJson(
    const std::vector<InstalledAppEntry>& entries,
    std::string_view query,
    size_t limit,
    bool allowEmptyQuery,
    bool pinyinEnabled) {
    nlohmann::json out = nlohmann::json::array();
    const std::string trimmed = trimAsciiCopy(query);
    if (trimmed.empty() && !allowEmptyQuery) {
        return out;
    }
    const size_t safeLimit = limit == 0 ? 30u : limit;

    if (trimmed.empty()) {
        std::vector<const InstalledAppEntry*> sorted;
        sorted.reserve(entries.size());
        for (const auto& entry : entries) {
            if (shouldHideAppFromLauncher(entry.stemLower, "") ||
                shouldHideAppFromLauncher(entry.nameLower, "")) {
                continue;
            }
            sorted.push_back(&entry);
        }
        auto sourceOrder = [](const std::string& src) noexcept -> int {
            if (src == "start_menu") return 0;
            if (src == "desktop") return 1;
            if (src == "apps_folder") return 2;
            if (src == "app_paths") return 3;
            return 4;
        };
        std::sort(sorted.begin(), sorted.end(), [&](const InstalledAppEntry* a, const InstalledAppEntry* b) {
            const int oa = sourceOrder(a->source);
            const int ob = sourceOrder(b->source);
            if (oa != ob) return oa < ob;
            return a->nameLower < b->nameLower;
        });
        const size_t take = (std::min)(sorted.size(), safeLimit);
        for (size_t i = 0; i < take; ++i) {
            const auto* entry = sorted[i];
            out.push_back({
                {"name", entry->name},
                {"path", entry->path},
                {"isDirectory", false},
                {"size", 0},
                {"lastWriteTime", 0},
                {"resultType", "app"},
                {"appSource", entry->source},
                {"exactAliasMatch", false},
                {"launcherScore", 500},
                {"matchRank", 500},
                {"dedupStem", entry->stemLower},
                {"runCount", 0},
                {"frecencyScore", 0.0}
            });
        }
        return out;
    }

    const std::string fullLower = toLowerAsciiAndUtf8(trimmed);
    const std::string fullCompact = compactAlphaNumLower(fullLower);
    const auto tokens = splitLowerTokens(trimmed);
    std::vector<std::string> tokenCompacts;
    tokenCompacts.reserve(tokens.size());
    for (const auto& tok : tokens) tokenCompacts.push_back(compactAlphaNumLower(tok));
    std::string homophoneKey;
    std::vector<std::string> tokenHomophones(tokens.size());
    if (pinyinEnabled) {
        homophoneKey = buildHomophoneQueryKey(fullLower);
        for (size_t i = 0; i < tokens.size(); ++i) {
            tokenHomophones[i] = buildHomophoneQueryKey(tokens[i]);
        }
    }

    std::vector<ScoredApp> matches;
    matches.reserve(32);
    for (const auto& entry : entries) {
        if (shouldHideAppFromLauncher(entry.stemLower, fullLower) ||
            shouldHideAppFromLauncher(entry.nameLower, fullLower)) {
            continue;
        }
        ScoredApp evaluated = evaluateAppEntry(
            entry, fullLower, fullCompact, tokens, tokenCompacts, pinyinEnabled,
            homophoneKey, tokenHomophones);
        if (evaluated.score > 0) {
            matches.push_back(evaluated);
        }
    }

    std::sort(matches.begin(), matches.end(), [](const ScoredApp& a, const ScoredApp& b) {
        if (a.exactMatch != b.exactMatch) return a.exactMatch > b.exactMatch;
        if (a.score != b.score) return a.score > b.score;
        return a.entry->nameLower < b.entry->nameLower;
    });

    if (matches.size() > safeLimit) {
        matches.resize(safeLimit);
    }

    for (const auto& m : matches) {
        out.push_back({
            {"name", m.entry->name},
            {"path", m.entry->path},
            {"isDirectory", false},
            {"size", 0},
            {"lastWriteTime", 0},
            {"resultType", "app"},
            {"appSource", m.entry->source},
            {"exactAliasMatch", m.exactMatch},
            {"launcherScore", m.score},
            {"matchRank", m.score},
            {"dedupStem", m.entry->stemLower},
            {"runCount", 0},
            {"frecencyScore", 0.0}
        });
    }
    return out;
}

nlohmann::json InstalledAppIndex::searchLocalApps(
    std::string_view query,
    size_t limit,
    bool allowEmptyQuery,
    bool pinyinEnabled) {
    const std::string trimmed = trimAsciiCopy(query);
    if (trimmed.empty() && !allowEmptyQuery) {
        return nlohmann::json::array();
    }

    std::unique_lock<std::mutex> lock(m_mutex);
    ensureFreshLocked(lock);
    return searchEntriesToJson(m_entries, query, limit, allowEmptyQuery, pinyinEnabled);
}

nlohmann::json InstalledAppIndex::appsForNormalizedKeys(const std::vector<std::string>& keys) {
    nlohmann::json out = nlohmann::json::array();
    if (keys.empty()) return out;
    std::unique_lock<std::mutex> lock(m_mutex);
    ensureFreshLocked(lock);
    std::unordered_map<std::string, const InstalledAppEntry*> byPath;
    byPath.reserve(m_entries.size());
    for (const auto& entry : m_entries) {
        byPath.emplace(LauncherFrecencyStore::normalizeKey(entry.path), &entry);
    }
    for (const auto& key : keys) {
        const auto found = byPath.find(key);
        if (found == byPath.end()) continue;
        const auto* entry = found->second;
        if (shouldHideAppFromLauncher(entry->stemLower, "") ||
            shouldHideAppFromLauncher(entry->nameLower, "")) {
            continue;
        }
        out.push_back({
            {"name", entry->name},
            {"path", entry->path},
            {"isDirectory", false},
            {"size", 0},
            {"lastWriteTime", 0},
            {"resultType", "app"},
            {"appSource", entry->source},
            {"exactAliasMatch", false},
            {"launcherScore", 500},
            {"matchRank", 500},
            {"dedupStem", entry->stemLower}
        });
    }
    return out;
}

// ─────────────────────────────────────────────────────────────────────────────
// LauncherFrecencyStore
// ─────────────────────────────────────────────────────────────────────────────

LauncherFrecencyStore& LauncherFrecencyStore::instance() {
    static LauncherFrecencyStore inst;
    return inst;
}

std::string LauncherFrecencyStore::normalizeKey(std::string_view rawKey) {
    std::string trimmed = trimAsciiCopy(rawKey);
    if (trimmed.empty()) return {};
    std::string lower = toLowerAsciiAndUtf8(trimmed);
    if (lower.starts_with("cmd://") || lower.starts_with("http://") || lower.starts_with("https://")) {
        return lower;
    }
    for (char& ch : lower) {
        if (ch == '/') ch = '\\';
    }
    return lower;
}

double LauncherFrecencyStore::computeScore(const FrecencyRecord& rec, int64_t nowEpochMs) noexcept {
    if (rec.runCount == 0) {
        return 0.0;
    }
    const double cappedCount = static_cast<double>((std::min<uint32_t>)(rec.runCount, 500u));
    const int64_t ageMs = (nowEpochMs > rec.lastRunEpochMs && rec.lastRunEpochMs > 0)
        ? (nowEpochMs - rec.lastRunEpochMs)
        : 0;
    constexpr int64_t kHourMs = 3'600'000ll;
    constexpr int64_t kDayMs = 24ll * kHourMs;
    double recencyBonus = 40.0;
    if (ageMs <= kDayMs) {
        recencyBonus = 500.0;
    } else if (ageMs <= 7ll * kDayMs) {
        recencyBonus = 350.0;
    } else if (ageMs <= 30ll * kDayMs) {
        recencyBonus = 180.0;
    }
    return cappedCount * 100.0 + recencyBonus;
}

std::filesystem::path LauncherFrecencyStore::resolveStoragePathLocked() const {
    if (!m_customStoragePath.empty()) {
        return m_customStoragePath;
    }
    return tools3000::core::WinUtils::getAppDataDirectory() / L"launcher_frecency.json";
}

bool readSourceFileTime(const std::filesystem::path& filePath, FILETIME& out) noexcept {
    WIN32_FILE_ATTRIBUTE_DATA data{};
    if (!GetFileAttributesExW(filePath.c_str(), GetFileExInfoStandard, &data)) {
        return false;
    }
    out = data.ftLastWriteTime;
    return true;
}

bool fileTimesEqual(const FILETIME& a, const FILETIME& b) noexcept {
    return a.dwLowDateTime == b.dwLowDateTime && a.dwHighDateTime == b.dwHighDateTime;
}

void mergeFrecencyRecord(FrecencyRecord& into, const FrecencyRecord& from) noexcept {
    into.runCount = (std::max)(into.runCount, from.runCount);
    if (from.lastRunEpochMs > into.lastRunEpochMs) {
        into.lastRunEpochMs = from.lastRunEpochMs;
    }
}

std::unordered_map<std::string, FrecencyRecord> loadFrecencyRecordsFromDisk(
    const std::filesystem::path& filePath) {
    std::unordered_map<std::string, FrecencyRecord> out;
    std::string raw;
    if (!readWholeFileUtf8Wide(filePath, raw)) {
        return out;
    }
    try {
        const auto parsed = nlohmann::json::parse(raw);
        if (!parsed.is_object()) return out;
        const auto& entries = parsed.contains("entries") && parsed["entries"].is_object()
            ? parsed["entries"]
            : parsed;
        for (const auto& [k, v] : entries.items()) {
            if (!v.is_object()) continue;
            const std::string norm = LauncherFrecencyStore::normalizeKey(k);
            if (norm.empty()) continue;
            FrecencyRecord rec;
            rec.runCount = v.value("runCount", 0u);
            rec.lastRunEpochMs = v.value("lastRunEpochMs", int64_t{0});
            if (rec.runCount > 0) {
                out.emplace(norm, rec);
            }
        }
    } catch (...) {
    }
    return out;
}

void LauncherFrecencyStore::maybeReloadFromDiskLocked() {
    const auto filePath = resolveStoragePathLocked();
    FILETIME ft{};
    const bool haveFile = readSourceFileTime(filePath, ft);
    if (m_loaded && m_haveSourceFileTime && haveFile && fileTimesEqual(ft, m_sourceFileTime)) {
        return;
    }
    auto disk = loadFrecencyRecordsFromDisk(filePath);
    if (!m_loaded) {
        m_records = std::move(disk);
    } else {
        for (const auto& [key, rec] : disk) {
            mergeFrecencyRecord(m_records[key], rec);
        }
    }
    pruneLocked();
    if (haveFile) {
        m_sourceFileTime = ft;
        m_haveSourceFileTime = true;
    }
    m_loaded = true;
}

void LauncherFrecencyStore::ensureLoadedLocked() {
    maybeReloadFromDiskLocked();
}

void LauncherFrecencyStore::waitForPersistWorker(std::unique_lock<std::mutex>& lock) {
    while (m_persistInFlight.load(std::memory_order_acquire)) {
        lock.unlock();
        Sleep(2);
        lock.lock();
    }
}

void LauncherFrecencyStore::pruneLocked() {
    if (m_records.size() <= kMaxFrecencyRecords) {
        return;
    }
    std::vector<std::pair<std::string, FrecencyRecord>> items;
    items.reserve(m_records.size());
    for (const auto& [k, v] : m_records) {
        items.emplace_back(k, v);
    }
    const int64_t now = currentEpochMs();
    std::sort(items.begin(), items.end(), [now](const auto& a, const auto& b) {
        const double sa = computeScore(a.second, now);
        const double sb = computeScore(b.second, now);
        if (sa != sb) return sa > sb;
        return a.second.lastRunEpochMs > b.second.lastRunEpochMs;
    });
    items.resize(kMaxFrecencyRecords);
    m_records.clear();
    for (auto& [k, v] : items) {
        m_records.emplace(std::move(k), v);
    }
}

bool LauncherFrecencyStore::persistMergedToDisk(
    const std::unordered_map<std::string, FrecencyRecord>& snapshot) const {
    HANDLE mergeMux = CreateMutexW(nullptr, FALSE, L"Local\\Tools3000LauncherFrecencyV1");
    if (mergeMux) {
        WaitForSingleObject(mergeMux, 30000);
    }
    const auto filePath = resolveStoragePathLocked();
    std::unordered_map<std::string, FrecencyRecord> merged = snapshot;
    for (const auto& [key, rec] : loadFrecencyRecordsFromDisk(filePath)) {
        mergeFrecencyRecord(merged[key], rec);
    }
    nlohmann::json root;
    root["version"] = 1;
    nlohmann::json entries = nlohmann::json::object();
    for (const auto& [k, v] : merged) {
        entries[k] = {
            {"runCount", v.runCount},
            {"lastRunEpochMs", v.lastRunEpochMs}
        };
    }
    root["entries"] = std::move(entries);
    const bool ok = tools3000::common::atomicWriteFileWithFlush(filePath.wstring(), root.dump());
    if (mergeMux) {
        ReleaseMutex(mergeMux);
        CloseHandle(mergeMux);
    }
    return ok;
}

bool LauncherFrecencyStore::persistLocked() const {
    return persistMergedToDisk(m_records);
}

void LauncherFrecencyStore::schedulePersistLocked() {
    if (m_persistInFlight.exchange(true, std::memory_order_acq_rel)) {
        return;
    }
    const auto snapshot = m_records;
    const auto path = resolveStoragePathLocked();
    std::thread([this, snapshot, path]() {
        (void)persistMergedToDisk(snapshot);
        std::lock_guard<std::mutex> lock(m_mutex);
        FILETIME ft{};
        if (readSourceFileTime(path, ft)) {
            m_sourceFileTime = ft;
            m_haveSourceFileTime = true;
        }
        m_persistInFlight.store(false, std::memory_order_release);
    }).detach();
}

void LauncherFrecencyStore::recordRun(std::string_view rawKey, int64_t nowEpochMsOverride) {
    const std::string key = normalizeKey(rawKey);
    if (key.empty()) return;
    const int64_t now = nowEpochMsOverride > 0 ? nowEpochMsOverride : currentEpochMs();
    std::lock_guard<std::mutex> lock(m_mutex);
    ensureLoadedLocked();
    auto& rec = m_records[key];
    if (rec.runCount < 1'000'000u) {
        ++rec.runCount;
    }
    rec.lastRunEpochMs = now;
    pruneLocked();
    m_dirty = true;
    schedulePersistLocked();
}

FrecencyRecord LauncherFrecencyStore::lookup(std::string_view rawKey) {
    const std::string key = normalizeKey(rawKey);
    if (key.empty()) return {};
    std::lock_guard<std::mutex> lock(m_mutex);
    ensureLoadedLocked();
    const auto it = m_records.find(key);
    return it != m_records.end() ? it->second : FrecencyRecord{};
}

double LauncherFrecencyStore::scoreFor(std::string_view rawKey, int64_t nowEpochMsOverride) {
    const auto rec = lookup(rawKey);
    const int64_t now = nowEpochMsOverride > 0 ? nowEpochMsOverride : currentEpochMs();
    return computeScore(rec, now);
}

std::vector<std::string> LauncherFrecencyStore::topKeys(size_t limit) {
    if (limit == 0) return {};
    std::lock_guard<std::mutex> lock(m_mutex);
    ensureLoadedLocked();
    std::vector<std::pair<std::string, double>> ranked;
    ranked.reserve(m_records.size());
    const int64_t now = currentEpochMs();
    for (const auto& [key, rec] : m_records) {
        ranked.emplace_back(key, computeScore(rec, now));
    }
    std::sort(ranked.begin(), ranked.end(), [](const auto& a, const auto& b) {
        return a.second > b.second;
    });
    if (ranked.size() > limit) ranked.resize(limit);
    std::vector<std::string> out;
    out.reserve(ranked.size());
    for (const auto& item : ranked) out.push_back(item.first);
    return out;
}

void LauncherFrecencyStore::applyToResults(nlohmann::json& resultsArray, int64_t nowEpochMsOverride) {
    if (!resultsArray.is_array() || resultsArray.empty()) {
        return;
    }
    const int64_t now = nowEpochMsOverride > 0 ? nowEpochMsOverride : currentEpochMs();
    std::lock_guard<std::mutex> lock(m_mutex);
    ensureLoadedLocked();
    for (auto& item : resultsArray) {
        if (!item.is_object()) continue;
        const std::string path = item.value("path", "");
        if (path.empty()) continue;
        const std::string key = normalizeKey(path);
        const auto it = m_records.find(key);
        uint32_t effectiveRunCount = item.value("runCount", 0u);
        double frecency = item.value("frecencyScore", 0.0);
        if (it != m_records.end()) {
            effectiveRunCount = (std::max)(effectiveRunCount, it->second.runCount);
            frecency = (std::max)(frecency, computeScore(it->second, now));
        } else if (effectiveRunCount > 0 && frecency <= 0.0) {
            FrecencyRecord synthetic{effectiveRunCount, now};
            frecency = computeScore(synthetic, now) * 0.5;
        }
        item["runCount"] = effectiveRunCount;
        item["frecencyScore"] = frecency;
    }
}

void LauncherFrecencyStore::flush() {
    std::unique_lock<std::mutex> lock(m_mutex);
    waitForPersistWorker(lock);
    if (!m_dirty) return;
    if (persistLocked()) {
        m_dirty = false;
        FILETIME ft{};
        const auto filePath = resolveStoragePathLocked();
        if (readSourceFileTime(filePath, ft)) {
            m_sourceFileTime = ft;
            m_haveSourceFileTime = true;
        }
    }
}

void LauncherFrecencyStore::clearCache() {
    std::unique_lock<std::mutex> lock(m_mutex);
    waitForPersistWorker(lock);
    if (m_dirty) {
        (void)persistLocked();
        m_dirty = false;
    }
    m_records.clear();
    m_loaded = false;
    m_haveSourceFileTime = false;
}

void LauncherFrecencyStore::setStoragePathForTesting(const std::filesystem::path& path) {
    std::lock_guard<std::mutex> lock(m_mutex);
    m_customStoragePath = path;
    m_records.clear();
    m_loaded = false;
    m_dirty = false;
}

void LauncherFrecencyStore::resetForTesting() {
    std::unique_lock<std::mutex> lock(m_mutex);
    waitForPersistWorker(lock);
    m_records.clear();
    m_customStoragePath.clear();
    m_loaded = false;
    m_dirty = false;
    m_haveSourceFileTime = false;
}

// ─────────────────────────────────────────────────────────────────────────────
// 3 档可配置结果优先级融合与去重引擎
// ─────────────────────────────────────────────────────────────────────────────

nlohmann::json fuseSearchResults(
    const nlohmann::json& filesJson,
    const nlohmann::json& appsJson,
    const nlohmann::json& commandsJson,
    const nlohmann::json& bookmarksJson,
    const FusionOptions& options) {
    // 1. 收集并规范化启动项（系统命令 + 本地已安装应用）
    std::vector<nlohmann::json> launchers;
    std::unordered_map<std::string, size_t> launcherPathIdx;
    std::unordered_map<std::string, size_t> appStemIdx;

    auto ingestLaunchers = [&](const nlohmann::json& src, const char* defaultType) {
        if (!src.is_array()) return;
        for (const auto& rawItem : src) {
            if (!rawItem.is_object()) continue;
            nlohmann::json item = rawItem;
            if (!item.contains("resultType") || !item["resultType"].is_string()) {
                item["resultType"] = defaultType;
            }
            const std::string pathKey = normalizePathForDedup(item.value("path", ""));
            if (!pathKey.empty() && launcherPathIdx.find(pathKey) != launcherPathIdx.end()) {
                continue;
            }
            const size_t idx = launchers.size();
            if (!pathKey.empty()) {
                launcherPathIdx.emplace(pathKey, idx);
            }
            if (item.value("resultType", "") == "app") {
                std::string stem = item.value("dedupStem", "");
                if (stem.empty()) {
                    stem = stripKnownAppExtensionLower(item.value("name", ""));
                }
                if (!stem.empty()) {
                    appStemIdx.try_emplace(stem, idx);
                }
            }
            launchers.push_back(std::move(item));
        }
    };

    ingestLaunchers(commandsJson, "command");
    ingestLaunchers(appsJson, "app");

    // 2. 过滤服务端文件结果中的重复项（严格仅去重同路径或 StartMenu/AppsFolder 应用影子，绝不误删同名文档）
    std::vector<nlohmann::json> files;
    std::unordered_set<std::string> seenFilePaths;
    if (filesJson.is_array()) {
        files.reserve(filesJson.size());
        for (const auto& rawFile : filesJson) {
            if (!rawFile.is_object()) continue;
            const std::string pathKey = normalizePathForDedup(rawFile.value("path", ""));
            if (!pathKey.empty()) {
                auto lpIt = launcherPathIdx.find(pathKey);
                if (lpIt != launcherPathIdx.end()) {
                    auto& existing = launchers[lpIt->second];
                    const uint32_t mergedRuns = (std::max)(
                        existing.value("runCount", 0u), rawFile.value("runCount", 0u));
                    const double mergedFrecency = (std::max)(
                        existing.value("frecencyScore", 0.0), rawFile.value("frecencyScore", 0.0));
                    existing["runCount"] = mergedRuns;
                    existing["frecencyScore"] = mergedFrecency;
                    continue;
                }
                if (!seenFilePaths.insert(pathKey).second) {
                    continue;
                }
            }
            if (isServiceAppShadowCandidate(rawFile)) {
                const std::string stem = stripKnownAppExtensionLower(rawFile.value("name", ""));
                auto stemIt = appStemIdx.find(stem);
                if (stemIt != appStemIdx.end()) {
                    auto& existing = launchers[stemIt->second];
                    const uint32_t mergedRuns = (std::max)(
                        existing.value("runCount", 0u), rawFile.value("runCount", 0u));
                    const double mergedFrecency = (std::max)(
                        existing.value("frecencyScore", 0.0), rawFile.value("frecencyScore", 0.0));
                    existing["runCount"] = mergedRuns;
                    existing["frecencyScore"] = mergedFrecency;
                    continue;
                }
            }
            nlohmann::json item = rawFile;
            if (!item.contains("resultType") || !item["resultType"].is_string()) {
                item["resultType"] = "file";
            }
            files.push_back(std::move(item));
        }
    }

    // 3. 收集并去重书签结果
    std::vector<nlohmann::json> bookmarks;
    if (bookmarksJson.is_array()) {
        bookmarks.reserve(bookmarksJson.size());
        std::unordered_set<std::string> seenUrls;
        for (const auto& rawBm : bookmarksJson) {
            if (!rawBm.is_object()) continue;
            const std::string urlKey = toLowerAsciiAndUtf8(rawBm.value("path", ""));
            if (!urlKey.empty() && !seenUrls.insert(urlKey).second) {
                continue;
            }
            nlohmann::json item = rawBm;
            item["resultType"] = "bookmark";
            bookmarks.push_back(std::move(item));
        }
        std::stable_sort(bookmarks.begin(), bookmarks.end(), [](const nlohmann::json& a, const nlohmann::json& b) {
            const double fa = a.value("frecencyScore", 0.0);
            const double fb = b.value("frecencyScore", 0.0);
            if (fa != fb) return fa > fb;
            return a.value("matchRank", 0) > b.value("matchRank", 0);
        });
    }

    // 4. 启动项内部确定性排序（精确别名 -> 综合分 [launcherScore + frecencyScore] -> 命令优先 -> 名称字典序）
    auto launcherEffectiveScore = [](const nlohmann::json& item) -> double {
        const double base = static_cast<double>(
            item.value("launcherScore", item.value("matchRank", 0)));
        const double frecency = item.value("frecencyScore", 0.0);
        return base + frecency;
    };

    std::stable_sort(launchers.begin(), launchers.end(), [&](const nlohmann::json& a, const nlohmann::json& b) {
        const bool exactA = a.value("exactAliasMatch", false);
        const bool exactB = b.value("exactAliasMatch", false);
        if (exactA != exactB) return exactA > exactB;
        const double sa = launcherEffectiveScore(a);
        const double sb = launcherEffectiveScore(b);
        if (sa != sb) return sa > sb;
        const bool cmdA = a.value("resultType", "") == "command";
        const bool cmdB = b.value("resultType", "") == "command";
        if (cmdA != cmdB) return cmdA > cmdB;
        return toLowerAsciiAndUtf8(a.value("name", "")) < toLowerAsciiAndUtf8(b.value("name", ""));
    });

    // 5. 按 3 档配置切分顶栏与尾部启动项 / 高相关精选书签与弱匹配书签，
    //    并为顶栏置顶项标注 `topHitPinned=true`，确保前端文件列排序（如按文件名/大小/修改时间）
    //    绝不将「全部」视图顶部的高置信应用与书签打散沉底（对齐 Raycast / Spotlight / Listary）。
    std::vector<nlohmann::json> topLaunchers;
    std::vector<nlohmann::json> tailLaunchers;
    std::vector<nlohmann::json> topBookmarks;
    std::vector<nlohmann::json> tailBookmarks;

    if (options.profile == RankingProfile::LauncherFirst) {
        for (auto& item : launchers) {
            item["topHitPinned"] = true;
            topLaunchers.push_back(std::move(item));
        }
        for (auto& bm : bookmarks) {
            const int bmRank = bm.value("matchRank", 0);
            const double bmFrec = bm.value("frecencyScore", 0.0);
            if (bmRank >= options.balancedBookmarkScoreThreshold ||
                bmFrec >= options.balancedBookmarkFrecencyThreshold) {
                bm["topHitPinned"] = true;
                topBookmarks.push_back(std::move(bm));
            } else {
                tailBookmarks.push_back(std::move(bm));
            }
        }
    } else if (options.profile == RankingProfile::FilesFirst) {
        for (auto& item : launchers) {
            const bool isExact = item.value("exactAliasMatch", false);
            if (isExact && topLaunchers.size() < options.balancedTopLauncherCap) {
                item["topHitPinned"] = true;
                topLaunchers.push_back(std::move(item));
            } else {
                tailLaunchers.push_back(std::move(item));
            }
        }
        tailBookmarks = std::move(bookmarks);
    } else {
        // RankingProfile::BalancedFrecency（默认推荐）：
        //   高置信应用/命令 (Cap=3) -> 高相关精选书签 (Cap=3) -> 本地文件 -> 其余弱相关书签/应用
        for (auto& item : launchers) {
            const bool isExact = item.value("exactAliasMatch", false);
            const int baseScore = item.value("launcherScore", item.value("matchRank", 0));
            const double frecency = item.value("frecencyScore", 0.0);
            const bool qualifiesForTop = isExact ||
                baseScore >= options.balancedScoreThreshold ||
                frecency >= options.balancedFrecencyThreshold;
            if (qualifiesForTop && topLaunchers.size() < options.balancedTopLauncherCap) {
                item["topHitPinned"] = true;
                topLaunchers.push_back(std::move(item));
            } else {
                tailLaunchers.push_back(std::move(item));
            }
        }
        for (auto& bm : bookmarks) {
            const int bmRank = bm.value("matchRank", 0);
            const double bmFrec = bm.value("frecencyScore", 0.0);
            const bool qualifiesForTop =
                bmRank >= options.balancedBookmarkScoreThreshold ||
                bmFrec >= options.balancedBookmarkFrecencyThreshold;
            if (qualifiesForTop && topBookmarks.size() < options.balancedTopBookmarkCap) {
                bm["topHitPinned"] = true;
                topBookmarks.push_back(std::move(bm));
            } else {
                tailBookmarks.push_back(std::move(bm));
            }
        }
    }

    // 6. 拼装最终结果（受 maxTotalResults 约束）
    nlohmann::json merged = nlohmann::json::array();
    const size_t limit = options.maxTotalResults == 0 ? 100u : options.maxTotalResults;
    auto pushCapped = [&](nlohmann::json&& item) {
        if (merged.size() < limit) {
            merged.push_back(std::move(item));
        }
    };

    for (auto& item : topLaunchers) {
        pushCapped(std::move(item));
    }
    for (auto& bm : topBookmarks) {
        pushCapped(std::move(bm));
    }

    if (options.profile == RankingProfile::FilesFirst) {
        for (auto& f : files) {
            pushCapped(std::move(f));
        }
        for (auto& item : tailLaunchers) {
            pushCapped(std::move(item));
        }
        for (auto& bm : tailBookmarks) {
            pushCapped(std::move(bm));
        }
    } else {
        const size_t leadFiles = (std::min)(files.size(), options.maxLeadFilesBeforeBookmarks);
        for (size_t i = 0; i < leadFiles; ++i) {
            pushCapped(std::move(files[i]));
        }
        for (auto& bm : tailBookmarks) {
            pushCapped(std::move(bm));
        }
        for (size_t i = leadFiles; i < files.size(); ++i) {
            pushCapped(std::move(files[i]));
        }
        for (auto& item : tailLaunchers) {
            pushCapped(std::move(item));
        }
    }

    return merged;
}

namespace {

namespace launcher_backend_detail {

using tools3000::search::LauncherActivationResult;
using tools3000::search::LauncherActivationStatus;
using tools3000::search::LauncherDiskQuery;
using tools3000::search::LauncherRow;

std::wstring utf8ToWide(const std::string& text) {
    return tools3000::core::WinUtils::utf8ToWstring(text);
}

std::string wideToUtf8(const std::wstring& text) {
    return tools3000::core::WinUtils::wstringToUtf8(text);
}

std::string lowerAscii(std::string text) {
    for (char& ch : text) {
        if (ch >= 'A' && ch <= 'Z') ch = static_cast<char>(ch - 'A' + 'a');
    }
    return text;
}

std::wstring lowerWide(std::wstring text) {
    if (!text.empty()) CharLowerBuffW(text.data(), static_cast<DWORD>(text.size()));
    return text;
}

bool preferChinese() {
    const std::string lang = tools3000::core::ConfigManager::instance().get<std::string>(
        "/general/language", "zh-CN");
    return lang.empty() || (lang.size() >= 2 && (lang[0] == 'z' || lang[0] == 'Z'));
}

std::string launcherDefaultCategory() {
    return tools3000::core::ConfigManager::instance().get<std::string>(
        "/search/defaultCategory", "app");
}

bool launcherPinyinEnabled() {
    return tools3000::search::resolveEffectivePinyinEnabled(
        tools3000::core::ConfigManager::instance());
}

bool takeColonPrefix(const std::string& query, std::string_view keyword, std::string& rest) {
    const size_t offset = tools3000::search::text_match::matchColonPrefixLength(query, keyword);
    if (offset == 0) return false;
    rest = query.substr(offset);
    while (!rest.empty() && (rest.front() == ' ' || rest.front() == '\t')) rest.erase(rest.begin());
    return true;
}

bool startsWith(const std::string& text, std::string_view prefix) {
    return text.size() >= prefix.size() && text.compare(0, prefix.size(), prefix) == 0;
}

LauncherDiskQuery diskServiceQuery(const std::string& query) {
    LauncherDiskQuery result;
    std::string serviceQuery;
    std::string rest;
    bool filesOnly = false;
    bool bothNames = false;

    // c: is content search, but c:\ / c：\ is a drive path and must win first.
    if (tools3000::search::text_match::isDriveLetterPathPrefix(query)) {
        result.matched = true;
        result.everythingQuery = query;
        return result;
    }
    if (query.size() >= 2 && query[0] == '\\' && query[1] == '\\') {
        result.matched = true;
        result.everythingQuery = query;
        return result;
    }

    struct Item { const char* key; const char* canonical; bool files; };
    static constexpr Item kKeys[] = {
        {"content", "content", false}, {"file", "file", true}, {"folder", "folder", false},
        {"regex", "regex", false}, {"path", "path", false}, {"parent", "parent", false},
        {"ext", "ext", false}, {"size", "size", false}, {"date", "date", false},
        {"code", "code", false}, {"doc", "doc", false}, {"pic", "pic", false},
        {"dir", "dir", false}, {"dm", "dm", false}, {"c", "c", false}
    };
    for (const auto& item : kKeys) {
        if (!takeColonPrefix(query, item.key, rest)) continue;
        filesOnly = item.files;
        serviceQuery = std::string(item.canonical) + ":" + rest;
        result.matched = true;
        result.everythingQuery = rest.empty() ? std::string{}
            : (serviceQuery.rfind("c:", 0) == 0 ? "content:" + rest : serviceQuery);
        return result;
    }
    if (takeColonPrefix(query, "文件", rest)) {
        filesOnly = true;
        result.matched = true;
        result.everythingQuery = rest.empty() ? std::string{} : "file:" + rest;
        return result;
    }
    if (takeColonPrefix(query, "内容", rest) || takeColonPrefix(query, "文档内容", rest)) {
        filesOnly = false;
        result.matched = true;
        result.everythingQuery = rest.empty() ? std::string{} : "content:" + rest;
        return result;
    }
    if (takeColonPrefix(query, "文件夹", rest)) {
        filesOnly = false;
        result.matched = true;
        result.everythingQuery = rest.empty() ? std::string{} : "folder:" + rest;
        return result;
    }
    if (takeColonPrefix(query, "f", rest) &&
        (rest.empty() || (rest[0] != '\\' && rest[0] != '/'))) {
        filesOnly = false;
        bothNames = true;
        result.matched = true;
        result.everythingQuery = rest;
        return result;
    }
    (void)filesOnly;
    (void)bothNames;
    return result;
}

bool isFilesystemPath(const std::wstring& text) {
    if (text.size() >= 3 && text[1] == L':' && (text[2] == L'\\' || text[2] == L'/')) return true;
    return text.size() >= 2 && text[0] == L'\\' && text[1] == L'\\';
}

std::wstring leafName(std::wstring path) {
    while (!path.empty() && (path.back() == L'\\' || path.back() == L'/')) path.pop_back();
    const auto pos = path.find_last_of(L"\\/");
    if (pos != std::wstring::npos) path.erase(0, pos + 1);
    const auto dot = path.find_last_of(L'.');
    if (dot != std::wstring::npos && dot > 0) path.erase(dot);
    return path;
}

std::wstring parentLeaf(const std::wstring& path) {
    std::wstring trimmed = path;
    while (!trimmed.empty() && (trimmed.back() == L'\\' || trimmed.back() == L'/')) trimmed.pop_back();
    const auto slash = trimmed.find_last_of(L"\\/");
    if (slash == std::wstring::npos) return {};
    trimmed.erase(slash);
    while (!trimmed.empty() && (trimmed.back() == L'\\' || trimmed.back() == L'/')) trimmed.pop_back();
    const auto parent = trimmed.find_last_of(L"\\/");
    if (parent == std::wstring::npos) return trimmed.size() <= 3 ? std::wstring{} : trimmed;
    return trimmed.substr(parent + 1);
}

std::wstring displayTitle(std::wstring name) {
    if (name.find(L'\\') != std::wstring::npos || name.find(L'/') != std::wstring::npos ||
        isFilesystemPath(name)) {
        name = leafName(name);
    }
    return name;
}

std::wstring everythingExe() {
    static std::wstring cached;
    static bool resolved = false;
    if (resolved) return cached;
    resolved = true;
    auto readable = [](const wchar_t* path) {
        if (!path || !path[0]) return false;
        const DWORD attrs = GetFileAttributesW(path);
        return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0;
    };
    for (const HKEY root : {HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE}) {
        for (const wchar_t* subKey : {L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Everything.exe",
                                      L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Everything.exe"}) {
            HKEY key = nullptr;
            if (RegOpenKeyExW(root, subKey, 0, KEY_QUERY_VALUE, &key) != ERROR_SUCCESS) continue;
            wchar_t buffer[32768]{};
            DWORD bytes = sizeof(buffer);
            DWORD type = 0;
            const LSTATUS status = RegQueryValueExW(
                key, nullptr, nullptr, &type, reinterpret_cast<BYTE*>(buffer), &bytes);
            RegCloseKey(key);
            if (status == ERROR_SUCCESS && (type == REG_SZ || type == REG_EXPAND_SZ) && readable(buffer)) {
                cached = buffer;
                return cached;
            }
        }
    }
    const wchar_t* candidates[] = {
        L"C:\\Program Files\\Everything\\Everything.exe",
        L"C:\\Program Files (x86)\\Everything\\Everything.exe",
    };
    for (const wchar_t* candidate : candidates) {
        if (readable(candidate)) {
            cached = candidate;
            return cached;
        }
    }
    return cached;
}

bool openEverything(const std::wstring& search) {
    const std::wstring exe = everythingExe();
    if (exe.empty()) return false;
    std::wstring sanitized;
    sanitized.reserve(search.size());
    for (wchar_t ch : search) {
        if (ch == L'"' || ch == L'\r' || ch == L'\n') sanitized.push_back(L' ');
        else sanitized.push_back(ch);
    }
    std::wstring params;
    if (!sanitized.empty()) params = L"-search \"" + sanitized + L"\"";
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpFile = exe.c_str();
    info.lpParameters = params.empty() ? nullptr : params.c_str();
    info.nShow = SW_SHOWNORMAL;
    return ShellExecuteExW(&info) == TRUE;
}

bool openPath(const std::string& path) {
    if (startsWith(path, "cmd://")) {
        const std::string id = tools3000::search::SystemCommandCatalog::extractCommandIdFromUri(path);
        return tools3000::search::SystemCommandCatalog::executeWhitelistedCommand(id, false);
    }
    const std::wstring wide = utf8ToWide(path);
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpFile = wide.c_str();
    info.nShow = SW_SHOWNORMAL;
    return ShellExecuteExW(&info) == TRUE;
}

bool runCommandLine(const std::wstring& command) {
    if (command.empty()) return false;
    int argc = 0;
    wchar_t** argv = CommandLineToArgvW(command.c_str(), &argc);
    if (!argv || argc <= 0) {
        const bool ok = openPath(wideToUtf8(command));
        if (argv) LocalFree(argv);
        return ok;
    }
    std::wstring params;
    for (int i = 1; i < argc; ++i) {
        if (!params.empty()) params.push_back(L' ');
        if (wcschr(argv[i], L' ') != nullptr) {
            params.push_back(L'"');
            params += argv[i];
            params.push_back(L'"');
        } else {
            params += argv[i];
        }
    }
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpFile = argv[0];
    info.lpParameters = params.empty() ? nullptr : params.c_str();
    info.nShow = SW_SHOWNORMAL;
    const bool ok = ShellExecuteExW(&info) == TRUE;
    LocalFree(argv);
    return ok;
}

void scanUninstallCommands(std::unordered_map<std::wstring, std::wstring>& out) {
    auto scan = [&out](HKEY root, const wchar_t* path) {
        HKEY key = nullptr;
        if (RegOpenKeyExW(root, path, 0, KEY_READ, &key) != ERROR_SUCCESS) return;
        for (DWORD index = 0;; ++index) {
            wchar_t subKey[256]{};
            DWORD subKeyLen = static_cast<DWORD>(std::size(subKey));
            const LSTATUS itemStatus = RegEnumKeyExW(
                key, index, subKey, &subKeyLen, nullptr, nullptr, nullptr, nullptr);
            if (itemStatus == ERROR_NO_MORE_ITEMS) break;
            if (itemStatus != ERROR_SUCCESS) continue;
            HKEY item = nullptr;
            if (RegOpenKeyExW(key, subKey, 0, KEY_READ, &item) != ERROR_SUCCESS) continue;
            wchar_t display[512]{};
            DWORD displayType = 0;
            DWORD displayBytes = sizeof(display);
            const bool hasDisplay = RegQueryValueExW(
                item, L"DisplayName", nullptr, &displayType,
                reinterpret_cast<BYTE*>(display), &displayBytes) == ERROR_SUCCESS &&
                (displayType == REG_SZ || displayType == REG_EXPAND_SZ);
            wchar_t command[2048]{};
            DWORD commandType = 0;
            DWORD commandBytes = sizeof(command);
            const bool hasCommand = RegQueryValueExW(
                item, L"UninstallString", nullptr, &commandType,
                reinterpret_cast<BYTE*>(command), &commandBytes) == ERROR_SUCCESS &&
                (commandType == REG_SZ || commandType == REG_EXPAND_SZ);
            DWORD systemComponent = 0;
            DWORD systemComponentBytes = sizeof(systemComponent);
            RegQueryValueExW(item, L"SystemComponent", nullptr, nullptr,
                             reinterpret_cast<BYTE*>(&systemComponent), &systemComponentBytes);
            RegCloseKey(item);
            if (!hasDisplay || !hasCommand || command[0] == L'\0' || systemComponent == 1) continue;
            wchar_t expanded[2048]{};
            ExpandEnvironmentStringsW(command, expanded, static_cast<DWORD>(std::size(expanded)));
            std::wstring keyName = lowerWide(display);
            if (!keyName.empty() && out.find(keyName) == out.end()) {
                out.emplace(std::move(keyName), expanded);
            }
        }
        RegCloseKey(key);
    };
    scan(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    scan(HKEY_LOCAL_MACHINE, L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    scan(HKEY_CURRENT_USER, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
}

// Registry uninstall cache: queries only read the current immutable snapshot
// and never wait for a scan. Warmup/refresh runs on one owned background
// worker (no detached threads), commits atomically and is joined on shutdown.
class UninstallCommandCache final {
public:
    using CommandMap = std::unordered_map<std::wstring, std::wstring>;

    static UninstallCommandCache& instance() {
        static UninstallCommandCache cache;
        return cache;
    }

    void warmup() { requestRefresh(); }

    bool ready() const noexcept { return m_ready.load(std::memory_order_acquire); }
    std::uint64_t generation() const noexcept { return m_generation.load(std::memory_order_acquire); }

    // Never waits for the background scan. Returns the best cached command
    // (empty while no snapshot exists or when the cached lookup is ambiguous).
    std::wstring find(const std::wstring& appName) {
        if (appName.size() < 2) return {};
        const std::wstring key = lowerWide(appName);

        std::shared_ptr<const CommandMap> snapshot;
        bool stale = false;
        {
            std::lock_guard lock(m_snapshotMutex);
            snapshot = m_commands;
            stale = !snapshot || isStaleLocked();
        }
        if (stale) requestRefresh();
        if (!snapshot) return {};

        const auto exact = snapshot->find(key);
        if (exact != snapshot->end()) return exact->second;
        const std::wstring* matched = nullptr;
        for (const auto& [display, command] : *snapshot) {
            if (!uninstallDisplayMatchesForCache(display, key)) continue;
            if (matched) return {};
            matched = &command;
        }
        return matched ? *matched : std::wstring{};
    }

    void shutdown() {
        m_stopping.store(true, std::memory_order_release);
        std::thread workerToJoin;
        {
            std::lock_guard lock(m_workerMutex);
            workerToJoin = std::move(m_worker);
        }
        if (workerToJoin.joinable()) workerToJoin.join();
        m_workerRunning.store(false, std::memory_order_release);
    }

private:
    UninstallCommandCache() = default;
    ~UninstallCommandCache() { shutdown(); }

    static bool uninstallDisplayMatchesForCache(const std::wstring& display, const std::wstring& app) {
        if (display == app) return true;
        if (app.size() < 2 || display.size() <= app.size()) return false;
        if (display.compare(0, app.size(), app) != 0) return false;
        const wchar_t sep = display[app.size()];
        if (sep != L' ' && sep != L'(') return false;
        bool versionHint = display.find(L"版本", app.size()) != std::wstring::npos;
        for (size_t i = app.size(); i < display.size() && !versionHint; ++i) {
            if (display[i] >= L'0' && display[i] <= L'9') versionHint = true;
        }
        return versionHint;
    }

    bool isStaleLocked() const noexcept {
        constexpr uint64_t kRefreshTtlMs = 5ULL * 60ULL * 1000ULL;
        const uint64_t now = GetTickCount64();
        if (m_loadedTickMs == 0 || now < m_loadedTickMs) return true;
        return (now - m_loadedTickMs) >= kRefreshTtlMs;
    }

    void requestRefresh() {
        std::lock_guard workerLock(m_workerMutex);
        if (m_stopping.load(std::memory_order_acquire)) return;
        if (m_workerRunning.load(std::memory_order_acquire)) return;
        {
            std::lock_guard lock(m_snapshotMutex);
            if (m_commands && !isStaleLocked()) return;
        }
        if (m_worker.joinable()) m_worker.join();
        m_workerRunning.store(true, std::memory_order_release);
        try {
            m_worker = std::thread([this]() { runScan(); });
        } catch (...) {
            m_workerRunning.store(false, std::memory_order_release);
            LOG_WARN("UninstallCommandCache: failed to start background registry scan");
        }
    }

    void runScan() {
        auto commands = std::make_shared<CommandMap>();
        try {
            scanUninstallCommands(*commands);
        } catch (...) {
            commands->clear();
        }
        const uint64_t completedTick = GetTickCount64();
        {
            std::lock_guard lock(m_snapshotMutex);
            if (!m_stopping.load(std::memory_order_acquire)) {
                m_commands = std::move(commands);
                m_loadedTickMs = completedTick == 0 ? 1 : completedTick;
                m_ready.store(true, std::memory_order_release);
                m_generation.fetch_add(1, std::memory_order_acq_rel);
            }
        }
        m_workerRunning.store(false, std::memory_order_release);
    }

    std::mutex m_snapshotMutex;
    std::shared_ptr<const CommandMap> m_commands;
    uint64_t m_loadedTickMs = 0;
    std::atomic<bool> m_ready{false};
    std::atomic<std::uint64_t> m_generation{0};

    std::mutex m_workerMutex;
    std::thread m_worker;
    std::atomic<bool> m_workerRunning{false};
    std::atomic<bool> m_stopping{false};
};

void prefetchUninstallCommands() {
    UninstallCommandCache::instance().warmup();
}

std::wstring findUninstallCommand(const std::wstring& appName) {
    return UninstallCommandCache::instance().find(appName);
}

LauncherRow makeEverythingRow(std::string_view query, bool chinese, bool installed) {
    LauncherRow row;
    row.id = "everything";
    row.iconPath = wideToUtf8(everythingExe());
    row.path = std::string(query);
    row.action = installed ? "everything" : "noop";
    row.resultType = "everything";
    row.title = !installed
        ? (chinese ? "未找到 Everything" : "Everything is not installed")
        : (query.empty()
            ? (chinese ? "打开 Everything" : "Open Everything")
            : std::string(chinese ? "在 Everything 中搜索 " : "Search in Everything: ") + std::string(query));
    row.actionData = {{"query", row.path}, {"everythingAvailable", installed}};
    return row;
}

}  // namespace launcher_backend_detail

}  // namespace

LauncherDiskQuery parseLauncherDiskQuery(std::string_view query) {
    return launcher_backend_detail::diskServiceQuery(std::string(query));
}

std::vector<LauncherRow> launcherRowsFromJson(
    const nlohmann::json& items,
    std::string_view query,
    std::string_view fallbackAction,
    bool fileLocation,
    std::size_t limit) {
    std::vector<LauncherRow> rows;
    if (!items.is_array()) return rows;
    const std::string queryLower = launcher_backend_detail::lowerAscii(std::string(query));
    for (const auto& item : items) {
        if (limit != 0 && rows.size() >= limit) break;
        if (!item.is_object()) continue;
        const std::string path = item.value("path", std::string{});
        const std::string pathLower = launcher_backend_detail::lowerAscii(path);
        if (pathLower.ends_with(".url")) continue;
        const std::string nameLower = launcher_backend_detail::lowerAscii(item.value("name", std::string{}));
        if (tools3000::search::InstalledAppIndex::shouldHideAppFromLauncher(nameLower, queryLower)) continue;

        LauncherRow row;
        row.resultType = item.value("resultType", std::string{});
        const std::string rawName = item.value("name", std::string{});
        // System command titles such as "静音 / 取消静音" are labels, not
        // paths; keep the full label instead of applying file-leaf stripping.
        row.title = row.resultType == "command"
            ? rawName
            : launcher_backend_detail::wideToUtf8(launcher_backend_detail::displayTitle(
                  launcher_backend_detail::utf8ToWide(rawName)));
        if (row.title.empty()) continue;
        row.iconPath = item.value("iconPath", path);
        row.path = path;
        row.action = item.value("linkAction", std::string(fallbackAction));
        row.ruleId = item.value("linkRuleId", std::string{});
        row.resultType = item.value("resultType", std::string{});
        row.clipId = item.value("id", static_cast<std::uint64_t>(0));
        row.actionData = item;
        if (fileLocation) {
            const std::wstring directory = launcher_backend_detail::utf8ToWide(
                item.value("directory", path));
            row.subtitle = launcher_backend_detail::wideToUtf8(launcher_backend_detail::parentLeaf(
                directory.empty() ? launcher_backend_detail::utf8ToWide(row.iconPath) : directory));
            if (row.subtitle.size() >= 4 && row.subtitle.front() == '{' &&
                row.subtitle.find('}') != std::string::npos) {
                row.subtitle.clear();
            }
        }
        const std::string baseId = (row.resultType.empty() ? "row" : row.resultType) + ":" +
            (row.path.empty() ? row.title : row.path);
        row.id = baseId;
        rows.push_back(std::move(row));
    }
    return rows;
}

void appendLauncherRows(
    std::vector<LauncherRow>& rows,
    const nlohmann::json& items,
    std::string_view query,
    std::string_view fallbackAction,
    bool fileLocation,
    std::size_t limit) {
    if (limit != 0 && rows.size() >= limit) return;
    auto added = launcherRowsFromJson(items, query, fallbackAction, fileLocation, limit);
    const size_t remaining = limit == 0
        ? added.size()
        : (std::min)(added.size(), limit - rows.size());
    rows.reserve(rows.size() + remaining);
    for (size_t i = 0; i < remaining; ++i) rows.push_back(std::move(added[i]));
}

void sortLauncherApps(nlohmann::json& apps) {
    if (!apps.is_array()) return;
    std::sort(apps.begin(), apps.end(), [](const nlohmann::json& a, const nlohmann::json& b) {
        const bool exactA = a.value("exactAliasMatch", false);
        const bool exactB = b.value("exactAliasMatch", false);
        if (exactA != exactB) return exactA > exactB;
        const double boostA = (std::min)(40.0, a.value("frecencyScore", 0.0) / 200.0);
        const double boostB = (std::min)(40.0, b.value("frecencyScore", 0.0) / 200.0);
        const double scoreA = a.value("launcherScore", 0) + boostA;
        const double scoreB = b.value("launcherScore", 0) + boostB;
        return scoreA > scoreB;
    });
}

bool shouldHideAfterLauncherActivation(const LauncherActivationResult& result) noexcept {
    if (result.status == LauncherActivationStatus::NoOp ||
        result.status == LauncherActivationStatus::NotFound) {
        return false;
    }
    if (result.action == "everything" || result.action == "legacy") {
        return result.status == LauncherActivationStatus::Activated;
    }
    return result.shouldHide;
}

void LauncherBackend::warmup() {
    InstalledAppIndex::instance().warmupAsync();
    launcher_backend_detail::prefetchUninstallCommands();
}

std::wstring LauncherBackend::lookupUninstallCommand(std::wstring_view appName) {
    return launcher_backend_detail::UninstallCommandCache::instance().find(std::wstring(appName));
}

bool LauncherBackend::uninstallLookupReady() noexcept {
    return launcher_backend_detail::UninstallCommandCache::instance().ready();
}

std::uint64_t LauncherBackend::uninstallRefreshGeneration() noexcept {
    return launcher_backend_detail::UninstallCommandCache::instance().generation();
}

namespace {

std::string trimPinText(std::string value) {
    const auto isSpace = [](char ch) { return ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n'; };
    while (!value.empty() && isSpace(value.front())) value.erase(value.begin());
    while (!value.empty() && isSpace(value.back())) value.pop_back();
    return value;
}

nlohmann::json launcherPinSnapshotJson(const tools3000::search::LauncherRow& row) {
    return {
        {"path", row.path},
        {"id", row.id},
        {"title", row.title},
        {"subtitle", row.subtitle},
        {"iconPath", row.iconPath},
        {"action", row.action},
        {"ruleId", row.ruleId},
        {"resultType", row.resultType},
        {"actionData", row.actionData},
    };
}

bool launcherRowFromPinJson(const nlohmann::json& value, tools3000::search::LauncherRow& out) {
    if (!value.is_object()) return false;
    auto readString = [&](const char* key) -> std::string {
        const auto it = value.find(key);
        return (it != value.end() && it->is_string()) ? it->get<std::string>() : std::string{};
    };
    tools3000::search::LauncherRow row;
    row.path = readString("path");
    row.id = readString("id");
    row.title = readString("title");
    row.subtitle = readString("subtitle");
    row.iconPath = readString("iconPath");
    row.action = readString("action");
    row.ruleId = readString("ruleId");
    row.resultType = readString("resultType");
    if (value.contains("actionData")) row.actionData = value["actionData"];
    else row.actionData = nlohmann::json::object();
    row.pinned = true;
    if (row.path.empty() && row.id.empty() && row.title.empty()) return false;
    out = std::move(row);
    return true;
}

}  // namespace

std::string launcherPinKey(const tools3000::search::LauncherRow& row) {
    const std::string path = trimPinText(row.path);
    if (!path.empty()) {
        std::wstring wide = tools3000::core::WinUtils::utf8ToWstring(path);
        if (!wide.empty()) CharLowerBuffW(wide.data(), static_cast<DWORD>(wide.size()));
        std::string normalized = tools3000::core::WinUtils::wstringToUtf8(wide);
        for (char& ch : normalized) {
            if (ch == '/') ch = '\\';
        }
        while (normalized.size() > 3 && normalized.back() == '\\') normalized.pop_back();
        return "path:" + normalized;
    }
    const std::string id = trimPinText(row.id);
    if (!id.empty()) return "id:" + id;
    const std::string title = trimPinText(row.title);
    if (!title.empty()) return "title:" + trimPinText(row.resultType) + "\x1f" + title;
    return {};
}

std::vector<tools3000::search::LauncherRow> loadLauncherPinnedRows() {
    std::vector<tools3000::search::LauncherRow> rows;
    const auto stored = tools3000::core::ConfigManager::instance().get<nlohmann::json>(
        "/search/launcherPins", nlohmann::json::array());
    if (!stored.is_array()) return rows;
    std::unordered_set<std::string> seen;
    rows.reserve(std::min<size_t>(stored.size(), 256));
    for (const auto& entry : stored) {
        tools3000::search::LauncherRow row;
        if (!launcherRowFromPinJson(entry, row)) continue;
        const std::string key = tools3000::search::launcherPinKey(row);
        if (key.empty() || !seen.insert(key).second) continue;
        rows.push_back(std::move(row));
        if (rows.size() >= 256) break;
    }
    return rows;
}

bool LauncherBackend::setPinned(const LauncherRow& row, bool pinned, std::string* error) {
    const std::string key = launcherPinKey(row);
    if (key.empty()) {
        if (error) *error = "row is empty";
        return false;
    }
    auto pins = loadLauncherPinnedRows();
    if (pinned) {
        auto it = std::find_if(pins.begin(), pins.end(), [&](const LauncherRow& item) {
            return launcherPinKey(item) == key;
        });
        LauncherRow snapshot = row;
        snapshot.pinned = true;
        if (it != pins.end()) {
            *it = std::move(snapshot);
        } else {
            pins.push_back(std::move(snapshot));
        }
    } else {
        pins.erase(std::remove_if(pins.begin(), pins.end(), [&](const LauncherRow& item) {
            return launcherPinKey(item) == key;
        }), pins.end());
    }
    nlohmann::json array = nlohmann::json::array();
    for (const auto& item : pins) array.push_back(launcherPinSnapshotJson(item));
    if (!tools3000::core::ConfigManager::instance().set("/search/launcherPins", array)) {
        if (error) *error = "failed to persist launcher pins";
        return false;
    }
    return true;
}

LauncherQueryResult LauncherBackend::query(std::string_view rawQuery, std::string_view category,
                                           std::size_t limit, bool inlineFileResults) {
    using namespace launcher_backend_detail;
    LauncherQueryResult result;
    result.category = category.empty() ? launcherDefaultCategory() : std::string(category);
    result.everythingAvailable = !everythingExe().empty();
    const std::string query(rawQuery);
    const bool chinese = preferChinese();
    const size_t sourceLimit = limit == 0 ? (std::numeric_limits<size_t>::max)() : (std::max)(limit, size_t{24});

    auto append = [&](const nlohmann::json& items, std::string_view action, bool fileLocation) {
        appendLauncherRows(result.rows, items, query, action, fileLocation, limit);
    };
    auto appendEverything = [&](std::string_view everythingQuery) {
        result.routesToEverything = true;
        result.rows.push_back(makeEverythingRow(everythingQuery, chinese, result.everythingAvailable));
    };
    bool pinEligible = result.category != "file" && result.category != "bookmark";

    if (query.empty()) {
        if (result.category == "file") {
            // GPUI serves file rows inline through launcher.searchFiles; do not
            // surface an Everything placeholder on the main path.
            if (!inlineFileResults) {
                LauncherRow hint;
                hint.id = "everything-help";
                hint.iconPath = wideToUtf8(everythingExe());
                hint.action = hint.iconPath.empty() ? "noop" : "everything";
                hint.resultType = "everything";
                hint.path.clear();
                hint.title = chinese ? "输入 file: 或路径，回车交给 Everything"
                                     : "Type file: or a path, then Enter for Everything";
                hint.actionData = {{"query", ""}, {"everythingAvailable", result.everythingAvailable}};
                result.rows.push_back(std::move(hint));
            }
        } else if (result.category == "bookmark") {
            append(BrowserBookmarkIndex::instance().searchLocalBookmarks("", sourceLimit, 0),
                   "open", false);
        } else {
            const auto keys = LauncherFrecencyStore::instance().topKeys(sourceLimit);
            const auto recent = InstalledAppIndex::instance().appsForNormalizedKeys(keys);
            const size_t before = result.rows.size();
            append(recent, "open", false);
            for (size_t i = before; i < result.rows.size(); ++i) {
                result.rows[i].subtitle = chinese ? "最近打开" : "Recent";
            }
        }
    } else {
        const auto fileQuery = parseLauncherDiskQuery(query);
        std::string commandRest;
        const bool commandQuery = takeColonPrefix(query, "cmd", commandRest);
        const auto bookmarkParsed = BrowserBookmarkIndex::parseBookmarkQuery(query);
        const auto appParsed = InstalledAppIndex::parseAppQuery(query);
        if (fileQuery.matched) {
            if (!inlineFileResults) appendEverything(fileQuery.everythingQuery);
            pinEligible = false;
        } else if (commandQuery) {
            append(SystemCommandCatalog::searchCommandsToJson(
                commandRest, sourceLimit, true, chinese), "open", false);
            pinEligible = false;
        } else if (bookmarkParsed.isExplicitBookmarkQuery) {
            append(BrowserBookmarkIndex::instance().searchLocalBookmarks(
                bookmarkParsed.cleanQuery, sourceLimit, 1), "open", false);
            pinEligible = false;
        } else {
            nlohmann::json shortcut;
            const bool hasShortcut = !appParsed.isExplicitAppQuery &&
                tryBuildShortcutResults(query, chinese, shortcut) && shortcut.is_array();
            if (hasShortcut) {
                append(shortcut, "open", false);
            } else if (result.category == "file" && !appParsed.isExplicitAppQuery) {
                if (!inlineFileResults) appendEverything(query);
            } else if (result.category == "bookmark" && !appParsed.isExplicitAppQuery) {
                append(BrowserBookmarkIndex::instance().searchLocalBookmarks(
                    query, sourceLimit, 1), "open", false);
            } else {
                auto apps = InstalledAppIndex::instance().searchLocalApps(
                    appParsed.isExplicitAppQuery ? appParsed.cleanQuery : query,
                    sourceLimit, false, launcherPinyinEnabled());
                LauncherFrecencyStore::instance().applyToResults(apps);
                sortLauncherApps(apps);
                append(apps, "open", false);
                if (result.category == "all" && !appParsed.isExplicitAppQuery) {
                    append(BrowserBookmarkIndex::instance().searchLocalBookmarks(
                        query, sourceLimit, 1), "open", false);
                }
                // Mix whitelisted system commands / safe toggles into general
                // launcher queries (e.g. 蓝牙 / 静音 / 音量 / 锁屏), matching the
                // native search path so the GPUI launcher can reach them without
                // typing the explicit `cmd:` prefix.
                if ((result.category == "all" || result.category == "app") &&
                    !appParsed.isExplicitAppQuery &&
                    SystemCommandCatalog::shouldMixLauncherInGeneralQuery(query)) {
                    append(SystemCommandCatalog::searchCommandsToJson(
                        query, sourceLimit, /*allowEmptyQuery=*/false, chinese), "open", false);
                }
                const std::string queryLower = lowerAscii(query);
                if (!result.rows.empty() && InstalledAppIndex::queryRequestsUninstall(queryLower)) {
                    const std::string appName = result.rows.front().title;
                    const std::wstring appNameLower = lowerWide(utf8ToWide(appName));
                    const bool alreadyUninstall = appNameLower.rfind(L"卸载", 0) == 0 ||
                        appNameLower.rfind(L"uninstall", 0) == 0;
                    const bool exactTitle = lowerWide(utf8ToWide(query)) == appNameLower;
                    const std::wstring command = (alreadyUninstall || !exactTitle)
                        ? std::wstring{}
                        : findUninstallCommand(utf8ToWide(appName));
                    if (!command.empty() && (limit == 0 || result.rows.size() < limit)) {
                        LauncherRow uninstall;
                        uninstall.id = "uninstall:" + result.rows.front().id;
                        uninstall.title = (chinese ? "卸载" : "Uninstall ") + appName;
                        uninstall.iconPath = result.rows.front().iconPath;
                        uninstall.path = wideToUtf8(command);
                        uninstall.action = "uninstall";
                        uninstall.resultType = "app";
                        uninstall.actionData = {{"command", uninstall.path}, {"appName", appName}};
                        result.rows.insert(result.rows.begin() + 1, std::move(uninstall));
                    }
                }
            }
        }
    }

    if (pinEligible) {
        const auto pins = loadLauncherPinnedRows();
        if (!pins.empty()) {
            std::unordered_set<std::string> pinnedKeys;
            pinnedKeys.reserve(pins.size());
            std::vector<LauncherRow> merged;
            merged.reserve(pins.size() + result.rows.size());
            const std::string pinnedSubtitle = chinese ? "已固定" : "Pinned";
            for (auto pinRow : pins) {
                const std::string key = launcherPinKey(pinRow);
                if (key.empty() || !pinnedKeys.insert(key).second) continue;
                pinRow.pinned = true;
                if (query.empty()) pinRow.subtitle = pinnedSubtitle;
                merged.push_back(std::move(pinRow));
            }
            for (auto& row : result.rows) {
                const std::string key = launcherPinKey(row);
                if (!key.empty() && pinnedKeys.contains(key)) continue;
                row.pinned = false;
                merged.push_back(std::move(row));
            }
            result.rows = std::move(merged);
        }
    } else {
        for (auto& row : result.rows) row.pinned = false;
    }

    // Defensive final cap: every source and the uninstall insertion must share
    // one total budget, otherwise category=all could expose hidden selectable rows.
    if (limit != 0 && result.rows.size() > limit) result.rows.resize(limit);

    // Keep row ids unique even when app/bookmark sources return the same path.
    std::unordered_map<std::string, size_t> seenIds;
    for (auto& row : result.rows) {
        const std::string base = row.id.empty() ? row.resultType + ":" + row.path : row.id;
        const size_t occurrence = seenIds[base]++;
        row.id = occurrence == 0 ? base : base + "#" + std::to_string(occurrence);
    }
    m_rows = result.rows;
    return result;
}

LauncherActivationResult LauncherBackend::activate(std::string_view rowId) {
    for (const auto& row : m_rows) {
        if (row.id == rowId) return activate(row);
    }
    LauncherActivationResult result;
    result.status = LauncherActivationStatus::NotFound;
    result.message = "row not found";
    return result;
}

LauncherActivationResult LauncherBackend::activate(const LauncherRow& row) {
    using namespace launcher_backend_detail;
    LauncherActivationResult result;
    result.action = row.action;
    if (row.action == "noop" || row.action.empty()) {
        result.status = LauncherActivationStatus::NoOp;
        return result;
    }
    if (row.action == "paste") {
        result.status = LauncherActivationStatus::HostRequired;
        result.shouldHide = true;
        return result;
    }
    if (!row.path.empty() && row.action != "everything" && row.action != "legacy" &&
        row.action != "uninstall") {
        LauncherFrecencyStore::instance().recordRun(row.path);
    }

    if (row.action == "legacy" || row.action == "everything") {
        tools3000::core::FeatureUsage::note("search.everything");
        const bool ok = launcher_backend_detail::openEverything(utf8ToWide(row.path));
        result.status = ok ? LauncherActivationStatus::Activated : LauncherActivationStatus::Failed;
        result.shouldHide = ok;
        if (!ok) result.message = "Everything could not be opened";
        return result;
    }
    result.shouldHide = true;
    if (row.action == "uninstall") {
        tools3000::core::FeatureUsage::note("search.uninstall");
        const bool ok = runCommandLine(utf8ToWide(row.path));
        result.status = ok ? LauncherActivationStatus::Activated : LauncherActivationStatus::Failed;
        return result;
    }
    tools3000::core::FeatureUsage::note("search.open");
    if (row.resultType == "download" || row.action == "download") {
        const auto outcome = addGhostDownload(row.path);
        result.status = outcome.ok ? LauncherActivationStatus::Activated : LauncherActivationStatus::Failed;
        result.message = outcome.message;
        return result;
    }
    if (row.action == "browser" || row.action == "search" || row.action == "app" ||
        row.action == "copy" || row.action == "mail") {
        const auto outcome = openLinkRule(
            row.path, row.action == "search" ? "browser" : row.action, row.ruleId);
        result.status = outcome.ok ? LauncherActivationStatus::Activated : LauncherActivationStatus::Failed;
        result.message = outcome.message;
        return result;
    }
    const bool ok = openPath(row.path);
    result.status = ok ? LauncherActivationStatus::Activated : LauncherActivationStatus::Failed;
    return result;
}

LauncherActivationResult LauncherBackend::openEverything(std::string_view query) {
    LauncherActivationResult result;
    result.action = "everything";
    const bool ok = launcher_backend_detail::openEverything(
        launcher_backend_detail::utf8ToWide(std::string(query)));
    result.status = ok ? LauncherActivationStatus::Activated : LauncherActivationStatus::Failed;
    result.shouldHide = ok;
    if (!ok) result.message = "Everything could not be opened";
    return result;
}

}  // namespace tools3000::search
