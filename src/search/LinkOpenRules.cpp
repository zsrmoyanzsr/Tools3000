#include "search/LinkOpenRules.h"

#include "search/InstalledAppIndex.h"

#include "core/utils/WinUtils.h"

#include <windows.h>
#include <shellapi.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <iterator>
#include <sstream>
#include <string>

namespace tools3000::search {
namespace {

struct NetdiskRule {
    const char* id;
    const char* appName;
    const char* titleZh;
    const char* titleEn;
    const char* hosts;
};

constexpr NetdiskRule kNetdiskRules[] = {
    {"baidu", "百度网盘", "百度网盘", "Baidu Netdisk", "pan.baidu.com,yun.baidu.com"},
    {"aliyun", "阿里云盘", "阿里云盘", "Aliyun Drive", "aliyundrive.com,alipan.com"},
    {"quark", "夸克网盘", "夸克网盘", "Quark Netdisk", "pan.quark.cn"},
    {"tianyi", "天翼云盘", "天翼云盘", "Tianyi Cloud", "cloud.189.cn"},
    {"xunlei", "迅雷", "迅雷", "Xunlei", "pan.xunlei.com"},
    {"115", "115网盘", "115网盘", "115", "115.com"},
    {"139", "中国移动云盘", "中国移动云盘", "139 Cloud", "yun.139.com,caiyun.139.com"},
    {"123", "123云盘", "123云盘", "123 Pan", "123pan.com,123pan.cn,123684.com,123865.com,123912.com"},
    {"weiyun", "微云", "微云", "Weiyun", "weiyun.com"},
    {"jianguo", "坚果云", "坚果云", "Nutstore", "jianguoyun.com"},
    {"wo", "联通云盘", "联通云盘", "Wo Cloud", "pan.wo.cn"},
    {"tencent-meeting", "腾讯会议", "腾讯会议", "Tencent Meeting", "meeting.tencent.com,voovmeeting.com"},
    {"dingtalk", "钉钉", "钉钉", "DingTalk", "meeting.dingtalk.com"},
    {"feishu", "飞书", "飞书", "Feishu", "meeting.feishu.cn,meetings.feishu.cn,meeting.larksuite.com"},
    {"zoom", "Zoom", "Zoom", "Zoom", "zoom.us"},
    {"teams", "Microsoft Teams", "Microsoft Teams", "Microsoft Teams", "teams.microsoft.com,teams.live.com"},
};

std::string lowerAscii(std::string text) {
    for (char& ch : text) {
        if (ch >= 'A' && ch <= 'Z') ch = static_cast<char>(ch - 'A' + 'a');
    }
    return text;
}

std::string hostOf(const std::string& url) {
    const auto scheme = url.find("://");
    size_t begin = scheme == std::string::npos ? 0 : scheme + 3;
    if (begin < url.size() && url[begin] == '[') {
        const auto end = url.find(']', begin);
        if (end != std::string::npos) return lowerAscii(url.substr(begin, end - begin + 1));
    }
    const auto end = url.find_first_of("/?#", begin);
    std::string host = url.substr(begin, end == std::string::npos ? std::string::npos : end - begin);
    const auto at = host.rfind('@');
    if (at != std::string::npos) host.erase(0, at + 1);
    const auto colon = host.rfind(':');
    if (colon != std::string::npos) host.resize(colon);
    return lowerAscii(host);
}

bool hostListed(const std::string& host, const char* csv) {
    size_t pos = 0;
    const std::string list = csv;
    while (pos <= list.size()) {
        const auto comma = list.find(',', pos);
        const std::string item = list.substr(pos, comma == std::string::npos ? std::string::npos : comma - pos);
        if (!item.empty() && (host == item || (host.size() > item.size() &&
                                                host.compare(host.size() - item.size(), item.size(), item) == 0 &&
                                                host[host.size() - item.size() - 1] == '.'))) {
            return true;
        }
        if (comma == std::string::npos) break;
        pos = comma + 1;
    }
    return false;
}

std::string pathOf(const std::string& url) {
    const auto scheme = url.find("://");
    size_t begin = scheme == std::string::npos ? 0 : scheme + 3;
    const auto slash = url.find('/', begin);
    if (slash == std::string::npos) return {};
    const auto end = url.find_first_of("?#", slash);
    return lowerAscii(url.substr(slash, end == std::string::npos ? std::string::npos : end - slash));
}

bool startsWith(std::string_view text, std::string_view prefix) {
    return text.size() >= prefix.size() &&
           std::equal(prefix.begin(), prefix.end(), text.begin(), [](char a, char b) {
               if (a >= 'A' && a <= 'Z') a = static_cast<char>(a - 'A' + 'a');
               if (b >= 'A' && b <= 'Z') b = static_cast<char>(b - 'A' + 'a');
               return a == b;
           });
}

nlohmann::json linkResult(const std::string& name,
                          const std::string& url,
                          const std::string& action,
                          const std::string& ruleId,
                          const std::string& hint,
                          int score) {
    return {
        {"name", name},
        {"path", url},
        {"directory", hint.empty() ? url : hint},
        {"extension", ""},
        {"isDirectory", false},
        {"size", 0},
        {"resultType", "link"},
        {"linkAction", action},
        {"linkRuleId", ruleId},
        {"iconHint", action == "app" ? "app" : "web"},
        {"launcherScore", score},
        {"score", score},
        {"matchRank", score},
        {"topHitPinned", true},
        {"runCount", 0},
        {"frecencyScore", 0.0}
    };
}

bool openInBrowser(const std::string& url, std::string& message) {
    const bool ok = tools3000::core::WinUtils::openUrl(tools3000::core::WinUtils::utf8ToWstring(url));
    message = ok ? "已用默认浏览器打开" : "没有打开这个网页";
    return ok;
}

std::string findInstalledApp(const std::string& appName) {
    const auto apps = InstalledAppIndex::instance().searchLocalApps(appName, 12, false);
    if (!apps.is_array()) return {};
    std::string contains;
    for (const auto& item : apps) {
        if (!item.is_object() || item.value("resultType", "") != "app") continue;
        const std::string name = item.value("name", "");
        const std::string path = item.value("path", "");
        if (path.empty() || name.rfind("卸载", 0) == 0) continue;
        if (name == appName) return path;
        if (contains.empty() && name.find(appName) != std::string::npos) contains = path;
    }
    return contains;
}

bool launchApp(const std::string& appPath, const std::string& url) {
    const std::wstring path = tools3000::core::WinUtils::utf8ToWstring(appPath);
    const std::wstring wideUrl = tools3000::core::WinUtils::utf8ToWstring(url);
    const bool shellApp = path.rfind(L"shell:", 0) == 0;
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpFile = path.c_str();
    info.lpParameters = shellApp ? nullptr : wideUrl.c_str();
    info.nShow = SW_SHOWNORMAL;
    return ShellExecuteExW(&info) != FALSE;
}

bool isSafeBareDomain(std::string_view text) {
    if (text.size() < 4 || text.size() > 253) return false;
    if (text.find(' ') != std::string_view::npos || text.find('\\') != std::string_view::npos ||
        text.find(':') != std::string_view::npos || text.find('@') != std::string_view::npos) {
        return false;
    }
    const auto slash = text.find('/');
    const std::string_view host = slash == std::string_view::npos ? text : text.substr(0, slash);
    const auto dot = host.rfind('.');
    if (dot == std::string_view::npos || dot == 0 || dot + 2 >= host.size()) return false;
    std::string tld = lowerAscii(std::string(host.substr(dot + 1)));
    static constexpr const char* kFileExts[] = {
        "txt", "md", "json", "cpp", "h", "hpp", "js", "ts", "tsx", "py", "rs",
        "png", "jpg", "jpeg", "gif", "pdf", "zip", "exe", "lnk", "xml", "yml", "yaml", "csv", "log", "html", "css"
    };
    if (std::any_of(std::begin(kFileExts), std::end(kFileExts), [&](const char* ext) { return tld == ext; })) {
        return false;
    }
    static constexpr const char* kTlds[] = {
        "com", "cn", "net", "org", "io", "dev", "app", "xyz", "top", "cc", "me", "co",
        "hk", "tw", "jp", "uk", "de", "fr", "ai", "so", "edu", "gov"
    };
    if (!std::any_of(std::begin(kTlds), std::end(kTlds), [&](const char* item) { return tld == item; })) return false;
    for (const char ch : host) {
        const bool ok = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') ||
                        (ch >= '0' && ch <= '9') || ch == '.' || ch == '-';
        if (!ok) return false;
    }
    return true;
}

bool copyUnicodeText(const std::wstring& text) {
    if (text.empty() || !OpenClipboard(nullptr)) return false;
    EmptyClipboard();
    const size_t bytes = (text.size() + 1) * sizeof(wchar_t);
    HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if (memory == nullptr) {
        CloseClipboard();
        return false;
    }
    void* locked = GlobalLock(memory);
    if (locked == nullptr) {
        GlobalFree(memory);
        CloseClipboard();
        return false;
    }
    std::memcpy(locked, text.c_str(), bytes);
    GlobalUnlock(memory);
    if (SetClipboardData(CF_UNICODETEXT, memory) == nullptr) {
        GlobalFree(memory);
        CloseClipboard();
        return false;
    }
    CloseClipboard();
    return true;
}

std::string urlEncode(const std::string& text) {
    static constexpr char kHex[] = "0123456789ABCDEF";
    std::string out;
    out.reserve(text.size() * 3);
    for (const unsigned char ch : text) {
        if ((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || (ch >= '0' && ch <= '9') ||
            ch == '-' || ch == '_' || ch == '.' || ch == '~') {
            out.push_back(static_cast<char>(ch));
        } else if (ch == ' ') {
            out.push_back('+');
        } else {
            out.push_back('%');
            out.push_back(kHex[ch >> 4]);
            out.push_back(kHex[ch & 0x0F]);
        }
    }
    return out;
}

}  // namespace

std::string normalizeLauncherLink(std::string_view rawQuery) {
    const auto parsed = parseGhostDownloadQuery(rawQuery);
    if (parsed.explicitPrefix) return {};
    if (!parsed.url.empty()) return parsed.url;
    std::string trimmed(rawQuery);
    while (!trimmed.empty() && (trimmed.front() == ' ' || trimmed.front() == '\t')) trimmed.erase(trimmed.begin());
    while (!trimmed.empty() && (trimmed.back() == ' ' || trimmed.back() == '\t')) trimmed.pop_back();
    if (trimmed.size() < 8 || trimmed.find("://") != std::string::npos) return {};
    const bool www = startsWith(trimmed, "www.");
    if (!www && !isSafeBareDomain(trimmed)) return {};
    const std::string withScheme = "https://" + trimmed;
    return isDownloadableUrl(withScheme) ? withScheme : std::string{};
}

bool matchNetdiskRule(const std::string& url, NetdiskMatch& out) {
    const std::string host = hostOf(url);
    if (host.empty()) return false;
    for (const auto& rule : kNetdiskRules) {
        if (!hostListed(host, rule.hosts)) continue;
        out.ruleId = rule.id;
        out.appName = rule.appName;
        out.titleZh = rule.titleZh;
        out.titleEn = rule.titleEn;
        return true;
    }
    return false;
}

bool isDirectDownloadLink(const std::string& url) {
    if (startsWith(url, "magnet:?") || startsWith(url, "ftp://") || startsWith(url, "ftps://") ||
        startsWith(url, "ed2k://")) {
        return true;
    }
    NetdiskMatch ignored;
    if (matchNetdiskRule(url, ignored)) return false;
    const std::string path = pathOf(url);
    const auto slash = path.rfind('/');
    const std::string name = slash == std::string::npos ? path : path.substr(slash + 1);
    const auto dot = name.rfind('.');
    if (dot == std::string::npos || name.size() - dot > 8) return false;
    const std::string ext = name.substr(dot);
    static constexpr const char* kExts[] = {
        ".zip", ".7z", ".rar", ".exe", ".msi", ".iso", ".dmg", ".apk", ".mp4", ".mkv", ".pdf", ".torrent"
    };
    return std::any_of(std::begin(kExts), std::end(kExts), [&](const char* item) { return ext == item; });
}

nlohmann::json buildPinnedLinkResults(const std::string& url, bool preferChinese) {
    nlohmann::json results = nlohmann::json::array();
    NetdiskMatch netdisk;
    const bool matched = matchNetdiskRule(url, netdisk);
    if (matched) {
        const std::string title = preferChinese ? "用" + netdisk.titleZh + "打开" : "Open in " + netdisk.titleEn;
        results.push_back(linkResult(title, url, "app", netdisk.ruleId, url, 8200));
    }
    if (startsWith(url, "http://") || startsWith(url, "https://")) {
        results.push_back(linkResult(
            preferChinese ? "用浏览器打开" : "Open in browser",
            url,
            "browser",
            matched ? netdisk.ruleId : "web",
            url,
            matched ? 8100 : 8200));
    }
    if (isDirectDownloadLink(url)) {
        results.push_back(makeGhostDownloadResult(url, preferChinese));
    }
    return results;
}

LinkOpenOutcome openLinkRule(const std::string& url, const std::string& action, const std::string& ruleId) {
    if (action == "copy") {
        const std::wstring text = tools3000::core::WinUtils::utf8ToWstring(url);
        if (text.empty() || !copyUnicodeText(text)) return {false, "没有复制结果"};
        return {true, "已复制 " + url};
    }
    if (action == "mail") {
        if (!startsWith(url, "mailto:") || url.size() < 8) return {false, "这不是邮件地址"};
        const bool ok = tools3000::core::WinUtils::openUrl(tools3000::core::WinUtils::utf8ToWstring(url));
        return {ok, ok ? "已打开邮件" : "没有打开邮件"};
    }
    const std::string normalized = normalizeLauncherLink(url);
    const std::string target = !normalized.empty() ? normalized : (isDownloadableUrl(url) ? url : std::string{});
    if (target.empty()) return {false, "这个地址不能打开"};

    if (action == "app") {
        NetdiskMatch netdisk;
        if (!matchNetdiskRule(target, netdisk) || netdisk.ruleId != ruleId) {
            return {false, "没有对应的打开规则"};
        }
        const std::string appPath = findInstalledApp(netdisk.appName);
        if (!appPath.empty() && launchApp(appPath, target)) {
            return {true, "已打开" + netdisk.titleZh};
        }
        std::string browserMessage;
        if (openInBrowser(target, browserMessage)) {
            return {true, "没找到" + netdisk.titleZh + "，" + browserMessage};
        }
        return {false, "没找到" + netdisk.titleZh + "，浏览器也没有打开"};
    }

    std::string message;
    if (openInBrowser(target, message)) return {true, message};
    return {false, message.empty() ? "没有打开这个网页" : message};
}

namespace {

struct WebShortcut {
    const char* keyword;
    const char* titleZh;
    const char* titleEn;
    const char* urlPrefix;
};

constexpr WebShortcut kWebShortcuts[] = {
    {"google", "用 Google 搜索", "Search Google", "https://www.google.com/search?q="},
    {"github", "在 GitHub 搜索", "Search GitHub", "https://github.com/search?q="},
    {"baidu", "用百度搜索", "Search Baidu", "https://www.baidu.com/s?wd="},
    {"bing", "用 Bing 搜索", "Search Bing", "https://www.bing.com/search?q="},
    {"wiki", "搜索维基百科", "Search Wikipedia", "https://zh.wikipedia.org/wiki/Special:Search?search="},
    {"ddg", "用 DuckDuckGo 搜索", "Search DuckDuckGo", "https://duckduckgo.com/?q="},
    {"gh", "在 GitHub 搜索", "Search GitHub", "https://github.com/search?q="},
    {"bd", "用百度搜索", "Search Baidu", "https://www.baidu.com/s?wd="},
    {"g", "用 Google 搜索", "Search Google", "https://www.google.com/search?q="},
};

bool keywordAtStart(std::string_view query, std::string_view keyword, std::string_view& rest) {
    if (query.size() <= keyword.size()) return false;
    for (size_t i = 0; i < keyword.size(); ++i) {
        char left = query[i];
        char right = keyword[i];
        if (left >= 'A' && left <= 'Z') left = static_cast<char>(left - 'A' + 'a');
        if (right >= 'A' && right <= 'Z') right = static_cast<char>(right - 'A' + 'a');
        if (left != right) return false;
    }
    const unsigned char next = static_cast<unsigned char>(query[keyword.size()]);
    const bool fullwidthSpace = query.size() >= keyword.size() + 3 &&
        static_cast<unsigned char>(query[keyword.size()]) == 0xE3 &&
        static_cast<unsigned char>(query[keyword.size() + 1]) == 0x80 &&
        static_cast<unsigned char>(query[keyword.size() + 2]) == 0x80;
    const bool fullwidthColon = query.size() >= keyword.size() + 3 &&
        static_cast<unsigned char>(query[keyword.size()]) == 0xEF &&
        static_cast<unsigned char>(query[keyword.size() + 1]) == 0xBC &&
        static_cast<unsigned char>(query[keyword.size() + 2]) == 0x9A;
    if (next != ' ' && next != '\t' && next != ':' && !fullwidthSpace && !fullwidthColon) return false;
    const size_t skip = (fullwidthSpace || fullwidthColon) ? 3 : 1;
    rest = query.substr(keyword.size() + skip);
    while (!rest.empty() && (rest.front() == ' ' || rest.front() == '\t')) rest.remove_prefix(1);
    return true;
}

bool parseWebShortcut(std::string_view query, const WebShortcut*& rule, std::string& term) {
    for (const auto& item : kWebShortcuts) {
        std::string_view rest;
        if (!keywordAtStart(query, item.keyword, rest)) continue;
        rule = &item;
        term = std::string(rest);
        return true;
    }
    return false;
}

class ExprParser {
public:
    explicit ExprParser(std::string_view text) : m_text(text) {}

    bool parse(double& out) {
        skip();
        out = parseExpr();
        skip();
        return m_ok && m_index == m_text.size() && std::isfinite(out);
    }

private:
    void skip() {
        while (m_index < m_text.size() && m_text[m_index] == ' ') ++m_index;
    }

    double parseExpr() {
        double value = parseTerm();
        while (m_ok) {
            skip();
            if (m_index >= m_text.size()) break;
            const char op = m_text[m_index];
            if (op != '+' && op != '-') break;
            ++m_index;
            const double rhs = parseTerm();
            value = op == '+' ? value + rhs : value - rhs;
        }
        return value;
    }

    double parseTerm() {
        double value = parseFactor();
        while (m_ok) {
            skip();
            if (m_index >= m_text.size()) break;
            const char op = m_text[m_index];
            if (op != '*' && op != '/') break;
            ++m_index;
            const double rhs = parseFactor();
            if (op == '/' && rhs == 0.0) {
                m_ok = false;
                return 0;
            }
            value = op == '*' ? value * rhs : value / rhs;
        }
        return value;
    }

    double parseFactor() {
        skip();
        if (!m_ok || m_index >= m_text.size()) {
            m_ok = false;
            return 0;
        }
        const char ch = m_text[m_index];
        if (ch == '+' || ch == '-') {
            ++m_index;
            const double value = parseFactor();
            return ch == '-' ? -value : value;
        }
        if (ch == '(') {
            ++m_index;
            const double value = parseExpr();
            skip();
            if (m_index >= m_text.size() || m_text[m_index] != ')') {
                m_ok = false;
                return 0;
            }
            ++m_index;
            return value;
        }
        return parseNumber();
    }

    double parseNumber() {
        const size_t begin = m_index;
        bool dot = false;
        while (m_index < m_text.size()) {
            const char ch = m_text[m_index];
            if (ch >= '0' && ch <= '9') {
                ++m_index;
                continue;
            }
            if (ch == '.' && !dot) {
                dot = true;
                ++m_index;
                continue;
            }
            break;
        }
        if (begin == m_index || m_text[m_index - 1] == '.') {
            m_ok = false;
            return 0;
        }
        try {
            return std::stod(std::string(m_text.substr(begin, m_index - begin)));
        } catch (...) {
            m_ok = false;
            return 0;
        }
    }

    std::string_view m_text;
    size_t m_index = 0;
    bool m_ok = true;
};

bool hasRealOperator(std::string_view text) {
    for (size_t i = 0; i < text.size(); ++i) {
        const char ch = text[i];
        if (ch == '+' || ch == '*' || ch == '/') return true;
        if (ch == '-' && i > 0 && ((text[i - 1] >= '0' && text[i - 1] <= '9') || text[i - 1] == ')')) return true;
    }
    return false;
}

std::string formatNumber(double value) {
    const double rounded = std::round(value);
    if (std::abs(value - rounded) < 1e-9 && std::abs(rounded) < 1e15) {
        return std::to_string(static_cast<long long>(rounded));
    }
    std::ostringstream stream;
    stream.setf(std::ios::fixed);
    stream.precision(8);
    stream << value;
    std::string text = stream.str();
    while (!text.empty() && text.back() == '0') text.pop_back();
    if (!text.empty() && text.back() == '.') text.pop_back();
    return text;
}

}  // namespace

bool tryBuildShortcutResults(std::string_view rawQuery, bool preferChinese, nlohmann::json& out) {
    std::string_view query = rawQuery;
    while (!query.empty() && (query.front() == ' ' || query.front() == '\t')) query.remove_prefix(1);
    while (!query.empty() && (query.back() == ' ' || query.back() == '\t')) query.remove_suffix(1);
    if (query.empty()) return false;

    const WebShortcut* web = nullptr;
    std::string term;
    if (parseWebShortcut(query, web, term)) {
        if (term.empty()) {
            out = nlohmann::json::array({linkResult(
                preferChinese ? web->titleZh : web->titleEn,
                "",
                "search",
                "web",
                preferChinese ? "先输入要搜索的内容" : "Type a search term",
                8300)});
            return true;
        }
        const std::string url = std::string(web->urlPrefix) + urlEncode(term);
        out = nlohmann::json::array({linkResult(
            (preferChinese ? web->titleZh : web->titleEn) + std::string(preferChinese ? "：" : ": ") + term,
            url,
            "search",
            "web",
            url,
            8300)});
        return true;
    }

    if (startsWith(query, "mailto:") && query.size() > 7 && query.find(' ') == std::string_view::npos) {
        out = nlohmann::json::array({linkResult(
            preferChinese ? "写邮件" : "Write email",
            std::string(query),
            "mail",
            "mail",
            std::string(query),
            8300)});
        return true;
    }

    if (hasRealOperator(query)) {
        double value = 0;
        if (ExprParser(query).parse(value)) {
            const std::string text = formatNumber(value);
            out = nlohmann::json::array({linkResult(
                (preferChinese ? "等于 " : "= ") + text,
                text,
                "copy",
                "calc",
                std::string(query),
                8300)});
            return true;
        }
    }

    const auto ghost = parseGhostDownloadQuery(query);
    if (ghost.explicitPrefix && !ghost.url.empty()) {
        out = nlohmann::json::array({makeGhostDownloadResult(ghost.url, preferChinese)});
        return true;
    }
    const std::string link = normalizeLauncherLink(query);
    if (!link.empty()) {
        out = buildPinnedLinkResults(link, preferChinese);
        return true;
    }
    return false;
}

}  // namespace tools3000::search
