#include "core/utils/QiankunPreview.h"
#include "core/utils/ArchivePreview.h"
#include "core/utils/OfficeAndPdfPreview.h"
#include "core/utils/TextFilePreviewDecoder.h"
#include "core/utils/UiThreadJoin.h"
#include "core/utils/WinUtils.h"

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <objbase.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <propsys.h>
#include <propkey.h>
#include <propvarutil.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <zlib.h>

#include <winrt/base.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Data.Pdf.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Storage.Streams.h>
#include <winrt/Windows.UI.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cwchar>
#include <filesystem>
#include <fstream>
#include <initializer_list>
#include <limits>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <utility>
#include <vector>

namespace tools3000::core {

namespace {

// ─────────────────────────────────────────────────────────────────────────────
// 安全上限
// ─────────────────────────────────────────────────────────────────────────────
constexpr size_t kDefaultMaxChars = 200000;
constexpr size_t kHardMaxChars = 2000000;
constexpr size_t kMaxTextReadBytes = 16ull * 1024ull * 1024ull;
constexpr size_t kMaxPdfBytes = 64ull * 1024ull * 1024ull;
constexpr size_t kMaxOfficeBytes = 64ull * 1024ull * 1024ull;
constexpr size_t kMaxZipEntryBytes = 24ull * 1024ull * 1024ull;
constexpr size_t kMaxArchiveEntries = 1000;
constexpr size_t kMaxTableRows = 200;
constexpr size_t kMaxTableCols = 64;
constexpr size_t kMaxTableCellChars = 4096;
constexpr size_t kMaxMarkdownHeadings = 500;
constexpr size_t kMaxEpubDocuments = 500;
constexpr size_t kMaxEpubDocBytes = 8ull * 1024ull * 1024ull;
constexpr uint32_t kPdfTargetWidth = 1200;
constexpr size_t kMaxCacheFiles = 200;
constexpr uint64_t kMaxCacheBytes = 128ull * 1024ull * 1024ull;

// ─────────────────────────────────────────────────────────────────────────────
// 基础工具
// ─────────────────────────────────────────────────────────────────────────────
struct FileMeta {
    bool exists = false;
    bool isDir = false;
    uint64_t size = 0;
    uint64_t mtime = 0;
};

FileMeta statFile(const std::wstring& path) {
    FileMeta meta;
    WIN32_FILE_ATTRIBUTE_DATA fad{};
    if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &fad)) {
        return meta;
    }
    meta.exists = true;
    meta.isDir = (fad.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
    meta.size = (static_cast<uint64_t>(fad.nFileSizeHigh) << 32) | fad.nFileSizeLow;
    meta.mtime = (static_cast<uint64_t>(fad.ftLastWriteTime.dwHighDateTime) << 32) |
                 fad.ftLastWriteTime.dwLowDateTime;
    return meta;
}

struct ReadResult {
    bool ok = false;
    bool truncated = false;
    uint64_t fileSize = 0;
    std::vector<uint8_t> bytes;
};

ReadResult readFileBytes(const std::wstring& path, size_t maxBytes) {
    ReadResult res;
    HANDLE h = CreateFileW(
        path.c_str(),
        GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        nullptr,
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL | FILE_FLAG_SEQUENTIAL_SCAN,
        nullptr);
    if (h == INVALID_HANDLE_VALUE) {
        return res;
    }

    LARGE_INTEGER sz{};
    if (!GetFileSizeEx(h, &sz) || sz.QuadPart < 0) {
        CloseHandle(h);
        return res;
    }
    res.fileSize = static_cast<uint64_t>(sz.QuadPart);
    const uint64_t toRead64 = (std::min)(res.fileSize, static_cast<uint64_t>(maxBytes));
    res.truncated = res.fileSize > toRead64;
    if (toRead64 > 0) {
        res.bytes.resize(static_cast<size_t>(toRead64));
        size_t done = 0;
        while (done < res.bytes.size()) {
            const DWORD chunk = static_cast<DWORD>(
                (std::min)(res.bytes.size() - done, static_cast<size_t>(1u << 20)));
            DWORD got = 0;
            if (!ReadFile(h, res.bytes.data() + done, chunk, &got, nullptr)) {
                CloseHandle(h);
                res.bytes.clear();
                return res;
            }
            if (got == 0) {
                break;
            }
            done += got;
        }
        res.bytes.resize(done);
    }
    CloseHandle(h);
    res.ok = true;
    return res;
}

uint64_t fnv1a64(std::string_view data) noexcept {
    uint64_t h = 1469598103934665603ull;
    for (unsigned char c : data) {
        h ^= c;
        h *= 1099511628211ull;
    }
    return h;
}

std::string hex64(uint64_t v) {
    char buf[17]{};
    std::snprintf(buf, sizeof(buf), "%016llx", static_cast<unsigned long long>(v));
    return std::string(buf);
}

bool iequals(std::string_view a, std::string_view b) noexcept {
    if (a.size() != b.size()) return false;
    for (size_t i = 0; i < a.size(); ++i) {
        if (std::tolower(static_cast<unsigned char>(a[i])) !=
            std::tolower(static_cast<unsigned char>(b[i]))) {
            return false;
        }
    }
    return true;
}

void appendUtf8CodePoint(std::string& out, uint32_t cp) {
    if (cp == 0 || cp > 0x10FFFFu || (cp >= 0xD800u && cp <= 0xDFFFu)) {
        return;
    }
    if (cp <= 0x7Fu) {
        out.push_back(static_cast<char>(cp));
    } else if (cp <= 0x7FFu) {
        out.push_back(static_cast<char>(0xC0u | ((cp >> 6) & 0x1Fu)));
        out.push_back(static_cast<char>(0x80u | (cp & 0x3Fu)));
    } else if (cp <= 0xFFFFu) {
        out.push_back(static_cast<char>(0xE0u | ((cp >> 12) & 0x0Fu)));
        out.push_back(static_cast<char>(0x80u | ((cp >> 6) & 0x3Fu)));
        out.push_back(static_cast<char>(0x80u | (cp & 0x3Fu)));
    } else {
        out.push_back(static_cast<char>(0xF0u | ((cp >> 18) & 0x07u)));
        out.push_back(static_cast<char>(0x80u | ((cp >> 12) & 0x3Fu)));
        out.push_back(static_cast<char>(0x80u | ((cp >> 6) & 0x3Fu)));
        out.push_back(static_cast<char>(0x80u | (cp & 0x3Fu)));
    }
}

size_t countNonEmptyLines(const std::string& text) {
    size_t count = 0;
    size_t lineStart = 0;
    while (lineStart <= text.size()) {
        size_t lineEnd = text.find('\n', lineStart);
        const size_t len = (lineEnd == std::string::npos ? text.size() : lineEnd) - lineStart;
        bool nonEmpty = false;
        for (size_t i = 0; i < len; ++i) {
            const unsigned char c = static_cast<unsigned char>(text[lineStart + i]);
            if (c != ' ' && c != '\t' && c != '\r') {
                nonEmpty = true;
                break;
            }
        }
        if (nonEmpty) ++count;
        if (lineEnd == std::string::npos) break;
        lineStart = lineEnd + 1;
    }
    return count;
}

// ─────────────────────────────────────────────────────────────────────────────
// 文本解码（UTF-8 / UTF-16 BOM / GBK 回退 / 二进制探测 / 码点截断）
// ─────────────────────────────────────────────────────────────────────────────
struct DecodedText {
    bool ok = false;
    bool binary = false;
    bool truncated = false;
    std::string text;
    std::string encoding;
};

void truncateUtf8ToChars(std::string& s, size_t maxChars, bool& truncated) {
    if (maxChars == 0) {
        truncated = !s.empty();
        s.clear();
        return;
    }
    size_t chars = 0;
    size_t i = 0;
    while (i < s.size()) {
        const unsigned char c = static_cast<unsigned char>(s[i]);
        size_t seqLen = 1;
        if ((c & 0x80u) == 0) seqLen = 1;
        else if ((c & 0xE0u) == 0xC0u) seqLen = 2;
        else if ((c & 0xF0u) == 0xE0u) seqLen = 3;
        else if ((c & 0xF8u) == 0xF0u) seqLen = 4;
        if (i + seqLen > s.size()) {
            s.resize(i);
            truncated = true;
            return;
        }
        if (chars == maxChars) {
            s.resize(i);
            truncated = true;
            return;
        }
        ++chars;
        i += seqLen;
    }
}

DecodedText decodeTextBuffer(const uint8_t* data,
                             size_t len,
                             size_t maxChars,
                             bool sourceTruncated) {
    DecodedText res;
    res.truncated = sourceTruncated;
    if (!data || len == 0) {
        res.ok = true;
        res.encoding = "UTF-8";
        return res;
    }
    if (TextFilePreviewDecoder::hasKnownBinarySignature(data, len)) {
        res.binary = true;
        return res;
    }

    std::string out;
    const uint8_t* ptr = data;
    size_t n = len;

    if (n >= 3 && ptr[0] == 0xEF && ptr[1] == 0xBB && ptr[2] == 0xBF) {
        ptr += 3;
        n -= 3;
        n = TextFilePreviewDecoder::trimIncompleteUtf8Tail(ptr, n);
        out.assign(reinterpret_cast<const char*>(ptr), n);
        res.encoding = "UTF-8 BOM";
        res.ok = true;
    } else if (n >= 2 && ptr[0] == 0xFF && ptr[1] == 0xFE) {
        ptr += 2;
        n -= 2;
        const size_t wlen = n / 2;
        std::wstring wide(reinterpret_cast<const wchar_t*>(ptr), wlen);
        out = WinUtils::wstringToUtf8(wide);
        res.encoding = "UTF-16 LE";
        res.ok = true;
    } else if (n >= 2 && ptr[0] == 0xFE && ptr[1] == 0xFF) {
        ptr += 2;
        n -= 2;
        const size_t wlen = n / 2;
        std::wstring wide(wlen, L'\0');
        for (size_t i = 0; i < wlen; ++i) {
            wide[i] = static_cast<wchar_t>((static_cast<uint16_t>(ptr[i * 2]) << 8) | ptr[i * 2 + 1]);
        }
        out = WinUtils::wstringToUtf8(wide);
        res.encoding = "UTF-16 BE";
        res.ok = true;
    } else if (TextFilePreviewDecoder::isValidUtf8Buffer(ptr, n)) {
        n = TextFilePreviewDecoder::trimIncompleteUtf8Tail(ptr, n);
        out.assign(reinterpret_cast<const char*>(ptr), n);
        res.encoding = "UTF-8";
        res.ok = true;
    } else if (TextFilePreviewDecoder::isBomlessUtf16Text(ptr, n, false)) {
        const size_t wlen = n / 2;
        std::wstring wide(reinterpret_cast<const wchar_t*>(ptr), wlen);
        out = WinUtils::wstringToUtf8(wide);
        res.encoding = "UTF-16 LE";
        res.ok = true;
    } else if (TextFilePreviewDecoder::isBomlessUtf16Text(ptr, n, true)) {
        const size_t wlen = n / 2;
        std::wstring wide(wlen, L'\0');
        for (size_t i = 0; i < wlen; ++i) {
            wide[i] = static_cast<wchar_t>((static_cast<uint16_t>(ptr[i * 2]) << 8) | ptr[i * 2 + 1]);
        }
        out = WinUtils::wstringToUtf8(wide);
        res.encoding = "UTF-16 BE";
        res.ok = true;
    } else {
        size_t validLen = 0;
        if (TextFilePreviewDecoder::validateAndTrimGbkBuffer(ptr, n, validLen)) {
            const UINT cp = IsValidCodePage(54936) ? 54936 : (IsValidCodePage(936) ? 936 : CP_ACP);
            int wideLen = MultiByteToWideChar(
                cp, MB_ERR_INVALID_CHARS, reinterpret_cast<const char*>(ptr),
                static_cast<int>(validLen), nullptr, 0);
            if (wideLen <= 0) {
                wideLen = MultiByteToWideChar(
                    cp, 0, reinterpret_cast<const char*>(ptr),
                    static_cast<int>(validLen), nullptr, 0);
            }
            if (wideLen > 0) {
                std::wstring wide(static_cast<size_t>(wideLen), L'\0');
                MultiByteToWideChar(
                    cp, 0, reinterpret_cast<const char*>(ptr),
                    static_cast<int>(validLen), wide.data(), wideLen);
                out = WinUtils::wstringToUtf8(wide);
                res.encoding = "GBK";
                res.ok = true;
            }
        }
    }

    if (!res.ok) {
        res.binary = true;
        return res;
    }

    out = WinUtils::sanitizeUtf8(out);
    bool cut = false;
    truncateUtf8ToChars(out, maxChars, cut);
    res.text = std::move(out);
    res.truncated = res.truncated || cut;
    return res;
}

// ─────────────────────────────────────────────────────────────────────────────
// Markdown TOC
// ─────────────────────────────────────────────────────────────────────────────
nlohmann::json buildMarkdownToc(const std::string& text) {
    nlohmann::json toc = nlohmann::json::array();
    bool inFence = false;
    char fenceChar = 0;
    size_t fenceLen = 0;

    size_t lineStart = 0;
    int lineNo = 0;
    while (lineStart <= text.size()) {
        size_t lineEnd = text.find('\n', lineStart);
        const size_t end = (lineEnd == std::string::npos) ? text.size() : lineEnd;
        std::string_view line(text.data() + lineStart, end - lineStart);
        if (!line.empty() && line.back() == '\r') {
            line.remove_suffix(1);
        }
        ++lineNo;

        // 围栏代码块 ``` / ~~~
        size_t p = 0;
        while (p < line.size() && p < 3 && line[p] == ' ') ++p;
        if (p < line.size() && (line[p] == '`' || line[p] == '~')) {
            const char ch = line[p];
            size_t run = 0;
            while (p + run < line.size() && line[p + run] == ch) ++run;
            if (run >= 3) {
                if (!inFence) {
                    inFence = true;
                    fenceChar = ch;
                    fenceLen = run;
                } else if (ch == fenceChar && run >= fenceLen) {
                    inFence = false;
                }
                if (lineEnd == std::string::npos) break;
                lineStart = lineEnd + 1;
                continue;
            }
        }

        if (!inFence && toc.size() < kMaxMarkdownHeadings) {
            size_t i = 0;
            while (i < line.size() && i < 3 && line[i] == ' ') ++i;
            size_t hashes = 0;
            while (i + hashes < line.size() && line[i + hashes] == '#') ++hashes;
            if (hashes >= 1 && hashes <= 6 &&
                (i + hashes == line.size() ||
                 line[i + hashes] == ' ' || line[i + hashes] == '\t')) {
                std::string_view title = line.substr(i + hashes);
                while (!title.empty() && (title.front() == ' ' || title.front() == '\t')) {
                    title.remove_prefix(1);
                }
                while (!title.empty() && (title.back() == ' ' || title.back() == '\t')) {
                    title.remove_suffix(1);
                }
                // 去除 ATX 结尾的闭合 # 序列（需前置空格）
                size_t endHash = title.size();
                while (endHash > 0 && title[endHash - 1] == '#') --endHash;
                if (endHash < title.size() && endHash > 0 &&
                    (title[endHash - 1] == ' ' || title[endHash - 1] == '\t')) {
                    title = title.substr(0, endHash);
                    while (!title.empty() && (title.back() == ' ' || title.back() == '\t')) {
                        title.remove_suffix(1);
                    }
                }
                if (!title.empty()) {
                    toc.push_back({
                        {"level", static_cast<int>(hashes)},
                        {"title", WinUtils::sanitizeUtf8(std::string(title))},
                        {"line", lineNo},
                    });
                }
            }
        }

        if (lineEnd == std::string::npos) break;
        lineStart = lineEnd + 1;
    }
    return toc;
}

// ─────────────────────────────────────────────────────────────────────────────
// 扩展名分类与 MIME
// ─────────────────────────────────────────────────────────────────────────────
enum class Kind {
    Text,
    Markdown,
    Image,
    Pdf,
    Archive,
    Audio,
    Video,
    Office,
    Unsupported,
};

const char* kindName(Kind kind) {
    switch (kind) {
        case Kind::Text: return "text";
        case Kind::Markdown: return "markdown";
        case Kind::Image: return "image";
        case Kind::Pdf: return "pdf";
        case Kind::Archive: return "archive";
        case Kind::Audio: return "audio";
        case Kind::Video: return "video";
        case Kind::Office: return "office";
        default: return "unsupported";
    }
}

bool isOneOf(const std::string& value, std::initializer_list<std::string_view> list) {
    const std::string_view view(value);
    for (const auto item : list) {
        if (view == item) return true;
    }
    return false;
}

bool isImageExt(const std::string& ext) {
    return isOneOf(ext, {"png", "jpg", "jpeg", "jfif", "bmp", "gif", "webp",
                         "tif", "tiff", "ico", "heic", "heif", "avif"});
}

bool isArchiveExt(const std::string& ext) {
    return isOneOf(ext, {"zip", "jar", "apk", "whl", "nupkg", "vsix", "xpi",
                         "tar", "gz", "tgz", "7z", "rar", "xz", "txz", "bz2",
                         "tbz2", "zst", "tzst", "cab"});
}

bool isAudioExt(const std::string& ext) {
    return isOneOf(ext, {"mp3", "wav", "flac", "aac", "m4a", "m4b", "ogg", "oga",
                         "opus", "wma", "aif", "aiff", "ape", "amr", "mid", "midi",
                         "ac3", "dts", "mka"});
}

bool isVideoExt(const std::string& ext) {
    return isOneOf(ext, {"mp4", "m4v", "mkv", "webm", "avi", "mov", "wmv", "flv",
                         "mpg", "mpeg", "mpe", "m2ts", "mts", "3gp", "3g2",
                         "rm", "rmvb", "vob", "ogv", "asf", "divx", "f4v"});
}

bool isOfficeExt(const std::string& ext) {
    return isOneOf(ext, {"docx", "docm", "dotx", "dotm",
                         "pptx", "pptm", "ppsx", "potx", "potm",
                         "xlsx", "xlsm", "xltx", "xltm",
                         "odt", "ods", "odp",
                         "epub", "rtf", "csv", "tsv",
                         "doc", "dot", "xls", "xlt", "ppt", "pot",
                         "wps", "wpt", "et", "ett", "dps", "dpt"});
}

bool isTextExt(const std::string& ext) {
    return isOneOf(ext, {"txt", "log", "text", "ini", "cfg", "conf", "properties",
                         "env", "editorconfig", "gitignore", "gitattributes",
                         "dockerignore", "json", "jsonc", "json5", "xml", "xsd",
                         "xsl", "xslt", "svg", "plist", "csproj", "vcxproj",
                         "html", "htm", "xhtml", "css", "scss", "sass", "less",
                         "js", "mjs", "cjs", "ts", "tsx", "jsx", "yaml", "yml",
                         "toml", "sql", "c", "h", "cpp", "hpp", "cc", "cxx", "hh",
                         "hxx", "py", "rs", "go", "java", "kt", "kts", "cs", "vb",
                         "php", "rb", "swift", "m", "mm", "sh", "bash", "zsh",
                         "bat", "cmd", "ps1", "psm1", "lua", "luau", "r", "dart",
                         "scala", "groovy", "gradle", "cmake", "mk", "makefile",
                         "diff", "patch", "tex", "bib", "rst", "adoc", "asm",
                         "vue", "svelte", "graphql", "proto", "thrift", "sol"});
}

bool isKnownBinaryUnsupportedExt(const std::string& ext) {
    return isOneOf(ext, {"exe", "dll", "sys", "bin", "dat", "db", "sqlite",
                         "sqlite3", "o", "obj", "lib", "pdb", "class", "msi",
                         "ttf", "otf", "woff", "woff2", "eot", "psd", "ai",
                         "cdr", "dwg", "dxf", "stl", "step", "stp", "iges", "igs",
                         "iso", "img", "vhd", "vhdx", "vmdk", "swf"});
}

Kind classifyExtension(const std::string& ext, const std::string& lowerFileName) {
    if (isOneOf(ext, {"md", "markdown", "mdown", "mkd", "mdx"})) return Kind::Markdown;
    if (isImageExt(ext)) return Kind::Image;
    if (ext == "pdf") return Kind::Pdf;
    if (isArchiveExt(ext)) return Kind::Archive;
    if (isAudioExt(ext)) return Kind::Audio;
    if (isVideoExt(ext)) return Kind::Video;
    if (isOfficeExt(ext)) return Kind::Office;
    if (isTextExt(ext)) return Kind::Text;
    if (ext.empty() &&
        (lowerFileName == "makefile" || lowerFileName == "dockerfile" ||
         lowerFileName == "license" || lowerFileName == "readme" ||
         lowerFileName == "changelog" || lowerFileName == "cmakelists.txt")) {
        return Kind::Text;
    }
    return Kind::Unsupported;
}

std::string mimeForExtension(const std::string& ext) {
    if (isOneOf(ext, {"md", "markdown", "mdown", "mkd", "mdx"})) return "text/markdown";
    if (ext == "png") return "image/png";
    if (isOneOf(ext, {"jpg", "jpeg", "jfif"})) return "image/jpeg";
    if (ext == "gif") return "image/gif";
    if (ext == "webp") return "image/webp";
    if (ext == "bmp") return "image/bmp";
    if (isOneOf(ext, {"tif", "tiff"})) return "image/tiff";
    if (ext == "ico") return "image/x-icon";
    if (isOneOf(ext, {"heic", "heif"})) return "image/heic";
    if (ext == "avif") return "image/avif";
    if (ext == "svg") return "image/svg+xml";
    if (ext == "pdf") return "application/pdf";
    if (isOneOf(ext, {"zip", "jar", "apk", "whl", "nupkg", "vsix", "xpi"})) return "application/zip";
    if (ext == "tar") return "application/x-tar";
    if (isOneOf(ext, {"gz", "tgz"})) return "application/gzip";
    if (ext == "7z") return "application/x-7z-compressed";
    if (ext == "rar") return "application/vnd.rar";
    if (isOneOf(ext, {"xz", "txz"})) return "application/x-xz";
    if (isOneOf(ext, {"bz2", "tbz2"})) return "application/x-bzip2";
    if (isOneOf(ext, {"zst", "tzst"})) return "application/zstd";
    if (ext == "cab") return "application/vnd.ms-cab-compressed";
    if (ext == "mp3") return "audio/mpeg";
    if (ext == "wav") return "audio/wav";
    if (ext == "flac") return "audio/flac";
    if (ext == "aac") return "audio/aac";
    if (isOneOf(ext, {"m4a", "m4b"})) return "audio/mp4";
    if (isOneOf(ext, {"ogg", "oga"})) return "audio/ogg";
    if (ext == "opus") return "audio/opus";
    if (ext == "wma") return "audio/x-ms-wma";
    if (isOneOf(ext, {"aif", "aiff"})) return "audio/aiff";
    if (ext == "ape") return "audio/x-ape";
    if (ext == "amr") return "audio/amr";
    if (isOneOf(ext, {"mid", "midi"})) return "audio/midi";
    if (ext == "ac3") return "audio/ac3";
    if (ext == "dts") return "audio/vnd.dts";
    if (ext == "mka") return "audio/x-matroska";
    if (isOneOf(ext, {"mp4", "m4v"})) return "video/mp4";
    if (ext == "mkv") return "video/x-matroska";
    if (ext == "webm") return "video/webm";
    if (ext == "avi") return "video/x-msvideo";
    if (ext == "mov") return "video/quicktime";
    if (ext == "wmv") return "video/x-ms-wmv";
    if (ext == "flv") return "video/x-flv";
    if (isOneOf(ext, {"mpg", "mpeg", "mpe"})) return "video/mpeg";
    if (isOneOf(ext, {"ts", "m2ts", "mts"})) return "video/mp2t";
    if (isOneOf(ext, {"3gp", "3g2"})) return "video/3gpp";
    if (isOneOf(ext, {"rm", "rmvb"})) return "application/vnd.rn-realmedia-vbr";
    if (ext == "vob") return "video/dvd";
    if (ext == "ogv") return "video/ogg";
    if (ext == "asf") return "video/x-ms-asf";
    if (ext == "divx") return "video/divx";
    if (ext == "f4v") return "video/x-f4v";
    if (isOneOf(ext, {"docx", "docm", "dotx", "dotm"})) {
        return "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    }
    if (isOneOf(ext, {"pptx", "pptm", "ppsx", "potx", "potm"})) {
        return "application/vnd.openxmlformats-officedocument.presentationml.presentation";
    }
    if (isOneOf(ext, {"xlsx", "xlsm", "xltx", "xltm"})) {
        return "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    }
    if (ext == "odt") return "application/vnd.oasis.opendocument.text";
    if (ext == "ods") return "application/vnd.oasis.opendocument.spreadsheet";
    if (ext == "odp") return "application/vnd.oasis.opendocument.presentation";
    if (ext == "epub") return "application/epub+zip";
    if (ext == "rtf") return "application/rtf";
    if (isOneOf(ext, {"doc", "dot"})) return "application/msword";
    if (isOneOf(ext, {"xls", "xlt"})) return "application/vnd.ms-excel";
    if (isOneOf(ext, {"ppt", "pot"})) return "application/vnd.ms-powerpoint";
    if (isOneOf(ext, {"wps", "wpt"})) return "application/vnd.wps";
    if (isOneOf(ext, {"et", "ett"})) return "application/vnd.et";
    if (isOneOf(ext, {"dps", "dpt"})) return "application/vnd.dps";
    if (ext == "csv") return "text/csv";
    if (ext == "tsv") return "text/tab-separated-values";
    if (isOneOf(ext, {"json", "jsonc", "json5"})) return "application/json";
    if (isOneOf(ext, {"xml", "xsd", "xsl", "xslt", "plist", "csproj", "vcxproj"})) {
        return "application/xml";
    }
    if (isOneOf(ext, {"html", "htm", "xhtml"})) return "text/html";
    if (isOneOf(ext, {"css", "scss", "sass", "less"})) return "text/css";
    if (isOneOf(ext, {"js", "mjs", "cjs"})) return "text/javascript";
    if (isOneOf(ext, {"yaml", "yml"})) return "text/yaml";
    if (ext == "toml") return "application/toml";
    if (isOneOf(ext, {"txt", "log", "text", "ini", "cfg", "conf", "properties",
                      "env", "editorconfig", "gitignore", "gitattributes",
                      "dockerignore", "ts", "tsx", "jsx", "sql", "c", "h", "cpp",
                      "hpp", "cc", "cxx", "hh", "hxx", "py", "rs", "go", "java",
                      "kt", "kts", "cs", "vb", "php", "rb", "swift", "m", "mm",
                      "sh", "bash", "zsh", "bat", "cmd", "ps1", "psm1", "lua",
                      "luau", "r", "dart", "scala", "groovy", "gradle", "cmake",
                      "mk", "makefile", "diff", "patch", "tex", "bib", "rst",
                      "adoc", "asm", "vue", "svelte", "graphql", "proto",
                      "thrift", "sol"})) {
        return "text/plain";
    }
    return "application/octet-stream";
}

// ─────────────────────────────────────────────────────────────────────────────
// 缓存目录与清理
// ─────────────────────────────────────────────────────────────────────────────
std::filesystem::path previewCacheDir() {
    wchar_t localPath[MAX_PATH] = {};
    if (SUCCEEDED(SHGetFolderPathW(nullptr, CSIDL_LOCAL_APPDATA, nullptr, 0, localPath))) {
        return std::filesystem::path(localPath) / L"Tools3000" / L"preview-cache";
    }
    wchar_t tempPath[MAX_PATH] = {};
    if (GetTempPathW(MAX_PATH, tempPath) > 0) {
        return std::filesystem::path(tempPath) / L"Tools3000" / L"preview-cache";
    }
    return {};
}

std::string cacheHashKey(const std::wstring& path, const FileMeta& meta, const std::string& tag) {
    std::string key = WinUtils::wstringToUtf8(WinUtils::toLower(path));
    key += "|";
    key += std::to_string(meta.size);
    key += "|";
    key += std::to_string(meta.mtime);
    key += "|";
    key += tag;
    key += "|qiankun-preview-v1";
    return hex64(fnv1a64(key));
}

bool writeFileAtomic(const std::filesystem::path& target, const uint8_t* data, size_t len) {
    if (target.empty() || !data || len == 0) return false;
    std::wstring tmpPath = target.wstring();
    tmpPath += L"." + std::to_wstring(GetCurrentProcessId()) + L"." +
               std::to_wstring(GetCurrentThreadId()) + L".tmp";
    HANDLE h = CreateFileW(
        tmpPath.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS,
        FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) {
        return false;
    }
    size_t written = 0;
    while (written < len) {
        const DWORD chunk = static_cast<DWORD>(
            (std::min)(len - written, static_cast<size_t>(1u << 20)));
        DWORD got = 0;
        if (!WriteFile(h, data + written, chunk, &got, nullptr) || got == 0) {
            CloseHandle(h);
            DeleteFileW(tmpPath.c_str());
            return false;
        }
        written += got;
    }
    CloseHandle(h);
    if (!MoveFileExW(tmpPath.c_str(), target.c_str(),
                     MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        DeleteFileW(tmpPath.c_str());
        return false;
    }
    return true;
}

struct CacheEntryInfo {
    std::filesystem::path path;
    uint64_t size = 0;
    uint64_t mtime = 0;
};

std::mutex g_cacheMutex;

void prunePreviewCacheLocked(const std::filesystem::path& dir) {
    if (dir.empty()) return;
    std::error_code ec;
    std::vector<CacheEntryInfo> entries;
    uint64_t nowFileTime = 0;
    {
        FILETIME ft{};
        GetSystemTimeAsFileTime(&ft);
        nowFileTime = (static_cast<uint64_t>(ft.dwHighDateTime) << 32) | ft.dwLowDateTime;
    }
    for (std::filesystem::directory_iterator it(dir, ec);
         !ec && it != std::filesystem::directory_iterator();
         it.increment(ec)) {
        std::error_code entryEc;
        if (it->is_directory(entryEc) && !entryEc) {
            const std::wstring dirName = WinUtils::toLower(it->path().filename().wstring());
            if (dirName.rfind(L"office_tmp_", 0) == 0) {
                const FileMeta dm = statFile(it->path().wstring());
                if (dm.exists && nowFileTime > dm.mtime &&
                    (nowFileTime - dm.mtime) > 36000000000ull) {
                    std::error_code delEc;
                    std::filesystem::remove_all(it->path(), delEc);
                }
            }
            continue;
        }
        if (!it->is_regular_file(entryEc) || entryEc) continue;
        const std::wstring extW = WinUtils::toLower(it->path().extension().wstring());
        const FileMeta fm = statFile(it->path().wstring());
        if (!fm.exists) continue;
        if (extW == L".tmp") {
            // 清理超过 1 小时的残留临时文件
            if (nowFileTime > fm.mtime && (nowFileTime - fm.mtime) > 36000000000ull) {
                std::error_code delEc;
                std::filesystem::remove(it->path(), delEc);
            }
            continue;
        }
        if (extW != L".png" && extW != L".pdf") continue;
        entries.push_back({it->path(), fm.size, fm.mtime});
    }
    if (entries.size() <= kMaxCacheFiles) {
        uint64_t total = 0;
        for (const auto& e : entries) total += e.size;
        if (total <= kMaxCacheBytes) return;
    }
    std::sort(entries.begin(), entries.end(), [](const CacheEntryInfo& a, const CacheEntryInfo& b) {
        if (a.mtime != b.mtime) return a.mtime < b.mtime;
        return a.path.wstring() < b.path.wstring();
    });
    size_t count = entries.size();
    uint64_t total = 0;
    for (const auto& e : entries) total += e.size;
    size_t idx = 0;
    while (idx < entries.size() && (count > kMaxCacheFiles || total > kMaxCacheBytes)) {
        std::error_code delEc;
        if (std::filesystem::remove(entries[idx].path, delEc) || !delEc) {
            if (count > 0) --count;
            total = total > entries[idx].size ? (total - entries[idx].size) : 0;
        }
        ++idx;
    }
}

bool writePreviewCacheFile(const std::filesystem::path& dir,
                           const std::string& fileName,
                           const std::vector<uint8_t>& bytes,
                           std::string& outUtf8Path) {
    if (dir.empty() || fileName.empty() || bytes.empty()) return false;
    std::lock_guard<std::mutex> lock(g_cacheMutex);
    std::error_code ec;
    std::filesystem::create_directories(dir, ec);
    if (ec) return false;
    const std::filesystem::path target = dir / std::filesystem::path(WinUtils::utf8ToWstring(fileName));
    if (!writeFileAtomic(target, bytes.data(), bytes.size())) {
        return false;
    }
    outUtf8Path = WinUtils::pathToUtf8(target);
    prunePreviewCacheLocked(dir);
    return true;
}

// ─────────────────────────────────────────────────────────────────────────────
// 本机 Office 渲染（LibreOffice / GenOffice 无窗口转换 PDF）
// ─────────────────────────────────────────────────────────────────────────────
std::mutex g_officeConvertMutex;
std::atomic<uint64_t> g_officePreviewRequestSeq{0};
constexpr DWORD kOfficeConvertTimeoutMs = 20000;

bool fileExists(const std::wstring& path) {
    if (path.empty()) return false;
    const DWORD attrs = GetFileAttributesW(path.c_str());
    return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

std::wstring readEnvironmentVariable(const wchar_t* name) {
    const DWORD needed = GetEnvironmentVariableW(name, nullptr, 0);
    if (needed == 0) return {};
    std::wstring value(needed, L'\0');
    const DWORD got = GetEnvironmentVariableW(name, value.data(), needed);
    if (got == 0 || got >= needed) return {};
    value.resize(got);
    return value;
}

std::wstring queryRegistryDefaultString(HKEY root, const wchar_t* subkey) {
    HKEY key = nullptr;
    if (RegOpenKeyExW(root, subkey, 0, KEY_READ, &key) != ERROR_SUCCESS || !key) return {};
    DWORD type = 0;
    DWORD size = 0;
    std::wstring value;
    if (RegQueryValueExW(key, nullptr, nullptr, &type, nullptr, &size) == ERROR_SUCCESS &&
        (type == REG_SZ || type == REG_EXPAND_SZ) && size > 0) {
        value.assign(size / sizeof(wchar_t), L'\0');
        if (RegQueryValueExW(key, nullptr, nullptr, &type,
                             reinterpret_cast<LPBYTE>(value.data()), &size) != ERROR_SUCCESS) {
            value.clear();
        }
    }
    RegCloseKey(key);
    while (!value.empty() && value.back() == L'\0') value.pop_back();
    if (type == REG_EXPAND_SZ && !value.empty()) {
        const DWORD needed = ExpandEnvironmentStringsW(value.c_str(), nullptr, 0);
        if (needed > 0) {
            std::wstring expanded(needed, L'\0');
            const DWORD got = ExpandEnvironmentStringsW(value.c_str(), expanded.data(), needed);
            if (got > 0 && got <= needed) {
                expanded.resize(got);
                while (!expanded.empty() && expanded.back() == L'\0') expanded.pop_back();
                value = std::move(expanded);
            }
        }
    }
    return value;
}

std::wstring findExecutableOnPath(const wchar_t* exeName) {
    const std::wstring path = readEnvironmentVariable(L"PATH");
    size_t start = 0;
    while (start <= path.size()) {
        const size_t end = path.find(L';', start);
        std::wstring dir = path.substr(
            start, end == std::wstring::npos ? std::wstring::npos : end - start);
        if (dir.size() >= 2 && dir.front() == L'"' && dir.back() == L'"') {
            dir = dir.substr(1, dir.size() - 2);
        }
        if (!dir.empty()) {
            const auto candidate = std::filesystem::path(dir) / exeName;
            if (fileExists(candidate.wstring())) return candidate.wstring();
        }
        if (end == std::wstring::npos) break;
        start = end + 1;
    }
    return {};
}

std::wstring preferLibreOfficeConsole(const std::wstring& exePath) {
    if (exePath.empty()) return {};
    const std::filesystem::path exe(exePath);
    const auto console = exe.parent_path() / L"soffice.com";
    if (fileExists(console.wstring())) return console.wstring();
    return exePath;
}

std::wstring findLibreOfficeExecutable() {
    for (const wchar_t* sub : {
             L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\soffice.exe",
             L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths\\soffice.exe"}) {
        for (HKEY root : {HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER}) {
            const std::wstring exe = queryRegistryDefaultString(root, sub);
            if (fileExists(exe)) return preferLibreOfficeConsole(exe);
        }
    }
    for (const wchar_t* sub : {
             L"SOFTWARE\\LibreOffice\\UNO\\InstallPath",
             L"SOFTWARE\\WOW6432Node\\LibreOffice\\UNO\\InstallPath"}) {
        const std::wstring dir = queryRegistryDefaultString(HKEY_LOCAL_MACHINE, sub);
        if (dir.empty()) continue;
        const auto com = std::filesystem::path(dir) / L"soffice.com";
        if (fileExists(com.wstring())) return com.wstring();
        const auto exe = std::filesystem::path(dir) / L"soffice.exe";
        if (fileExists(exe.wstring())) return exe.wstring();
    }
    std::vector<std::filesystem::path> roots;
    for (const wchar_t* name : {L"ProgramFiles", L"ProgramFiles(x86)", L"LOCALAPPDATA"}) {
        const std::wstring base = readEnvironmentVariable(name);
        if (!base.empty()) roots.emplace_back(base);
    }
    for (const auto& root : roots) {
        for (const wchar_t* rel : {
                 L"LibreOffice\\program\\soffice.com",
                 L"Programs\\LibreOffice\\program\\soffice.com"}) {
            const auto candidate = root / rel;
            if (fileExists(candidate.wstring())) return candidate.wstring();
        }
    }
    for (const wchar_t* exeName : {L"soffice.com", L"soffice.exe"}) {
        const std::wstring found = findExecutableOnPath(exeName);
        if (!found.empty()) return preferLibreOfficeConsole(found);
    }
    return {};
}

struct GenOfficeInstall {
    std::wstring exe;
    std::wstring cliScript;
};

GenOfficeInstall findGenOfficeInstall() {
    std::vector<std::filesystem::path> bases;
    const std::wstring local = readEnvironmentVariable(L"LOCALAPPDATA");
    if (!local.empty()) {
        bases.emplace_back(std::filesystem::path(local) / L"Programs" / L"GenOffice");
    }
    for (const wchar_t* name : {L"ProgramFiles", L"ProgramFiles(x86)"}) {
        const std::wstring base = readEnvironmentVariable(name);
        if (!base.empty()) bases.emplace_back(std::filesystem::path(base) / L"GenOffice");
    }
    for (const auto& base : bases) {
        const auto exe = base / L"GenOffice.exe";
        const auto script = base / L"resources" / L"cli" / L"genoffice.cjs";
        if (fileExists(exe.wstring()) && fileExists(script.wstring())) {
            return {exe.wstring(), script.wstring()};
        }
    }
    return {};
}

std::wstring quoteWindowsArgument(const std::wstring& arg) {
    if (arg.empty()) return L"\"\"";
    if (arg.find_first_of(L" \t\n\v\"") == std::wstring::npos) return arg;
    std::wstring out;
    out.reserve(arg.size() + 8);
    out.push_back(L'"');
    size_t backslashes = 0;
    for (const wchar_t ch : arg) {
        if (ch == L'\\') {
            ++backslashes;
            continue;
        }
        if (ch == L'"') {
            out.append(backslashes * 2 + 1, L'\\');
            out.push_back(L'"');
            backslashes = 0;
            continue;
        }
        out.append(backslashes, L'\\');
        backslashes = 0;
        out.push_back(ch);
    }
    out.append(backslashes * 2, L'\\');
    out.push_back(L'"');
    return out;
}

std::wstring fileUrlFromPath(const std::filesystem::path& path) {
    const std::wstring full = path.lexically_normal().wstring();
    if (full.empty()) return L"file:///";
    const int needed = WideCharToMultiByte(
        CP_UTF8, 0, full.c_str(), -1, nullptr, 0, nullptr, nullptr);
    if (needed <= 1) return L"file:///";
    std::string utf8(static_cast<size_t>(needed - 1), '\0');
    WideCharToMultiByte(
        CP_UTF8, 0, full.c_str(), -1, utf8.data(), needed, nullptr, nullptr);
    std::wstring url = L"file:///";
    for (const unsigned char c : utf8) {
        if (c == '\\') {
            url.push_back(L'/');
        } else if (std::isalnum(c) || c == '-' || c == '_' || c == '.' || c == '~' ||
                   c == '/' || c == ':') {
            url.push_back(static_cast<wchar_t>(c));
        } else {
            wchar_t escaped[4]{};
            swprintf_s(escaped, L"%%%02X", static_cast<unsigned int>(c));
            url += escaped;
        }
    }
    return url;
}

std::vector<wchar_t> makeEnvironmentBlock(const wchar_t* name, const wchar_t* value) {
    std::vector<wchar_t> block;
    LPWCH env = GetEnvironmentStringsW();
    if (!env) return block;
    const std::wstring prefix = std::wstring(name) + L"=";
    for (const wchar_t* cursor = env; *cursor; cursor += std::wcslen(cursor) + 1) {
        const std::wstring entry(cursor);
        if (entry.size() >= prefix.size() &&
            _wcsnicmp(entry.c_str(), prefix.c_str(), prefix.size()) == 0) {
            continue;
        }
        block.insert(block.end(), entry.begin(), entry.end());
        block.push_back(L'\0');
    }
    FreeEnvironmentStringsW(env);
    const std::wstring addition = prefix + value;
    block.insert(block.end(), addition.begin(), addition.end());
    block.push_back(L'\0');
    block.push_back(L'\0');
    return block;
}

struct OfficeProcessResult {
    bool ok = false;
    bool timedOut = false;
    DWORD exitCode = 1;
};

OfficeProcessResult runHiddenProcess(const std::wstring& commandLine,
                                     DWORD timeoutMs,
                                     const std::vector<wchar_t>* envBlock = nullptr) {
    OfficeProcessResult out;
    std::vector<wchar_t> mutableCmd(commandLine.begin(), commandLine.end());
    mutableCmd.push_back(L'\0');

    STARTUPINFOW si{};
    si.cb = sizeof(si);
    si.dwFlags = STARTF_USESHOWWINDOW;
    si.wShowWindow = SW_HIDE;
    PROCESS_INFORMATION pi{};
    DWORD flags = CREATE_NO_WINDOW;
    if (envBlock && !envBlock->empty()) flags |= CREATE_UNICODE_ENVIRONMENT;

    HANDLE job = CreateJobObjectW(nullptr, nullptr);
    if (job) {
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        (void)SetInformationJobObject(
            job, JobObjectExtendedLimitInformation, &limits, sizeof(limits));
    }

    wchar_t* envPtr = (envBlock && !envBlock->empty())
        ? const_cast<wchar_t*>(envBlock->data())
        : nullptr;
    const BOOL created = CreateProcessW(
        nullptr, mutableCmd.data(), nullptr, nullptr, FALSE, flags, envPtr, nullptr, &si, &pi);
    if (!created) {
        if (job) CloseHandle(job);
        return out;
    }
    if (job) (void)AssignProcessToJobObject(job, pi.hProcess);

    const DWORD wait = WaitForSingleObject(pi.hProcess, timeoutMs);
    if (wait == WAIT_TIMEOUT) {
        out.timedOut = true;
        if (job) TerminateJobObject(job, 1);
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, 2000);
    } else if (wait == WAIT_OBJECT_0) {
        DWORD code = 1;
        if (GetExitCodeProcess(pi.hProcess, &code)) out.exitCode = code;
        out.ok = out.exitCode == 0;
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    if (job) CloseHandle(job);
    return out;
}

bool hasPdfHeaderBytes(const uint8_t* data, size_t size) {
    if (!data || size < 5) return false;
    const size_t limit = (std::min)(size, static_cast<size_t>(1024));
    for (size_t i = 0; i + 5 <= limit; ++i) {
        if (std::memcmp(data + i, "%PDF-", 5) == 0) return true;
    }
    return false;
}

bool hasPdfHeaderFile(const std::filesystem::path& path) {
    std::error_code ec;
    const uintmax_t size = std::filesystem::file_size(path, ec);
    if (ec || size < 64 || size > kMaxPdfBytes) return false;
    std::ifstream f(path, std::ios::binary);
    if (!f) return false;
    std::vector<uint8_t> head(
        static_cast<size_t>((std::min)(size, static_cast<uintmax_t>(1024))));
    f.read(reinterpret_cast<char*>(head.data()), static_cast<std::streamsize>(head.size()));
    const std::streamsize got = f.gcount();
    return got >= 5 && hasPdfHeaderBytes(head.data(), static_cast<size_t>(got));
}

bool copyPdfFileToCache(const std::filesystem::path& source,
                        const std::filesystem::path& cacheDir,
                        const std::string& cacheFileName) {
    std::error_code ec;
    const uintmax_t size = std::filesystem::file_size(source, ec);
    if (ec || size < 64 || size > kMaxPdfBytes) return false;
    std::ifstream f(source, std::ios::binary);
    if (!f) return false;
    std::vector<uint8_t> bytes(static_cast<size_t>(size));
    f.read(reinterpret_cast<char*>(bytes.data()), static_cast<std::streamsize>(size));
    if (!f || !hasPdfHeaderBytes(bytes.data(), bytes.size())) return false;
    std::string outPath;
    return writePreviewCacheFile(cacheDir, cacheFileName, bytes, outPath);
}

struct OfficePdfConversion {
    bool ok = false;
    std::string engine;
    std::wstring pdfPath;
    std::string error;
};

OfficePdfConversion convertOfficeToPdfCached(const std::wstring& wpath,
                                             const FileMeta& meta,
                                             uint64_t requestSeq) {
    OfficePdfConversion out;
    const std::filesystem::path cacheDir = previewCacheDir();
    if (cacheDir.empty()) {
        out.error = "preview cache directory unavailable";
        return out;
    }
    std::error_code ec;
    std::filesystem::create_directories(cacheDir, ec);
    if (ec) {
        out.error = "failed to create preview cache directory";
        return out;
    }

    const std::string hash = cacheHashKey(wpath, meta, "office-pdf-v1");
    const std::wstring loExe = findLibreOfficeExecutable();
    const GenOfficeInstall gen = findGenOfficeInstall();
    const std::string engineOverride = WinUtils::toLower(
        WinUtils::wstringToUtf8(readEnvironmentVariable(L"TOOLS3000_PREVIEW_OFFICE_ENGINE")));
    if (engineOverride == "none" || engineOverride == "off" || engineOverride == "disabled") {
        out.error = "local Office renderer disabled by environment";
        return out;
    }
    const bool allowLibreOffice =
        !loExe.empty() &&
        (engineOverride.empty() || engineOverride == "auto" ||
         engineOverride == "libreoffice" || engineOverride == "lo");
    const bool allowGenOffice =
        !gen.exe.empty() &&
        (engineOverride.empty() || engineOverride == "auto" ||
         engineOverride == "genoffice" || engineOverride == "gen");

    auto useCached = [&](const std::string& prefix, const std::string& engine) -> bool {
        const std::string name = prefix + hash + ".pdf";
        const std::filesystem::path candidate = cacheDir / WinUtils::utf8ToWstring(name);
        if (!hasPdfHeaderFile(candidate)) return false;
        out.ok = true;
        out.engine = engine;
        out.pdfPath = candidate.wstring();
        return true;
    };
    if (allowLibreOffice && useCached("office_lo_", "LibreOffice")) return out;
    if (allowGenOffice && useCached("office_gen_", "GenOffice")) return out;

    std::lock_guard<std::mutex> lock(g_officeConvertMutex);
    // 排队期间缓存可能已被前一个请求填好；也跳过已被更新预览请求淘汰的旧任务。
    if (allowLibreOffice && useCached("office_lo_", "LibreOffice")) return out;
    if (allowGenOffice && useCached("office_gen_", "GenOffice")) return out;
    if (g_officePreviewRequestSeq.load(std::memory_order_acquire) != requestSeq) {
        out.error = "superseded by a newer preview request";
        return out;
    }

    const std::wstring token = std::to_wstring(GetCurrentProcessId()) + L"_" +
                               std::to_wstring(GetTickCount64());
    auto cleanupDir = [](const std::filesystem::path& dir) {
        std::error_code removeEc;
        std::filesystem::remove_all(dir, removeEc);
    };

    if (allowLibreOffice) {
        const std::filesystem::path tmpDir = cacheDir / (L"office_tmp_lo_" + token);
        const std::filesystem::path profileDir = tmpDir / L"profile";
        const std::filesystem::path outDir = tmpDir / L"out";
        std::error_code dirEc;
        std::filesystem::create_directories(profileDir, dirEc);
        std::filesystem::create_directories(outDir, dirEc);
        if (!dirEc) {
            const std::wstring userInstallation =
                L"-env:UserInstallation=" + fileUrlFromPath(profileDir);
            const std::wstring command =
                quoteWindowsArgument(loExe) +
                L" --headless --nologo --norestore --nodefault --nofirststartwizard " +
                quoteWindowsArgument(userInstallation) +
                L" --convert-to pdf --outdir " + quoteWindowsArgument(outDir.wstring()) +
                L" " + quoteWindowsArgument(wpath);
            const OfficeProcessResult run =
                runHiddenProcess(command, kOfficeConvertTimeoutMs);
            const std::filesystem::path produced =
                outDir / (std::filesystem::path(wpath).stem().wstring() + L".pdf");
            if (run.ok && hasPdfHeaderFile(produced)) {
                const std::string cacheName = "office_lo_" + hash + ".pdf";
                if (copyPdfFileToCache(produced, cacheDir, cacheName)) {
                    out.ok = true;
                    out.engine = "LibreOffice";
                    out.pdfPath = (cacheDir / WinUtils::utf8ToWstring(cacheName)).wstring();
                    cleanupDir(tmpDir);
                    return out;
                }
                out.error = "failed to cache LibreOffice PDF output";
            } else {
                out.error = run.timedOut
                    ? "LibreOffice conversion timed out"
                    : "LibreOffice conversion failed";
            }
        } else {
            out.error = "failed to prepare LibreOffice conversion directory";
        }
        cleanupDir(tmpDir);
    }

    if (allowGenOffice) {
        const std::filesystem::path tmpDir = cacheDir / (L"office_tmp_gen_" + token);
        std::error_code dirEc;
        std::filesystem::create_directories(tmpDir, dirEc);
        const std::vector<wchar_t> env =
            makeEnvironmentBlock(L"ELECTRON_RUN_AS_NODE", L"1");
        if (!dirEc && !env.empty()) {
            const std::filesystem::path outPdf = tmpDir / L"converted.pdf";
            const std::wstring command =
                quoteWindowsArgument(gen.exe) + L" " +
                quoteWindowsArgument(gen.cliScript) + L" convert " +
                quoteWindowsArgument(wpath) + L" --to pdf --out " +
                quoteWindowsArgument(outPdf.wstring()) + L" --force --json";
            const OfficeProcessResult run =
                runHiddenProcess(command, kOfficeConvertTimeoutMs, &env);
            if (run.ok && hasPdfHeaderFile(outPdf)) {
                const std::string cacheName = "office_gen_" + hash + ".pdf";
                if (copyPdfFileToCache(outPdf, cacheDir, cacheName)) {
                    out.ok = true;
                    out.engine = "GenOffice";
                    out.pdfPath = (cacheDir / WinUtils::utf8ToWstring(cacheName)).wstring();
                    cleanupDir(tmpDir);
                    return out;
                }
                out.error = "failed to cache GenOffice PDF output";
            } else {
                out.error = run.timedOut
                    ? "GenOffice conversion timed out"
                    : "GenOffice conversion failed";
            }
        } else if (out.error.empty()) {
            out.error = "failed to prepare GenOffice conversion environment";
        }
        cleanupDir(tmpDir);
    }

    if (!allowLibreOffice && !allowGenOffice) {
        out.error = "no supported local Office renderer found";
    }
    return out;
}

// ─────────────────────────────────────────────────────────────────────────────
// WIC 图片尺寸与 PNG 编码
// ─────────────────────────────────────────────────────────────────────────────
struct ImageProbe {
    bool ok = false;
    uint32_t width = 0;
    uint32_t height = 0;
    std::string error;
};

ImageProbe probeImageWicOnWorker(const std::wstring& path) {
    ImageProbe out;
    const HRESULT hrCo = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    const bool needUninit = SUCCEEDED(hrCo);
    if (FAILED(hrCo) && hrCo != RPC_E_CHANGED_MODE) {
        out.error = "COM initialization failed";
        return out;
    }

    // 所有 WIC COM 对象必须在 CoUninitialize() 之前释放
    {
        Microsoft::WRL::ComPtr<IWICImagingFactory> factory;
        HRESULT hr = CoCreateInstance(
            CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&factory));
        if (FAILED(hr) || !factory) {
            out.error = "WIC image factory unavailable";
        } else {
            Microsoft::WRL::ComPtr<IWICBitmapDecoder> decoder;
            hr = factory->CreateDecoderFromFilename(
                path.c_str(), nullptr, GENERIC_READ, WICDecodeMetadataCacheOnDemand, &decoder);
            if (FAILED(hr) || !decoder) {
                out.error = "failed to decode image";
            } else {
                Microsoft::WRL::ComPtr<IWICBitmapFrameDecode> frame;
                hr = decoder->GetFrame(0, &frame);
                if (FAILED(hr) || !frame) {
                    out.error = "failed to read image frame";
                } else {
                    UINT w = 0;
                    UINT h = 0;
                    hr = frame->GetSize(&w, &h);
                    if (SUCCEEDED(hr) && w > 0 && h > 0 && w <= 65535 && h <= 65535) {
                        out.ok = true;
                        out.width = w;
                        out.height = h;
                    } else {
                        out.error = "invalid image dimensions";
                    }
                }
            }
        }
    }

    if (needUninit) {
        CoUninitialize();
    }
    return out;
}

ImageProbe probeImageWic(const std::wstring& path) {
    auto shared = std::make_shared<ImageProbe>();
    std::thread worker([shared, path]() {
        *shared = probeImageWicOnWorker(path);
    });
    if (joinWorkerWhilePumpingSentMessages(worker, 3000)) {
        return *shared;
    }
    ImageProbe timeout;
    timeout.error = "image probe timed out";
    return timeout;
}

bool encodeBgraToPngFile(IWICImagingFactory* factory,
                         const uint8_t* bgra,
                         uint32_t w,
                         uint32_t h,
                         const std::wstring& outPath) {
    if (!factory || !bgra || w == 0 || h == 0) return false;
    Microsoft::WRL::ComPtr<IWICStream> stream;
    if (FAILED(factory->CreateStream(&stream)) || !stream) return false;
    if (FAILED(stream->InitializeFromFilename(outPath.c_str(), GENERIC_WRITE))) return false;

    Microsoft::WRL::ComPtr<IWICBitmapEncoder> encoder;
    if (FAILED(factory->CreateEncoder(GUID_ContainerFormatPng, nullptr, &encoder)) || !encoder) {
        return false;
    }
    if (FAILED(encoder->Initialize(stream.Get(), WICBitmapEncoderNoCache))) return false;

    Microsoft::WRL::ComPtr<IWICBitmapFrameEncode> frame;
    Microsoft::WRL::ComPtr<IPropertyBag2> bag;
    if (FAILED(encoder->CreateNewFrame(&frame, &bag)) || !frame) return false;
    if (FAILED(frame->Initialize(bag.Get()))) return false;
    if (FAILED(frame->SetSize(w, h))) return false;
    WICPixelFormatGUID fmt = GUID_WICPixelFormat32bppBGRA;
    if (FAILED(frame->SetPixelFormat(&fmt))) return false;

    Microsoft::WRL::ComPtr<IWICBitmap> bitmap;
    if (FAILED(factory->CreateBitmapFromMemory(
            w, h, GUID_WICPixelFormat32bppBGRA, w * 4, w * h * 4,
            const_cast<BYTE*>(bgra), &bitmap)) ||
        !bitmap) {
        return false;
    }
    if (FAILED(frame->WriteSource(bitmap.Get(), nullptr))) return false;
    if (FAILED(frame->Commit())) return false;
    if (FAILED(encoder->Commit())) return false;
    return true;
}

bool parsePngDimensions(const uint8_t* data, size_t len, uint32_t& w, uint32_t& h) {
    static constexpr uint8_t kSig[8] = {0x89, 'P', 'N', 'G', 0x0D, 0x0A, 0x1A, 0x0A};
    if (!data || len < 24 || std::memcmp(data, kSig, 8) != 0) return false;
    if (std::memcmp(data + 12, "IHDR", 4) != 0) return false;
    auto be32 = [](const uint8_t* p) -> uint32_t {
        return (static_cast<uint32_t>(p[0]) << 24) |
               (static_cast<uint32_t>(p[1]) << 16) |
               (static_cast<uint32_t>(p[2]) << 8) |
               static_cast<uint32_t>(p[3]);
    };
    w = be32(data + 16);
    h = be32(data + 20);
    return w > 0 && h > 0 && w <= 32768 && h <= 32768;
}

// ─────────────────────────────────────────────────────────────────────────────
// PDF (Windows.Data.Pdf + C++/WinRT)
// ─────────────────────────────────────────────────────────────────────────────
bool isCurrentThreadSta() noexcept {
    APTTYPE aptType = APTTYPE_CURRENT;
    APTTYPEQUALIFIER aptQualifier = APTTYPEQUALIFIER_NONE;
    if (FAILED(CoGetApartmentType(&aptType, &aptQualifier))) {
        return false;
    }
    return aptType == APTTYPE_STA || aptType == APTTYPE_MAINSTA;
}

struct PdfRenderOutcome {
    bool ok = false;
    bool passwordProtected = false;
    uint32_t pageCount = 0;
    uint32_t page = 0;
    uint32_t width = 0;
    uint32_t height = 0;
    std::vector<uint8_t> png;
    std::string error;
};

PdfRenderOutcome renderPdfPageOnMta(const std::vector<uint8_t>& pdfBytes,
                                    int requestedPage,
                                    uint32_t targetWidth) {
    PdfRenderOutcome out;
    const HRESULT hrCo = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    const bool needUninit = SUCCEEDED(hrCo);

    try {
        winrt::Windows::Storage::Streams::InMemoryRandomAccessStream pdfStream;
        {
            winrt::Windows::Storage::Streams::DataWriter writer(pdfStream);
            writer.WriteBytes(winrt::array_view<const uint8_t>(
                pdfBytes.data(), pdfBytes.data() + pdfBytes.size()));
            writer.StoreAsync().get();
            writer.FlushAsync().get();
            (void)writer.DetachStream();
        }
        pdfStream.Seek(0);

        auto pdfDoc = winrt::Windows::Data::Pdf::PdfDocument::LoadFromStreamAsync(pdfStream).get();
        if (!pdfDoc) {
            out.error = "failed to load PDF document";
        } else if (pdfDoc.IsPasswordProtected()) {
            out.passwordProtected = true;
            out.error = "PDF is password protected";
        } else {
            out.pageCount = pdfDoc.PageCount();
            if (out.pageCount == 0) {
                out.error = "PDF has no pages";
            } else {
                const uint32_t pageIndex = requestedPage < 0
                    ? 0u
                    : (std::min)(static_cast<uint32_t>(requestedPage), out.pageCount - 1);
                out.page = pageIndex;

                auto pdfPage = pdfDoc.GetPage(pageIndex);
                winrt::Windows::Data::Pdf::PdfPageRenderOptions opts;
                opts.DestinationWidth(targetWidth);
                opts.BackgroundColor(winrt::Windows::UI::Color{255, 255, 255, 255});
                opts.BitmapEncoderId(
                    winrt::Windows::Graphics::Imaging::BitmapEncoder::PngEncoderId());

                winrt::Windows::Storage::Streams::InMemoryRandomAccessStream pngStream;
                pdfPage.RenderToStreamAsync(pngStream, opts).get();

                const uint64_t pngSize64 = pngStream.Size();
                if (pngSize64 > 0 && pngSize64 <= 32ull * 1024ull * 1024ull) {
                    pngStream.Seek(0);
                    std::vector<uint8_t> png(static_cast<size_t>(pngSize64));
                    winrt::Windows::Storage::Streams::DataReader reader(pngStream);
                    reader.LoadAsync(static_cast<uint32_t>(pngSize64)).get();
                    reader.ReadBytes(winrt::array_view<uint8_t>(
                        png.data(), png.data() + png.size()));
                    (void)reader.DetachStream();

                    if (parsePngDimensions(png.data(), png.size(), out.width, out.height)) {
                        out.png = std::move(png);
                        out.ok = true;
                    } else {
                        out.error = "PDF render produced an invalid PNG";
                    }
                } else {
                    out.error = "PDF render produced no image";
                }
            }
        }
    } catch (const winrt::hresult_error& ex) {
        if (static_cast<uint32_t>(ex.code().value) == 0x8007052Bu) {
            out.passwordProtected = true;
            out.error = "PDF is password protected";
        } else {
            out.error = "PDF render failed";
            try {
                const std::wstring msg = ex.message().c_str();
                if (!msg.empty()) {
                    out.error += ": " + WinUtils::wstringToUtf8(msg);
                }
            } catch (...) {
            }
        }
    } catch (...) {
        out.error = "PDF render failed";
    }

    // 在 CoUninitialize 与 DLL_PROCESS_DETACH 前释放 C++/WinRT 激活工厂缓存
    winrt::clear_factory_cache();
    if (needUninit) {
        CoUninitialize();
    }
    return out;
}

PdfRenderOutcome renderPdfPage(const std::vector<uint8_t>& pdfBytes,
                               int page,
                               uint32_t targetWidth) {
    if (isCurrentThreadSta()) {
        auto shared = std::make_shared<PdfRenderOutcome>();
        auto sharedBytes = std::make_shared<std::vector<uint8_t>>(pdfBytes);
        std::thread worker([shared, sharedBytes, page, targetWidth]() {
            *shared = renderPdfPageOnMta(*sharedBytes, page, targetWidth);
        });
        if (joinWorkerWhilePumpingSentMessages(worker, 8000)) {
            return *shared;
        }
        PdfRenderOutcome timeout;
        timeout.error = "PDF render timed out";
        return timeout;
    }
    return renderPdfPageOnMta(pdfBytes, page, targetWidth);
}

// ─────────────────────────────────────────────────────────────────────────────
// 媒体元数据与视频缩略图 (Shell 属性存储 + IShellItemImageFactory + WIC)
// ─────────────────────────────────────────────────────────────────────────────
uint64_t propUInt64(IPropertyStore* store, REFPROPERTYKEY key) {
    if (!store) return 0;
    PROPVARIANT pv;
    PropVariantInit(&pv);
    uint64_t v = 0;
    if (SUCCEEDED(store->GetValue(key, &pv))) {
        switch (pv.vt) {
            case VT_UI8:
                v = pv.uhVal.QuadPart;
                break;
            case VT_I8:
                v = pv.hVal.QuadPart > 0 ? static_cast<uint64_t>(pv.hVal.QuadPart) : 0;
                break;
            case VT_UI4:
                v = pv.ulVal;
                break;
            case VT_I4:
                v = pv.lVal > 0 ? static_cast<uint64_t>(pv.lVal) : 0;
                break;
            case VT_UI2:
                v = pv.uiVal;
                break;
            case VT_I2:
                v = pv.iVal > 0 ? static_cast<uint64_t>(pv.iVal) : 0;
                break;
            case VT_BOOL:
                v = pv.boolVal != VARIANT_FALSE ? 1 : 0;
                break;
            case VT_FILETIME:
                v = (static_cast<uint64_t>(pv.filetime.dwHighDateTime) << 32) |
                    pv.filetime.dwLowDateTime;
                break;
            default:
                break;
        }
    }
    PropVariantClear(&pv);
    return v;
}

std::string propString(IPropertyStore* store, REFPROPERTYKEY key) {
    if (!store) return {};
    PROPVARIANT pv;
    PropVariantInit(&pv);
    std::string out;
    if (SUCCEEDED(store->GetValue(key, &pv))) {
        if (pv.vt == VT_LPWSTR && pv.pwszVal) {
            out = WinUtils::wstringToUtf8(pv.pwszVal);
        } else if (pv.vt == VT_BSTR && pv.bstrVal) {
            out = WinUtils::wstringToUtf8(pv.bstrVal);
        }
    }
    PropVariantClear(&pv);
    return WinUtils::sanitizeUtf8(out);
}

struct MediaProbe {
    uint64_t durationMs = 0;
    uint32_t width = 0;
    uint32_t height = 0;
    std::string videoCodec;
    std::string audioCodec;
    int bitrate = 0;
    bool hasVideo = false;
    bool hasAudio = false;
    bool propsOk = false;
    bool thumbOk = false;
    uint32_t thumbWidth = 0;
    uint32_t thumbHeight = 0;
    std::string thumbPathUtf8;
};

bool extractAndSaveVideoThumbnail(IWICImagingFactory* factory,
                                  const std::wstring& mediaPath,
                                  const std::filesystem::path& cacheDir,
                                  const std::string& cacheFileName,
                                  MediaProbe& out) {
    if (!factory || cacheDir.empty() || cacheFileName.empty()) return false;
    Microsoft::WRL::ComPtr<IShellItem> item;
    if (FAILED(SHCreateItemFromParsingName(mediaPath.c_str(), nullptr, IID_PPV_ARGS(&item))) ||
        !item) {
        return false;
    }
    Microsoft::WRL::ComPtr<IShellItemImageFactory> imageFactory;
    if (FAILED(item.As(&imageFactory)) || !imageFactory) {
        return false;
    }

    const SIZE box{640, 360};
    HBITMAP hBmp = nullptr;
    HRESULT hr = imageFactory->GetImage(box, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY, &hBmp);
    if (FAILED(hr) || !hBmp) {
        hr = imageFactory->GetImage(box, SIIGBF_BIGGERSIZEOK, &hBmp);
    }
    if (FAILED(hr) || !hBmp) {
        return false;
    }

    bool saved = false;
    BITMAP bm{};
    if (GetObjectW(hBmp, sizeof(bm), &bm) != 0 &&
        bm.bmWidth > 0 && bm.bmHeight != 0 &&
        bm.bmWidth <= 4096 && std::abs(bm.bmHeight) <= 4096) {
        const uint32_t w = static_cast<uint32_t>(bm.bmWidth);
        const uint32_t h = static_cast<uint32_t>(std::abs(bm.bmHeight));
        BITMAPINFO bmi{};
        bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        bmi.bmiHeader.biWidth = static_cast<LONG>(w);
        bmi.bmiHeader.biHeight = -static_cast<LONG>(h);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        std::vector<uint8_t> bgra(static_cast<size_t>(w) * h * 4u, 0);
        HDC hdc = GetDC(nullptr);
        if (hdc) {
            const int lines = GetDIBits(hdc, hBmp, 0, h, bgra.data(), &bmi, DIB_RGB_COLORS);
            ReleaseDC(nullptr, hdc);
            if (lines > 0) {
                bool hasAlpha = false;
                for (size_t i = 3; i < bgra.size(); i += 4) {
                    if (bgra[i] != 0) {
                        hasAlpha = true;
                        break;
                    }
                }
                if (!hasAlpha) {
                    for (size_t i = 3; i < bgra.size(); i += 4) {
                        bgra[i] = 255;
                    }
                }

                std::error_code ec;
                std::filesystem::create_directories(cacheDir, ec);
                if (!ec) {
                    const std::filesystem::path finalPath =
                        cacheDir / std::filesystem::path(WinUtils::utf8ToWstring(cacheFileName));
                    const std::wstring tmpPath = finalPath.wstring() + L"." +
                        std::to_wstring(GetCurrentProcessId()) + L"." +
                        std::to_wstring(GetCurrentThreadId()) + L".tmp";
                    if (encodeBgraToPngFile(factory, bgra.data(), w, h, tmpPath)) {
                        if (MoveFileExW(tmpPath.c_str(), finalPath.c_str(),
                                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
                            out.thumbOk = true;
                            out.thumbWidth = w;
                            out.thumbHeight = h;
                            out.thumbPathUtf8 = WinUtils::pathToUtf8(finalPath);
                            saved = true;
                        } else {
                            DeleteFileW(tmpPath.c_str());
                        }
                    } else {
                        DeleteFileW(tmpPath.c_str());
                    }
                }
            }
        }
    }
    DeleteObject(hBmp);
    return saved;
}

MediaProbe probeMedia(const std::wstring& path,
                      bool wantThumb,
                      const std::filesystem::path& cacheDir,
                      const std::string& cacheFileName) {
    auto shared = std::make_shared<MediaProbe>();
    std::thread worker([shared, path, wantThumb, cacheDir, cacheFileName]() {
        const HRESULT hrCo = CoInitializeEx(
            nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        const bool needUninit = SUCCEEDED(hrCo);

        Microsoft::WRL::ComPtr<IPropertyStore> store;
        if (SUCCEEDED(SHGetPropertyStoreFromParsingName(
                path.c_str(), nullptr, GPS_DEFAULT, IID_PPV_ARGS(&store))) &&
            store) {
            shared->propsOk = true;
            shared->durationMs = propUInt64(store.Get(), PKEY_Media_Duration) / 10000ull;
            const uint64_t w = propUInt64(store.Get(), PKEY_Video_FrameWidth);
            const uint64_t h = propUInt64(store.Get(), PKEY_Video_FrameHeight);
            shared->width = static_cast<uint32_t>((std::min)(w, static_cast<uint64_t>(65535)));
            shared->height = static_cast<uint32_t>((std::min)(h, static_cast<uint64_t>(65535)));
            shared->videoCodec = propString(store.Get(), PKEY_Video_Compression);
            shared->audioCodec = propString(store.Get(), PKEY_Audio_Compression);
            if (shared->audioCodec.empty()) {
                shared->audioCodec = propString(store.Get(), PKEY_Audio_Format);
            }
            const uint64_t audioBitrate = propUInt64(store.Get(), PKEY_Audio_EncodingBitrate);
            uint64_t bitrate = propUInt64(store.Get(), PKEY_Video_TotalBitrate);
            if (bitrate == 0) bitrate = audioBitrate;
            if (bitrate > static_cast<uint64_t>((std::numeric_limits<int>::max)())) {
                bitrate = static_cast<uint64_t>((std::numeric_limits<int>::max)());
            }
            shared->bitrate = static_cast<int>(bitrate);
            const uint64_t audioChannels = propUInt64(store.Get(), PKEY_Audio_ChannelCount);
            shared->hasAudio = !shared->audioCodec.empty() || audioBitrate > 0 || audioChannels > 0;
        }

        if (wantThumb && !cacheDir.empty() && !cacheFileName.empty()) {
            Microsoft::WRL::ComPtr<IWICImagingFactory> factory;
            if (SUCCEEDED(CoCreateInstance(
                    CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                    IID_PPV_ARGS(&factory))) &&
                factory) {
                extractAndSaveVideoThumbnail(factory.Get(), path, cacheDir, cacheFileName, *shared);
            }
        }

        if (needUninit) {
            CoUninitialize();
        }
    });

    if (joinWorkerWhilePumpingSentMessages(worker, 4000)) {
        return *shared;
    }
    return MediaProbe{};
}

// ─────────────────────────────────────────────────────────────────────────────
// ZIP 读取（OOXML / EPUB 轻量解析，zlib 解压，严格上限）
// ─────────────────────────────────────────────────────────────────────────────
std::string normalizeZipEntryPath(std::string_view raw) {
    std::string out(raw);
    for (char& ch : out) {
        if (ch == '\\') ch = '/';
    }
    while (out.size() >= 2 && out[0] == '.' && out[1] == '/') {
        out.erase(0, 2);
    }
    while (!out.empty() && out.front() == '/') {
        out.erase(0, 1);
    }
    return out;
}

class MemoryZipReader {
public:
    struct Entry {
        std::string name;
        uint16_t method = 0;
        uint16_t flags = 0;
        uint32_t compSize = 0;
        uint32_t uncompSize = 0;
        uint32_t localOffset = 0;
    };

    bool open(const std::vector<uint8_t>& buffer) {
        data_ = buffer.data();
        size_ = buffer.size();
        entries_.clear();
        index_.clear();
        if (!data_ || size_ < 22) return false;

        // 从尾部回扫 EOCD
        const size_t maxBack = (std::min)(size_, static_cast<size_t>(65535 + 22));
        const size_t scanMin = size_ - maxBack;
        size_t eocdPos = std::string::npos;
        for (size_t pos = size_ - 22;; --pos) {
            uint32_t sig = 0;
            std::memcpy(&sig, data_ + pos, 4);
            if (sig == 0x06054b50u) {
                eocdPos = pos;
                break;
            }
            if (pos <= scanMin) break;
        }
        if (eocdPos == std::string::npos) return false;

        auto rd16 = [&](size_t off) -> uint16_t {
            return static_cast<uint16_t>(data_[off]) |
                   (static_cast<uint16_t>(data_[off + 1]) << 8);
        };
        auto rd32 = [&](size_t off) -> uint32_t {
            return static_cast<uint32_t>(data_[off]) |
                   (static_cast<uint32_t>(data_[off + 1]) << 8) |
                   (static_cast<uint32_t>(data_[off + 2]) << 16) |
                   (static_cast<uint32_t>(data_[off + 3]) << 24);
        };
        auto rd64 = [&](size_t off) -> uint64_t {
            return static_cast<uint64_t>(rd32(off)) |
                   (static_cast<uint64_t>(rd32(off + 4)) << 32);
        };

        uint64_t totalEntries = rd16(eocdPos + 10);
        uint64_t cdSize = rd32(eocdPos + 12);
        uint64_t cdOffset = rd32(eocdPos + 16);

        // 基础 ZIP64 支持
        if ((totalEntries == 0xFFFFu || cdOffset == 0xFFFFFFFFu || cdSize == 0xFFFFFFFFu) &&
            eocdPos >= 20) {
            const size_t locPos = eocdPos - 20;
            if (rd32(locPos) == 0x07064b50u) {
                const uint64_t z64Pos = rd64(locPos + 8);
                if (z64Pos + 56 <= size_ && rd32(static_cast<size_t>(z64Pos)) == 0x06064b50u) {
                    totalEntries = rd64(static_cast<size_t>(z64Pos) + 32);
                    cdSize = rd64(static_cast<size_t>(z64Pos) + 40);
                    cdOffset = rd64(static_cast<size_t>(z64Pos) + 48);
                }
            }
        }
        if (cdOffset > size_ || cdSize > size_ || cdOffset + cdSize > size_) {
            return false;
        }

        size_t cursor = static_cast<size_t>(cdOffset);
        const size_t cdEnd = static_cast<size_t>(cdOffset + cdSize);
        while (cursor + 46 <= cdEnd && entries_.size() < 100000) {
            if (rd32(cursor) != 0x02014b50u) break;
            Entry e;
            e.flags = rd16(cursor + 8);
            e.method = rd16(cursor + 10);
            e.compSize = rd32(cursor + 20);
            e.uncompSize = rd32(cursor + 24);
            const uint16_t nameLen = rd16(cursor + 28);
            const uint16_t extraLen = rd16(cursor + 30);
            const uint16_t commentLen = rd16(cursor + 32);
            e.localOffset = rd32(cursor + 42);
            const size_t headerTotal = 46ull + nameLen + extraLen + commentLen;
            if (cursor + headerTotal > cdEnd) break;
            e.name = normalizeZipEntryPath(std::string_view(
                reinterpret_cast<const char*>(data_ + cursor + 46), nameLen));
            index_[WinUtils::toLower(e.name)] = entries_.size();
            entries_.push_back(std::move(e));
            cursor += headerTotal;
        }
        return !entries_.empty();
    }

    const std::vector<Entry>& entries() const noexcept { return entries_; }

    const Entry* findEntry(std::string_view path) const {
        const std::string key = WinUtils::toLower(normalizeZipEntryPath(path));
        auto it = index_.find(key);
        if (it == index_.end()) return nullptr;
        return &entries_[it->second];
    }

    bool hasEntry(std::string_view path) const { return findEntry(path) != nullptr; }

    bool extract(std::string_view path, std::string& out, size_t maxOut) const {
        out.clear();
        const Entry* e = findEntry(path);
        if (!e) return false;
        if ((e->flags & 0x0001u) != 0) return false;  // 加密条目
        if (static_cast<uint64_t>(e->localOffset) + 30 > size_) return false;
        const size_t lo = e->localOffset;
        uint32_t sig = 0;
        std::memcpy(&sig, data_ + lo, 4);
        if (sig != 0x04034b50u) return false;
        auto rd16 = [&](size_t off) -> uint16_t {
            return static_cast<uint16_t>(data_[off]) |
                   (static_cast<uint16_t>(data_[off + 1]) << 8);
        };
        const uint16_t nameLen = rd16(lo + 26);
        const uint16_t extraLen = rd16(lo + 28);
        const uint64_t dataStart = static_cast<uint64_t>(lo) + 30 + nameLen + extraLen;
        if (dataStart + e->compSize > size_) return false;
        const uint8_t* comp = data_ + dataStart;

        if (e->method == 0) {
            const size_t copyLen = (std::min)(static_cast<size_t>(e->compSize), maxOut);
            out.assign(reinterpret_cast<const char*>(comp), copyLen);
            return true;
        }
        if (e->method != 8) return false;

        z_stream zs{};
        zs.next_in = const_cast<Bytef*>(reinterpret_cast<const Bytef*>(comp));
        zs.avail_in = static_cast<uInt>(e->compSize);
        if (inflateInit2(&zs, -MAX_WBITS) != Z_OK) return false;

        out.reserve((std::min)(static_cast<size_t>(e->uncompSize ? e->uncompSize : 65536u), maxOut));
        char chunk[32768];
        int ret = Z_OK;
        while (ret == Z_OK && out.size() < maxOut) {
            zs.next_out = reinterpret_cast<Bytef*>(chunk);
            zs.avail_out = static_cast<uInt>(sizeof(chunk));
            ret = inflate(&zs, Z_NO_FLUSH);
            if (ret != Z_OK && ret != Z_STREAM_END) {
                inflateEnd(&zs);
                out.clear();
                return false;
            }
            const size_t have = sizeof(chunk) - zs.avail_out;
            const size_t canAppend = (std::min)(have, maxOut - out.size());
            out.append(chunk, canAppend);
            if (canAppend < have) break;
        }
        inflateEnd(&zs);
        return true;
    }

private:
    const uint8_t* data_ = nullptr;
    size_t size_ = 0;
    std::vector<Entry> entries_;
    std::unordered_map<std::string, size_t> index_;
};

// ─────────────────────────────────────────────────────────────────────────────
// XML / HTML 轻量文本提取
// ─────────────────────────────────────────────────────────────────────────────
std::string decodeXmlEntities(std::string_view in) {
    std::string out;
    out.reserve(in.size());
    for (size_t i = 0; i < in.size();) {
        if (in[i] != '&') {
            out.push_back(in[i++]);
            continue;
        }
        const size_t semi = in.find(';', i + 1);
        if (semi == std::string_view::npos || semi - i > 14) {
            out.push_back(in[i++]);
            continue;
        }
        const std::string_view ent = in.substr(i + 1, semi - i - 1);
        bool ok = true;
        if (ent == "amp") out.push_back('&');
        else if (ent == "lt") out.push_back('<');
        else if (ent == "gt") out.push_back('>');
        else if (ent == "quot") out.push_back('"');
        else if (ent == "apos") out.push_back('\'');
        else if (ent == "nbsp") out.push_back(' ');
        else if (ent == "mdash") appendUtf8CodePoint(out, 0x2014);
        else if (ent == "ndash") appendUtf8CodePoint(out, 0x2013);
        else if (ent == "hellip") appendUtf8CodePoint(out, 0x2026);
        else if (ent == "ldquo") appendUtf8CodePoint(out, 0x201C);
        else if (ent == "rdquo") appendUtf8CodePoint(out, 0x201D);
        else if (ent == "lsquo") appendUtf8CodePoint(out, 0x2018);
        else if (ent == "rsquo") appendUtf8CodePoint(out, 0x2019);
        else if (ent == "copy") appendUtf8CodePoint(out, 0x00A9);
        else if (ent == "reg") appendUtf8CodePoint(out, 0x00AE);
        else if (ent == "trade") appendUtf8CodePoint(out, 0x2122);
        else if (!ent.empty() && ent[0] == '#') {
            uint32_t cp = 0;
            bool parsed = false;
            if (ent.size() >= 3 && (ent[1] == 'x' || ent[1] == 'X')) {
                parsed = true;
                for (size_t k = 2; k < ent.size(); ++k) {
                    const char c = ent[k];
                    uint32_t nib = 0;
                    if (c >= '0' && c <= '9') nib = static_cast<uint32_t>(c - '0');
                    else if (c >= 'a' && c <= 'f') nib = static_cast<uint32_t>(c - 'a' + 10);
                    else if (c >= 'A' && c <= 'F') nib = static_cast<uint32_t>(c - 'A' + 10);
                    else {
                        parsed = false;
                        break;
                    }
                    cp = (cp << 4) | nib;
                    if (cp > 0x10FFFFu) {
                        parsed = false;
                        break;
                    }
                }
            } else {
                parsed = true;
                for (size_t k = 1; k < ent.size(); ++k) {
                    const char c = ent[k];
                    if (c < '0' || c > '9') {
                        parsed = false;
                        break;
                    }
                    cp = cp * 10u + static_cast<uint32_t>(c - '0');
                    if (cp > 0x10FFFFu) {
                        parsed = false;
                        break;
                    }
                }
            }
            if (parsed && cp > 0 && !(cp >= 0xD800u && cp <= 0xDFFFu)) {
                appendUtf8CodePoint(out, cp);
            } else {
                ok = false;
            }
        } else {
            ok = false;
        }
        if (ok) {
            i = semi + 1;
        } else {
            out.push_back(in[i++]);
        }
    }
    return out;
}

struct TextSink {
    std::string text;
    size_t maxChars = kDefaultMaxChars;
    size_t chars = 0;
    bool truncated = false;
    bool pendingSpace = false;

    void appendCodePoint(uint32_t cp) {
        if (truncated) return;
        if (chars >= maxChars) {
            truncated = true;
            return;
        }
        appendUtf8CodePoint(text, cp);
        ++chars;
    }

    void appendChar(char c) { appendCodePoint(static_cast<unsigned char>(c)); }

    void append(std::string_view utf8) {
        if (truncated) return;
        size_t i = 0;
        while (i < utf8.size()) {
            const unsigned char c = static_cast<unsigned char>(utf8[i]);
            size_t len = 1;
            if ((c & 0x80u) == 0) len = 1;
            else if ((c & 0xE0u) == 0xC0u) len = 2;
            else if ((c & 0xF0u) == 0xE0u) len = 3;
            else if ((c & 0xF8u) == 0xF0u) len = 4;
            if (i + len > utf8.size()) len = utf8.size() - i;
            if (chars >= maxChars) {
                truncated = true;
                return;
            }
            text.append(utf8.data() + i, len);
            ++chars;
            i += len;
        }
    }

    void trimTrailingSpaces() {
        while (!text.empty() && (text.back() == ' ' || text.back() == '\t' || text.back() == '\r')) {
            text.pop_back();
            if (chars > 0) --chars;
        }
    }

    void newline() {
        trimTrailingSpaces();
        pendingSpace = false;
        if (!text.empty() && text.back() != '\n') {
            appendChar('\n');
        }
    }

    void tab() {
        trimTrailingSpaces();
        pendingSpace = false;
        if (!text.empty() && text.back() != '\n' && text.back() != '\t') {
            appendChar('\t');
        }
    }

    void appendCollapsed(std::string_view utf8) {
        if (truncated) return;
        size_t i = 0;
        while (i < utf8.size()) {
            const unsigned char c = static_cast<unsigned char>(utf8[i]);
            size_t len = 1;
            if ((c & 0x80u) == 0) len = 1;
            else if ((c & 0xE0u) == 0xC0u) len = 2;
            else if ((c & 0xF0u) == 0xE0u) len = 3;
            else if ((c & 0xF8u) == 0xF0u) len = 4;
            if (i + len > utf8.size()) len = utf8.size() - i;

            if (len == 1 && (c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == '\f')) {
                pendingSpace = true;
                i += len;
                continue;
            }
            if (pendingSpace) {
                if (!text.empty() && text.back() != '\n' && text.back() != ' ') {
                    appendChar(' ');
                }
                pendingSpace = false;
            }
            if (chars >= maxChars) {
                truncated = true;
                return;
            }
            text.append(utf8.data() + i, len);
            ++chars;
            i += len;
        }
    }

    void finish() {
        trimTrailingSpaces();
        pendingSpace = false;
        while (!text.empty() && text.back() == '\n') {
            text.pop_back();
            if (chars > 0) --chars;
        }
    }
};

struct XmlTag {
    bool valid = false;
    bool isClosing = false;
    bool selfClosing = false;
    std::string_view prefix;
    std::string_view local;
    size_t attrStart = 0;
    size_t closeBracket = 0;
};

bool parseXmlTag(std::string_view xml, size_t lt, XmlTag& tag) {
    tag = {};
    if (lt >= xml.size() || xml[lt] != '<' || lt + 1 >= xml.size()) return false;
    size_t p = lt + 1;
    const char first = xml[p];
    if (first == '!' || first == '?') return false;
    bool closing = false;
    if (first == '/') {
        closing = true;
        ++p;
    }
    const size_t nameStart = p;
    while (p < xml.size() && !std::isspace(static_cast<unsigned char>(xml[p])) &&
           xml[p] != '>' && xml[p] != '/') {
        ++p;
    }
    if (p == nameStart) return false;
    const size_t nameEnd = p;
    const size_t gt = xml.find('>', p);
    if (gt == std::string_view::npos) return false;

    tag.valid = true;
    tag.isClosing = closing;
    tag.selfClosing = !closing && gt > nameEnd && xml[gt - 1] == '/';
    tag.attrStart = nameEnd;
    tag.closeBracket = gt;

    const std::string_view name = xml.substr(nameStart, nameEnd - nameStart);
    const size_t colon = name.find(':');
    if (colon == std::string_view::npos) {
        tag.prefix = {};
        tag.local = name;
    } else {
        tag.prefix = name.substr(0, colon);
        tag.local = name.substr(colon + 1);
    }
    return true;
}

bool tagMatches(const XmlTag& tag, std::string_view prefix, std::string_view local) {
    return iequals(tag.local, local) &&
           (prefix.empty() || iequals(tag.prefix, prefix));
}

std::string_view getXmlAttr(std::string_view xml, const XmlTag& tag, std::string_view attrName) {
    size_t p = tag.attrStart;
    const size_t end = tag.closeBracket;
    while (p < end) {
        while (p < end && (std::isspace(static_cast<unsigned char>(xml[p])) || xml[p] == '/')) ++p;
        if (p >= end) break;
        const size_t nameStart = p;
        while (p < end && !std::isspace(static_cast<unsigned char>(xml[p])) &&
               xml[p] != '=' && xml[p] != '/' && xml[p] != '>') {
            ++p;
        }
        const std::string_view name = xml.substr(nameStart, p - nameStart);
        while (p < end && std::isspace(static_cast<unsigned char>(xml[p]))) ++p;
        if (p >= end || xml[p] != '=') {
            continue;
        }
        ++p;
        while (p < end && std::isspace(static_cast<unsigned char>(xml[p]))) ++p;
        if (p >= end) break;
        std::string_view value;
        if (xml[p] == '"' || xml[p] == '\'') {
            const char quote = xml[p++];
            const size_t closeQuote = xml.find(quote, p);
            if (closeQuote == std::string_view::npos || closeQuote > end) break;
            value = xml.substr(p, closeQuote - p);
            p = closeQuote + 1;
        } else {
            const size_t valStart = p;
            while (p < end && !std::isspace(static_cast<unsigned char>(xml[p])) && xml[p] != '/') ++p;
            value = xml.substr(valStart, p - valStart);
        }
        if (iequals(name, attrName)) {
            return value;
        }
    }
    return {};
}

size_t findClosingTag(std::string_view xml, size_t start, std::string_view prefix, std::string_view local) {
    size_t pos = start;
    while (pos < xml.size()) {
        const size_t lt = xml.find('<', pos);
        if (lt == std::string_view::npos) return std::string_view::npos;
        XmlTag tag;
        if (!parseXmlTag(xml, lt, tag)) {
            pos = lt + 1;
            continue;
        }
        if (tag.isClosing && tagMatches(tag, prefix, local)) {
            return lt;
        }
        pos = tag.closeBracket + 1;
    }
    return std::string_view::npos;
}

struct OfficeTextResult {
    bool ok = false;
    bool truncated = false;
    std::string text;
    int paragraphCount = 0;
    int slideCount = 0;
    std::string error;
};

OfficeTextResult extractWordXmlText(const std::string& xml, size_t maxChars) {
    OfficeTextResult res;
    TextSink sink;
    sink.maxChars = maxChars;
    int paragraphs = 0;
    bool inParagraph = false;
    bool paragraphHasText = false;

    size_t i = 0;
    while (i < xml.size() && !sink.truncated) {
        const size_t lt = xml.find('<', i);
        if (lt == std::string::npos) break;
        if (xml.compare(lt, 4, "<!--") == 0) {
            const size_t end = xml.find("-->", lt + 4);
            i = (end == std::string::npos) ? xml.size() : end + 3;
            continue;
        }
        if (xml.compare(lt, 9, "<![CDATA[") == 0) {
            const size_t end = xml.find("]]>", lt + 9);
            if (end == std::string::npos) break;
            const std::string chunk = decodeXmlEntities(
                std::string_view(xml).substr(lt + 9, end - (lt + 9)));
            sink.append(chunk);
            if (!chunk.empty()) paragraphHasText = true;
            i = end + 3;
            continue;
        }
        XmlTag tag;
        if (!parseXmlTag(xml, lt, tag)) {
            i = lt + 1;
            continue;
        }

        if (tagMatches(tag, "w", "p")) {
            if (tag.isClosing) {
                if (inParagraph && paragraphHasText) ++paragraphs;
                inParagraph = false;
                paragraphHasText = false;
                sink.newline();
            } else if (!tag.selfClosing) {
                inParagraph = true;
                paragraphHasText = false;
            }
        } else if (tagMatches(tag, "w", "t") && !tag.isClosing && !tag.selfClosing) {
            const size_t closePos = findClosingTag(xml, tag.closeBracket + 1, "w", "t");
            if (closePos != std::string::npos) {
                const std::string text = decodeXmlEntities(
                    std::string_view(xml).substr(tag.closeBracket + 1, closePos - (tag.closeBracket + 1)));
                for (unsigned char c : text) {
                    if (c != ' ' && c != '\t' && c != '\r' && c != '\n') {
                        paragraphHasText = true;
                        break;
                    }
                }
                sink.append(text);
                const size_t gt = xml.find('>', closePos);
                i = (gt == std::string::npos) ? xml.size() : gt + 1;
                continue;
            }
        } else if (tagMatches(tag, "w", "br") || tagMatches(tag, "w", "cr")) {
            sink.newline();
        } else if (tagMatches(tag, "w", "tab")) {
            sink.tab();
        } else if (tagMatches(tag, "w", "tc") && tag.isClosing) {
            sink.tab();
        } else if (tagMatches(tag, "w", "tr") && tag.isClosing) {
            sink.newline();
        }
        i = tag.closeBracket + 1;
    }
    if (inParagraph && paragraphHasText) ++paragraphs;
    sink.finish();
    res.ok = true;
    res.truncated = sink.truncated;
    res.text = std::move(sink.text);
    res.paragraphCount = paragraphs;
    return res;
}

OfficeTextResult extractDrawingXmlText(const std::string& xml, size_t maxChars) {
    OfficeTextResult res;
    TextSink sink;
    sink.maxChars = maxChars;
    int paragraphs = 0;
    bool inParagraph = false;
    bool paragraphHasText = false;

    size_t i = 0;
    while (i < xml.size() && !sink.truncated) {
        const size_t lt = xml.find('<', i);
        if (lt == std::string::npos) break;
        if (xml.compare(lt, 4, "<!--") == 0) {
            const size_t end = xml.find("-->", lt + 4);
            i = (end == std::string::npos) ? xml.size() : end + 3;
            continue;
        }
        XmlTag tag;
        if (!parseXmlTag(xml, lt, tag)) {
            i = lt + 1;
            continue;
        }
        if (tagMatches(tag, "a", "p")) {
            if (tag.isClosing) {
                if (inParagraph && paragraphHasText) ++paragraphs;
                inParagraph = false;
                paragraphHasText = false;
                sink.newline();
            } else if (!tag.selfClosing) {
                inParagraph = true;
                paragraphHasText = false;
            }
        } else if (tagMatches(tag, "a", "t") && !tag.isClosing && !tag.selfClosing) {
            const size_t closePos = findClosingTag(xml, tag.closeBracket + 1, "a", "t");
            if (closePos != std::string::npos) {
                const std::string text = decodeXmlEntities(
                    std::string_view(xml).substr(tag.closeBracket + 1, closePos - (tag.closeBracket + 1)));
                for (unsigned char c : text) {
                    if (c != ' ' && c != '\t' && c != '\r' && c != '\n') {
                        paragraphHasText = true;
                        break;
                    }
                }
                sink.append(text);
                const size_t gt = xml.find('>', closePos);
                i = (gt == std::string::npos) ? xml.size() : gt + 1;
                continue;
            }
        } else if (tagMatches(tag, "a", "br")) {
            sink.newline();
        } else if (tagMatches(tag, "a", "tab")) {
            sink.tab();
        }
        i = tag.closeBracket + 1;
    }
    if (inParagraph && paragraphHasText) ++paragraphs;
    sink.finish();
    res.ok = true;
    res.truncated = sink.truncated;
    res.text = std::move(sink.text);
    res.paragraphCount = paragraphs;
    return res;
}

void extractHtmlText(const std::string& html, TextSink& sink) {
    size_t i = 0;
    while (i < html.size() && !sink.truncated) {
        const size_t lt = html.find('<', i);
        if (lt == std::string::npos) {
            sink.appendCollapsed(decodeXmlEntities(std::string_view(html).substr(i)));
            break;
        }
        if (lt > i) {
            sink.appendCollapsed(decodeXmlEntities(std::string_view(html).substr(i, lt - i)));
        }
        if (html.compare(lt, 4, "<!--") == 0) {
            const size_t end = html.find("-->", lt + 4);
            i = (end == std::string::npos) ? html.size() : end + 3;
            continue;
        }
        if (html.compare(lt, 9, "<![CDATA[") == 0) {
            const size_t end = html.find("]]>", lt + 9);
            if (end == std::string::npos) break;
            sink.appendCollapsed(std::string_view(html).substr(lt + 9, end - (lt + 9)));
            i = end + 3;
            continue;
        }
        XmlTag tag;
        if (!parseXmlTag(html, lt, tag)) {
            i = lt + 1;
            continue;
        }

        // 跳过 script / style / head 内容
        if (!tag.isClosing && !tag.selfClosing &&
            (tagMatches(tag, "", "script") || tagMatches(tag, "", "style") ||
             tagMatches(tag, "", "head"))) {
            const std::string_view local = tag.local;
            size_t searchPos = tag.closeBracket + 1;
            size_t skipTo = html.size();
            while (searchPos < html.size()) {
                const size_t nextLt = html.find('<', searchPos);
                if (nextLt == std::string::npos) break;
                XmlTag closeTag;
                if (parseXmlTag(html, nextLt, closeTag) && closeTag.isClosing &&
                    iequals(closeTag.local, local)) {
                    skipTo = closeTag.closeBracket + 1;
                    break;
                }
                searchPos = nextLt + 1;
            }
            i = skipTo;
            continue;
        }

        if (tag.isClosing || tag.selfClosing) {
            const std::string_view local = tag.local;
            if (iequals(local, "br") || iequals(local, "hr")) {
                sink.newline();
            } else if (iequals(local, "p") || iequals(local, "div") ||
                       iequals(local, "h1") || iequals(local, "h2") ||
                       iequals(local, "h3") || iequals(local, "h4") ||
                       iequals(local, "h5") || iequals(local, "h6") ||
                       iequals(local, "li") || iequals(local, "tr") ||
                       iequals(local, "blockquote") || iequals(local, "section") ||
                       iequals(local, "article") || iequals(local, "header") ||
                       iequals(local, "footer") || iequals(local, "pre") ||
                       iequals(local, "table") || iequals(local, "ul") ||
                       iequals(local, "ol") || iequals(local, "dd") ||
                       iequals(local, "dt")) {
                sink.newline();
            } else if (iequals(local, "td") || iequals(local, "th")) {
                sink.tab();
            }
        }
        i = tag.closeBracket + 1;
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// EPUB
// ─────────────────────────────────────────────────────────────────────────────
std::string urlDecodePercent(std::string_view s) {
    std::string out;
    out.reserve(s.size());
    auto hexVal = [](char c) -> int {
        if (c >= '0' && c <= '9') return c - '0';
        if (c >= 'a' && c <= 'f') return c - 'a' + 10;
        if (c >= 'A' && c <= 'F') return c - 'A' + 10;
        return -1;
    };
    for (size_t i = 0; i < s.size(); ++i) {
        if (s[i] == '%' && i + 2 < s.size()) {
            const int hi = hexVal(s[i + 1]);
            const int lo = hexVal(s[i + 2]);
            if (hi >= 0 && lo >= 0) {
                out.push_back(static_cast<char>((hi << 4) | lo));
                i += 2;
                continue;
            }
        }
        out.push_back(s[i]);
    }
    return out;
}

std::string resolveZipPath(std::string_view baseDir, std::string_view href) {
    std::string h(href);
    const size_t cut = h.find_first_of("?#");
    if (cut != std::string::npos) h.resize(cut);
    h = urlDecodePercent(h);
    for (char& c : h) {
        if (c == '\\') c = '/';
    }
    std::string combined;
    if (!h.empty() && h[0] == '/') {
        combined = h.substr(1);
    } else if (!baseDir.empty()) {
        combined.assign(baseDir);
        combined.push_back('/');
        combined += h;
    } else {
        combined = h;
    }
    std::vector<std::string> parts;
    size_t pos = 0;
    while (pos <= combined.size()) {
        const size_t slash = combined.find('/', pos);
        const std::string seg = combined.substr(
            pos, slash == std::string::npos ? std::string::npos : slash - pos);
        if (seg.empty() || seg == ".") {
            // skip
        } else if (seg == "..") {
            if (!parts.empty()) parts.pop_back();
        } else {
            parts.push_back(seg);
        }
        if (slash == std::string::npos) break;
        pos = slash + 1;
    }
    std::string out;
    for (size_t i = 0; i < parts.size(); ++i) {
        if (i) out.push_back('/');
        out += parts[i];
    }
    return out;
}

OfficeTextResult extractEpubFromBytes(const std::vector<uint8_t>& bytes, size_t maxChars) {
    OfficeTextResult res;
    MemoryZipReader zip;
    if (!zip.open(bytes)) {
        res.error = "invalid EPUB package";
        return res;
    }

    std::string opfPath;
    std::string containerXml;
    if (zip.extract("META-INF/container.xml", containerXml, 1024 * 1024)) {
        size_t pos = 0;
        while (pos < containerXml.size()) {
            const size_t lt = containerXml.find('<', pos);
            if (lt == std::string::npos) break;
            XmlTag tag;
            if (!parseXmlTag(containerXml, lt, tag)) {
                pos = lt + 1;
                continue;
            }
            if (!tag.isClosing && tagMatches(tag, "", "rootfile")) {
                const std::string fullPath = decodeXmlEntities(getXmlAttr(containerXml, tag, "full-path"));
                if (!fullPath.empty()) {
                    opfPath = resolveZipPath({}, fullPath);
                    break;
                }
            }
            pos = tag.closeBracket + 1;
        }
    }

    std::string baseDir;
    if (!opfPath.empty()) {
        const size_t slash = opfPath.find_last_of('/');
        if (slash != std::string::npos) {
            baseDir = opfPath.substr(0, slash);
        }
    }

    std::vector<std::string> spinePaths;
    if (!opfPath.empty() && zip.hasEntry(opfPath)) {
        std::string opf;
        if (zip.extract(opfPath, opf, 8ull * 1024ull * 1024ull)) {
            std::unordered_map<std::string, std::string> manifestById;
            std::vector<std::string> spineIds;
            size_t pos = 0;
            while (pos < opf.size()) {
                const size_t lt = opf.find('<', pos);
                if (lt == std::string::npos) break;
                XmlTag tag;
                if (!parseXmlTag(opf, lt, tag)) {
                    pos = lt + 1;
                    continue;
                }
                if (!tag.isClosing && tagMatches(tag, "", "item")) {
                    const std::string id = decodeXmlEntities(getXmlAttr(opf, tag, "id"));
                    const std::string href = decodeXmlEntities(getXmlAttr(opf, tag, "href"));
                    if (!id.empty() && !href.empty()) {
                        manifestById[WinUtils::toLower(id)] = resolveZipPath(baseDir, href);
                    }
                } else if (!tag.isClosing && tagMatches(tag, "", "itemref")) {
                    const std::string idref = decodeXmlEntities(getXmlAttr(opf, tag, "idref"));
                    if (!idref.empty()) {
                        spineIds.push_back(WinUtils::toLower(idref));
                    }
                }
                pos = tag.closeBracket + 1;
            }
            for (const auto& id : spineIds) {
                auto it = manifestById.find(id);
                if (it != manifestById.end()) {
                    spinePaths.push_back(it->second);
                }
            }
        }
    }

    if (spinePaths.empty()) {
        std::vector<std::string> all;
        for (const auto& e : zip.entries()) {
            const std::string lower = WinUtils::toLower(e.name);
            if (lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm")) {
                if (lower.find("nav") == std::string::npos &&
                    lower.find("toc") == std::string::npos) {
                    all.push_back(e.name);
                }
            }
        }
        std::sort(all.begin(), all.end());
        spinePaths = std::move(all);
    }

    if (spinePaths.empty()) {
        res.error = "EPUB contains no readable XHTML content";
        return res;
    }

    TextSink sink;
    sink.maxChars = maxChars;
    size_t docsRead = 0;
    for (const auto& path : spinePaths) {
        if (sink.truncated) break;
        if (++docsRead > kMaxEpubDocuments) {
            sink.truncated = true;
            break;
        }
        std::string xhtml;
        if (!zip.extract(path, xhtml, kMaxEpubDocBytes)) continue;
        const size_t before = sink.chars;
        extractHtmlText(xhtml, sink);
        if (sink.chars > before) {
            sink.newline();
        }
    }
    sink.finish();

    res.ok = true;
    res.truncated = sink.truncated;
    res.text = std::move(sink.text);
    res.paragraphCount = static_cast<int>(countNonEmptyLines(res.text));
    return res;
}

// ─────────────────────────────────────────────────────────────────────────────
// OOXML (DOCX / PPTX)
// ─────────────────────────────────────────────────────────────────────────────
OfficeTextResult extractDocxFromBytes(const std::vector<uint8_t>& bytes, size_t maxChars) {
    OfficeTextResult res;
    MemoryZipReader zip;
    if (!zip.open(bytes)) {
        res.error = "invalid DOCX package";
        return res;
    }
    std::string docPath = "word/document.xml";
    if (!zip.hasEntry(docPath)) {
        // 通过 _rels/.rels 查找主文档
        std::string rels;
        if (zip.extract("_rels/.rels", rels, 1024 * 1024)) {
            size_t pos = 0;
            while (pos < rels.size()) {
                const size_t lt = rels.find('<', pos);
                if (lt == std::string::npos) break;
                XmlTag tag;
                if (!parseXmlTag(rels, lt, tag)) {
                    pos = lt + 1;
                    continue;
                }
                if (!tag.isClosing && tagMatches(tag, "", "relationship")) {
                    const std::string type = WinUtils::toLower(
                        decodeXmlEntities(getXmlAttr(rels, tag, "type")));
                    const std::string target = normalizeZipEntryPath(
                        decodeXmlEntities(getXmlAttr(rels, tag, "target")));
                    if (type.find("officedocument") != std::string::npos &&
                        !target.empty() && zip.hasEntry(target)) {
                        docPath = target;
                        break;
                    }
                }
                pos = tag.closeBracket + 1;
            }
        }
    }
    if (!zip.hasEntry(docPath)) {
        res.error = "DOCX main document not found";
        return res;
    }
    std::string xml;
    if (!zip.extract(docPath, xml, kMaxZipEntryBytes)) {
        res.error = "failed to extract DOCX document";
        return res;
    }
    return extractWordXmlText(xml, maxChars);
}

OfficeTextResult extractPptxFromBytes(const std::vector<uint8_t>& bytes, size_t maxChars) {
    OfficeTextResult res;
    MemoryZipReader zip;
    if (!zip.open(bytes)) {
        res.error = "invalid PPTX package";
        return res;
    }
    std::vector<std::pair<int, std::string>> slides;
    static constexpr std::string_view kPrefix = "ppt/slides/slide";
    static constexpr std::string_view kSuffix = ".xml";
    for (const auto& e : zip.entries()) {
        const std::string lower = WinUtils::toLower(e.name);
        if (lower.size() > kPrefix.size() + kSuffix.size() &&
            lower.compare(0, kPrefix.size(), kPrefix) == 0 &&
            lower.compare(lower.size() - kSuffix.size(), kSuffix.size(), kSuffix) == 0) {
            const std::string_view numPart(
                lower.data() + kPrefix.size(),
                lower.size() - kPrefix.size() - kSuffix.size());
            int slideNo = 0;
            bool valid = !numPart.empty();
            for (char ch : numPart) {
                if (ch < '0' || ch > '9') {
                    valid = false;
                    break;
                }
                slideNo = slideNo * 10 + (ch - '0');
                if (slideNo > 100000) {
                    valid = false;
                    break;
                }
            }
            if (valid && slideNo > 0) {
                slides.push_back({slideNo, e.name});
            }
        }
    }
    if (slides.empty()) {
        res.error = "PPTX contains no slides";
        return res;
    }
    std::sort(slides.begin(), slides.end(),
              [](const auto& a, const auto& b) { return a.first < b.first; });
    res.slideCount = static_cast<int>(slides.size());

    TextSink sink;
    sink.maxChars = maxChars;
    int paragraphs = 0;
    for (const auto& [slideNo, path] : slides) {
        (void)slideNo;
        if (sink.truncated) break;
        std::string xml;
        if (!zip.extract(path, xml, kMaxZipEntryBytes)) continue;
        const OfficeTextResult part = extractDrawingXmlText(xml, maxChars);
        paragraphs += part.paragraphCount;
        const size_t before = sink.chars;
        sink.append(part.text);
        if (sink.chars > before) sink.newline();
        if (part.truncated) sink.truncated = true;
    }
    sink.finish();

    res.ok = true;
    res.truncated = sink.truncated;
    res.text = std::move(sink.text);
    res.paragraphCount = paragraphs;
    return res;
}

// ─────────────────────────────────────────────────────────────────────────────
// RTF
// ─────────────────────────────────────────────────────────────────────────────
int hexDigit(char c) noexcept {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

OfficeTextResult extractRtfFromBytes(const std::vector<uint8_t>& bytes, size_t maxChars) {
    OfficeTextResult res;
    std::string_view raw(reinterpret_cast<const char*>(bytes.data()), bytes.size());
    size_t start = 0;
    if (raw.size() >= 3 && static_cast<unsigned char>(raw[0]) == 0xEF &&
        static_cast<unsigned char>(raw[1]) == 0xBB &&
        static_cast<unsigned char>(raw[2]) == 0xBF) {
        start = 3;
    }
    if (raw.find("{\\rtf", start) == std::string_view::npos) {
        res.error = "invalid RTF file";
        return res;
    }

    TextSink sink;
    sink.maxChars = maxChars;
    bool skip = false;
    std::vector<bool> skipStack;
    bool pendingHigh = false;
    uint32_t highSurrogate = 0;
    std::string hexBytes;

    auto flushHex = [&]() {
        if (hexBytes.empty()) return;
        if (hexBytes.size() == 1 && static_cast<unsigned char>(hexBytes[0]) < 0x80) {
            sink.appendChar(hexBytes[0]);
        } else if (TextFilePreviewDecoder::isValidUtf8Buffer(
                       reinterpret_cast<const uint8_t*>(hexBytes.data()), hexBytes.size())) {
            sink.append(hexBytes);
        } else {
            const UINT cp = IsValidCodePage(936) ? 936 : CP_ACP;
            const int wideLen = MultiByteToWideChar(
                cp, 0, hexBytes.data(), static_cast<int>(hexBytes.size()), nullptr, 0);
            if (wideLen > 0) {
                std::wstring wide(static_cast<size_t>(wideLen), L'\0');
                MultiByteToWideChar(
                    cp, 0, hexBytes.data(), static_cast<int>(hexBytes.size()),
                    wide.data(), wideLen);
                sink.append(WinUtils::sanitizeUtf8(WinUtils::wstringToUtf8(wide)));
            }
        }
        hexBytes.clear();
    };

    static const std::string_view kDestinations[] = {
        "fonttbl", "colortbl", "stylesheet", "info", "pict", "object",
        "header", "headerl", "headerr", "headerf", "footer", "footerl",
        "footerr", "footerf", "footnote", "field", "fldinst", "listtable",
        "listoverridetable", "rsidtbl", "generator", "xmlnstbl", "themedata",
        "colorschememapping", "latentstyles", "datastore", "filetbl", "revtbl",
        "bkmkstart", "bkmkend", "shppict", "nonshppict", "pn", "pntext",
        "listtext", "trowd", "cellx", "clvmgf", "clvmrg", "file", "fldpriv",
        "picprop", "blipuid",
    };

    size_t i = start;
    while (i < raw.size() && !sink.truncated) {
        const char c = raw[i];
        if (c == '{') {
            flushHex();
            skipStack.push_back(skip);
            ++i;
        } else if (c == '}') {
            flushHex();
            if (!skipStack.empty()) {
                skip = skipStack.back();
                skipStack.pop_back();
            }
            ++i;
        } else if (c == '\\') {
            flushHex();
            ++i;
            if (i >= raw.size()) break;
            const char n = raw[i];
            if (n == '\'') {
                if (i + 2 < raw.size()) {
                    const int hi = hexDigit(raw[i + 1]);
                    const int lo = hexDigit(raw[i + 2]);
                    if (hi >= 0 && lo >= 0) {
                        if (!skip) hexBytes.push_back(static_cast<char>((hi << 4) | lo));
                        i += 3;
                        continue;
                    }
                }
                ++i;
            } else if (n == '\\' || n == '{' || n == '}') {
                if (!skip) sink.appendChar(n);
                ++i;
            } else if (n == '*') {
                skip = true;
                ++i;
            } else if (n == '~') {
                if (!skip) sink.appendChar(' ');
                ++i;
            } else if (n == '-' || n == '_' || n == ':') {
                ++i;
            } else if (n == '\r' || n == '\n') {
                ++i;
                if (n == '\r' && i < raw.size() && raw[i] == '\n') ++i;
                if (!skip) sink.newline();
            } else if (std::isalpha(static_cast<unsigned char>(n))) {
                const size_t wordStart = i;
                while (i < raw.size() && std::isalpha(static_cast<unsigned char>(raw[i]))) ++i;
                const std::string word = WinUtils::toLower(std::string(raw.substr(wordStart, i - wordStart)));
                bool hasParam = false;
                int param = 0;
                bool neg = false;
                if (i < raw.size() && raw[i] == '-') {
                    neg = true;
                    ++i;
                }
                if (i < raw.size() && std::isdigit(static_cast<unsigned char>(raw[i]))) {
                    hasParam = true;
                    while (i < raw.size() && std::isdigit(static_cast<unsigned char>(raw[i]))) {
                        if (param < 100000000) {
                            param = param * 10 + (raw[i] - '0');
                        }
                        ++i;
                    }
                }
                if (neg) param = -param;
                if (i < raw.size() && raw[i] == ' ') ++i;

                bool isDestination = false;
                for (const auto dest : kDestinations) {
                    if (word == dest) {
                        isDestination = true;
                        break;
                    }
                }
                if (isDestination) {
                    skip = true;
                    continue;
                }
                if (word == "bin" && hasParam && param > 0) {
                    i = (std::min)(raw.size(), i + static_cast<size_t>(param));
                    continue;
                }
                if (skip) continue;

                if (word == "par" || word == "line" || word == "sect" ||
                    word == "page" || word == "row") {
                    sink.newline();
                } else if (word == "tab" || word == "cell") {
                    sink.tab();
                } else if (word == "emdash") {
                    sink.appendCodePoint(0x2014);
                } else if (word == "endash") {
                    sink.appendCodePoint(0x2013);
                } else if (word == "bullet") {
                    sink.appendCodePoint(0x2022);
                } else if (word == "lquote") {
                    sink.appendCodePoint(0x2018);
                } else if (word == "rquote") {
                    sink.appendCodePoint(0x2019);
                } else if (word == "ldblquote") {
                    sink.appendCodePoint(0x201C);
                } else if (word == "rdblquote") {
                    sink.appendCodePoint(0x201D);
                } else if (word == "u" && hasParam) {
                    int v = param;
                    if (v < 0) v += 65536;
                    const uint32_t cp = static_cast<uint32_t>(v & 0xFFFF);
                    if (cp >= 0xD800 && cp <= 0xDBFF) {
                        if (pendingHigh) sink.appendCodePoint(0xFFFD);
                        highSurrogate = cp;
                        pendingHigh = true;
                    } else if (cp >= 0xDC00 && cp <= 0xDFFF && pendingHigh) {
                        const uint32_t full =
                            0x10000u + ((highSurrogate - 0xD800u) << 10) + (cp - 0xDC00u);
                        sink.appendCodePoint(full);
                        pendingHigh = false;
                    } else {
                        if (pendingHigh) {
                            sink.appendCodePoint(0xFFFD);
                            pendingHigh = false;
                        }
                        sink.appendCodePoint(cp);
                    }
                    // 跳过 RTF 回退字符（通常为 '?'）
                    if (i < raw.size() && raw[i] != '\\' && raw[i] != '{' && raw[i] != '}') {
                        ++i;
                    }
                }
            } else {
                ++i;
            }
        } else {
            const unsigned char uc = static_cast<unsigned char>(c);
            if (!skip) {
                if (uc < 0x80) {
                    flushHex();
                    if (uc != '\r' && uc != '\n') {
                        sink.appendChar(c);
                    }
                } else {
                    hexBytes.push_back(c);
                }
            }
            ++i;
        }
    }
    flushHex();
    if (pendingHigh) sink.appendCodePoint(0xFFFD);
    sink.finish();

    res.ok = true;
    res.truncated = sink.truncated;
    res.text = std::move(sink.text);
    res.paragraphCount = static_cast<int>(countNonEmptyLines(res.text));
    return res;
}

// ─────────────────────────────────────────────────────────────────────────────
// 表格 (XLSX / CSV / TSV)
// ─────────────────────────────────────────────────────────────────────────────
struct TableData {
    std::string sheetName;
    std::vector<std::string> headers;
    std::vector<std::vector<std::string>> rows;
    int totalRows = 0;
    bool truncated = false;
};

void normalizeTable(TableData& table, size_t maxCols) {
    size_t cols = table.headers.size();
    for (const auto& row : table.rows) {
        cols = (std::max)(cols, row.size());
    }
    if (cols > maxCols) {
        cols = maxCols;
        table.truncated = true;
    }
    table.headers.resize(cols);
    for (auto& row : table.rows) {
        row.resize(cols);
    }
}

nlohmann::json tableToJson(const TableData& table) {
    nlohmann::json headers = nlohmann::json::array();
    for (const auto& h : table.headers) {
        headers.push_back(WinUtils::sanitizeUtf8(h));
    }
    nlohmann::json rows = nlohmann::json::array();
    for (const auto& row : table.rows) {
        nlohmann::json rowJson = nlohmann::json::array();
        for (const auto& cell : row) {
            rowJson.push_back(WinUtils::sanitizeUtf8(cell));
        }
        rows.push_back(std::move(rowJson));
    }
    return {
        {"sheetName", WinUtils::sanitizeUtf8(table.sheetName)},
        {"headers", std::move(headers)},
        {"rows", std::move(rows)},
        {"totalRows", table.totalRows},
        {"truncated", table.truncated},
    };
}

TableData parseDelimitedText(const std::string& text,
                             char delim,
                             const std::string& sheetName,
                             size_t maxRows,
                             size_t maxCols,
                             size_t maxCellChars) {
    TableData table;
    table.sheetName = sheetName;
    std::vector<std::string> currentRow;
    std::string cell;
    bool inQuotes = false;
    bool rowTouched = false;
    bool headerTaken = false;
    int dataRowCount = 0;
    bool truncated = false;
    bool anyCellTruncated = false;

    auto pushCell = [&]() {
        if (currentRow.size() < maxCols) {
            currentRow.push_back(std::move(cell));
        } else {
            truncated = true;
        }
        cell.clear();
        rowTouched = true;
    };

    auto finishRow = [&]() {
        if (!rowTouched && currentRow.empty() && cell.empty() && !inQuotes) {
            return;
        }
        pushCell();
        if (!headerTaken) {
            table.headers = std::move(currentRow);
            headerTaken = true;
        } else {
            ++dataRowCount;
            if (table.rows.size() < maxRows) {
                table.rows.push_back(std::move(currentRow));
            } else {
                truncated = true;
            }
        }
        currentRow.clear();
        cell.clear();
        rowTouched = false;
    };

    for (size_t i = 0; i < text.size(); ++i) {
        const char c = text[i];
        if (inQuotes) {
            if (c == '"') {
                if (i + 1 < text.size() && text[i + 1] == '"') {
                    if (cell.size() < maxCellChars) cell.push_back('"');
                    else anyCellTruncated = true;
                    ++i;
                } else {
                    inQuotes = false;
                }
            } else {
                if (cell.size() < maxCellChars) cell.push_back(c);
                else anyCellTruncated = true;
            }
        } else {
            if (c == '"' && cell.empty()) {
                inQuotes = true;
                rowTouched = true;
            } else if (c == delim) {
                pushCell();
            } else if (c == '\r') {
                if (i + 1 < text.size() && text[i + 1] == '\n') ++i;
                finishRow();
            } else if (c == '\n') {
                finishRow();
            } else {
                if (cell.size() < maxCellChars) cell.push_back(c);
                else anyCellTruncated = true;
                rowTouched = true;
            }
        }
    }
    if (inQuotes || rowTouched || !cell.empty() || !currentRow.empty()) {
        finishRow();
    }

    table.totalRows = dataRowCount;
    if (dataRowCount > static_cast<int>(table.rows.size())) {
        truncated = true;
    }
    table.truncated = truncated || anyCellTruncated;
    normalizeTable(table, maxCols);
    return table;
}

enum class OfficeFlavor {
    Docx,
    Pptx,
    Xlsx,
    Epub,
    Rtf,
    Csv,
    Tsv,
    Legacy,
};

bool looksLikeZipContainer(const std::vector<uint8_t>& bytes) {
    return bytes.size() >= 4 && bytes[0] == 'P' && bytes[1] == 'K' &&
           (bytes[2] == 0x03 || bytes[2] == 0x05 || bytes[2] == 0x07);
}

bool looksLikeOleCompound(const std::vector<uint8_t>& bytes) {
    static constexpr uint8_t kOleMagic[8] = {
        0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1};
    return bytes.size() >= sizeof(kOleMagic) &&
           std::memcmp(bytes.data(), kOleMagic, sizeof(kOleMagic)) == 0;
}

bool looksLikeRtfDocument(const std::vector<uint8_t>& bytes) {
    size_t i = 0;
    if (bytes.size() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF) {
        i = 3;
    }
    while (i < bytes.size() &&
           (bytes[i] == ' ' || bytes[i] == '\t' || bytes[i] == '\r' || bytes[i] == '\n')) {
        ++i;
    }
    return i + 5 <= bytes.size() && std::memcmp(bytes.data() + i, "{\\rtf", 5) == 0;
}

bool zipContainsEntry(const std::vector<uint8_t>& bytes, const char* entry) {
    MemoryZipReader zip;
    if (!zip.open(bytes)) return false;
    return zip.hasEntry(entry);
}

bool isConvertibleOoxml(const std::vector<uint8_t>& bytes, OfficeFlavor flavor) {
    // 真实 OOXML 必须带 [Content_Types].xml；缺包的损坏/拼装文件直接走轻量解析，避免误调外部 Office。
    if (!looksLikeZipContainer(bytes) || !zipContainsEntry(bytes, "[Content_Types].xml")) {
        return false;
    }
    switch (flavor) {
        case OfficeFlavor::Docx:
            return zipContainsEntry(bytes, "word/document.xml");
        case OfficeFlavor::Pptx:
            return zipContainsEntry(bytes, "ppt/presentation.xml") ||
                   zipContainsEntry(bytes, "ppt/slides/slide1.xml");
        case OfficeFlavor::Xlsx:
            return zipContainsEntry(bytes, "xl/workbook.xml");
        default:
            return false;
    }
}

bool isConvertibleLegacyOffice(const std::vector<uint8_t>& bytes) {
    if (looksLikeOleCompound(bytes) || looksLikeRtfDocument(bytes)) return true;
    return looksLikeZipContainer(bytes) &&
           (zipContainsEntry(bytes, "content.xml") || zipContainsEntry(bytes, "mimetype"));
}

// 用本机 Office（LibreOffice / GenOffice）把文档无窗口转换为 PDF，再复用 PDF 逐页渲染管线。
// 成功时同时保留前面直接解析出的 text/table 元数据；UI 优先展示 pdf 字段。
bool attachOfficePdfPreview(const std::wstring& wpath,
                            const FileMeta& meta,
                            int page,
                            nlohmann::json& result) {
    const uint64_t requestSeq =
        g_officePreviewRequestSeq.fetch_add(1, std::memory_order_acq_rel) + 1;
    const OfficePdfConversion conversion =
        convertOfficeToPdfCached(wpath, meta, requestSeq);
    if (!conversion.ok) return false;

    const ReadResult pdfBytes = readFileBytes(conversion.pdfPath, kMaxPdfBytes);
    if (!pdfBytes.ok || pdfBytes.truncated) return false;
    const PdfRenderOutcome outcome = renderPdfPage(pdfBytes.bytes, page, kPdfTargetWidth);
    if (!outcome.ok) return false;

    const std::filesystem::path cacheDir = previewCacheDir();
    const std::string hash = cacheHashKey(
        wpath, meta,
        "office-png-" + conversion.engine + "-p" + std::to_string(outcome.page) +
            "-w" + std::to_string(kPdfTargetWidth));
    const std::string cacheFileName = "office_" + hash + ".png";
    std::string imagePathUtf8;
    if (!writePreviewCacheFile(cacheDir, cacheFileName, outcome.png, imagePathUtf8)) {
        return false;
    }

    result["pdf"] = {
        {"pageCount", static_cast<int>(outcome.pageCount)},
        {"page", static_cast<int>(outcome.page)},
        {"width", static_cast<int>(outcome.width)},
        {"height", static_cast<int>(outcome.height)},
        {"imagePath", imagePathUtf8},
        {"rendered", true},
    };
    if (!result.contains("office") || !result["office"].is_object()) {
        result["office"] = nlohmann::json::object();
    }
    result["office"]["renderer"] = conversion.engine;
    result["office"]["rendered"] = true;
    result["error"] = "";
    result["success"] = true;
    return true;
}

// ─────────────────────────────────────────────────────────────────────────────
// Office 分发
// ─────────────────────────────────────────────────────────────────────────────

OfficeFlavor officeFlavorForExt(const std::string& ext) {
    if (isOneOf(ext, {"docx", "docm", "dotx", "dotm"})) return OfficeFlavor::Docx;
    if (isOneOf(ext, {"pptx", "pptm", "ppsx", "potx", "potm"})) return OfficeFlavor::Pptx;
    if (isOneOf(ext, {"xlsx", "xlsm", "xltx", "xltm"})) return OfficeFlavor::Xlsx;
    if (ext == "epub") return OfficeFlavor::Epub;
    if (ext == "rtf") return OfficeFlavor::Rtf;
    if (ext == "csv") return OfficeFlavor::Csv;
    if (ext == "tsv") return OfficeFlavor::Tsv;
    return OfficeFlavor::Legacy;
}

void applyXlsxPreview(const std::wstring& wpath,
                      nlohmann::json& result) {
    const SpreadsheetPreviewResult xlsx = OfficeAndPdfPreview::extractXlsxPreview(
        wpath, 64, kMaxTableRows + 1, kMaxTableCols);
    if (!xlsx.ok) {
        result["error"] = xlsx.encryptedOrUnsupported
            ? "encrypted or unsupported workbook"
            : "failed to parse workbook";
        return;
    }
    nlohmann::json names = nlohmann::json::array();
    for (const auto& sheet : xlsx.sheets) {
        names.push_back(WinUtils::sanitizeUtf8(sheet.name));
    }
    result["office"]["sheetNames"] = std::move(names);

    TableData table;
    if (!xlsx.sheets.empty()) {
        const auto& sheet = xlsx.sheets[0];
        table.sheetName = sheet.name;
        if (!sheet.rows.empty()) {
            table.headers = sheet.rows[0];
            for (size_t i = 1; i < sheet.rows.size(); ++i) {
                table.rows.push_back(sheet.rows[i]);
            }
            table.totalRows = static_cast<int>(table.rows.size());
        }
        table.truncated = sheet.truncatedRows || sheet.truncatedCols;
    }
    if (xlsx.truncatedSheets) table.truncated = true;
    normalizeTable(table, kMaxTableCols);
    result["table"] = tableToJson(table);
    result["success"] = true;
}

void applyOfficeTextResult(const OfficeTextResult& textResult,
                           nlohmann::json& result) {
    if (!textResult.ok) {
        result["error"] = textResult.error.empty()
            ? "failed to extract document text"
            : textResult.error;
        return;
    }
    result["text"] = WinUtils::sanitizeUtf8(textResult.text);
    result["office"]["paragraphCount"] = textResult.paragraphCount;
    result["office"]["slideCount"] = textResult.slideCount;
    result["success"] = true;
}

// ─────────────────────────────────────────────────────────────────────────────
// 主入口实现
// ─────────────────────────────────────────────────────────────────────────────
nlohmann::json getQiankunPreviewImpl(const std::string& pathUtf8, int page, int maxChars) {
    nlohmann::json result = {
        {"success", false},
        {"error", ""},
        {"kind", "unsupported"},
        {"title", ""},
        {"path", pathUtf8},
        {"mime", "application/octet-stream"},
        {"size", std::uint64_t{0}},
        {"text", ""},
        {"markdown", ""},
        {"toc", nlohmann::json::array()},
        {"image", nullptr},
        {"pdf", nullptr},
        {"archive", nullptr},
        {"media", nullptr},
        {"table", nullptr},
        {"office", nullptr},
    };

    if (pathUtf8.empty()) {
        result["error"] = "path is empty";
        return result;
    }

    const std::wstring wpath = WinUtils::utf8ToWstring(pathUtf8);
    if (wpath.empty()) {
        result["error"] = "invalid path encoding";
        return result;
    }

    const size_t charLimit = maxChars <= 0
        ? kDefaultMaxChars
        : (std::min)(static_cast<size_t>(maxChars), kHardMaxChars);

    const std::filesystem::path fsPath(wpath);
    std::wstring fileNameW = fsPath.filename().wstring();
    if (fileNameW.empty()) fileNameW = wpath;
    const std::string title = WinUtils::sanitizeUtf8(WinUtils::wstringToUtf8(fileNameW));
    result["title"] = title;

    const FileMeta meta = statFile(wpath);
    if (!meta.exists) {
        result["error"] = "file not found";
        return result;
    }
    if (meta.isDir) {
        result["error"] = "path is a directory";
        return result;
    }
    result["size"] = meta.size;

    std::wstring extW = WinUtils::toLower(fsPath.extension().wstring());
    std::string ext = WinUtils::wstringToUtf8(extW);
    if (!ext.empty() && ext[0] == '.') ext.erase(0, 1);
    const std::string lowerFileName = WinUtils::toLower(WinUtils::wstringToUtf8(fileNameW));
    const std::string mime = mimeForExtension(ext);
    result["mime"] = mime;

    Kind kind = classifyExtension(ext, lowerFileName);
    if (ext == "ts") {
        // .ts 既是 TypeScript 源码也是 MPEG-TS 视频：按同步字节 0x47 嗅探区分
        const ReadResult probe = readFileBytes(wpath, 376);
        const bool looksMpegTs = probe.ok && probe.bytes.size() >= 188 &&
                                 probe.bytes[0] == 0x47 && probe.bytes[188] == 0x47;
        kind = looksMpegTs ? Kind::Video : Kind::Text;
        if (kind == Kind::Text) {
            result["mime"] = "text/plain";
        }
    }
    if (kind == Kind::Unsupported) {
        // 未知扩展名：小文件尝试内容嗅探，避免把可读文本误判为不支持
        if (!isKnownBinaryUnsupportedExt(ext) && meta.size <= 4ull * 1024ull * 1024ull) {
            const size_t limit = static_cast<size_t>((std::min)(
                meta.size,
                (std::max)(static_cast<uint64_t>(64ull * 1024ull),
                           (std::min)(static_cast<uint64_t>(charLimit) * 4ull + 64ull,
                                      static_cast<uint64_t>(kMaxTextReadBytes)))));
            const ReadResult rr = readFileBytes(wpath, limit);
            if (rr.ok) {
                const DecodedText dt = decodeTextBuffer(
                    rr.bytes.data(), rr.bytes.size(), charLimit, meta.size > rr.bytes.size());
                if (dt.ok) {
                    result["success"] = true;
                    result["kind"] = "text";
                    result["mime"] = (mime == "application/octet-stream") ? "text/plain" : mime;
                    result["text"] = dt.text;
                    return result;
                }
            }
        }
        result["error"] = "unsupported file type";
        return result;
    }

    switch (kind) {
        case Kind::Text:
        case Kind::Markdown: {
            const size_t limit = static_cast<size_t>((std::min)(
                meta.size,
                (std::max)(static_cast<uint64_t>(64ull * 1024ull),
                           (std::min)(static_cast<uint64_t>(charLimit) * 4ull + 64ull,
                                      static_cast<uint64_t>(kMaxTextReadBytes)))));
            const ReadResult rr = readFileBytes(wpath, limit);
            if (!rr.ok) {
                result["error"] = "failed to read file";
                return result;
            }
            const DecodedText dt = decodeTextBuffer(
                rr.bytes.data(), rr.bytes.size(), charLimit, meta.size > rr.bytes.size());
            if (!dt.ok) {
                result["error"] = "binary or non-text file";
                return result;
            }
            result["success"] = true;
            result["kind"] = (kind == Kind::Markdown) ? "markdown" : "text";
            result["mime"] = (mime == "application/octet-stream")
                ? ((kind == Kind::Markdown) ? "text/markdown" : "text/plain")
                : mime;
            result["text"] = dt.text;
            result["markdown"] = (kind == Kind::Markdown) ? dt.text : std::string{};
            if (kind == Kind::Markdown) {
                result["toc"] = buildMarkdownToc(dt.text);
            }
            return result;
        }

        case Kind::Image: {
            result["kind"] = "image";
            const ImageProbe probe = probeImageWic(wpath);
            if (!probe.ok) {
                result["error"] = probe.error.empty() ? "failed to decode image" : probe.error;
                return result;
            }
            result["success"] = true;
            result["image"] = {
                {"width", static_cast<int>(probe.width)},
                {"height", static_cast<int>(probe.height)},
            };
            return result;
        }

        case Kind::Pdf: {
            result["kind"] = "pdf";
            result["pdf"] = {
                {"pageCount", 0},
                {"page", 0},
                {"width", 0},
                {"height", 0},
                {"imagePath", ""},
                {"rendered", false},
            };
            const ReadResult rr = readFileBytes(wpath, kMaxPdfBytes);
            if (!rr.ok) {
                result["error"] = "failed to read PDF";
                return result;
            }
            if (rr.truncated) {
                result["error"] = "PDF file is too large for preview";
                return result;
            }
            bool hasPdfHeader = false;
            const size_t scanLimit = (std::min)(rr.bytes.size(), static_cast<size_t>(1024));
            for (size_t i = 0; i + 5 <= scanLimit; ++i) {
                if (std::memcmp(rr.bytes.data() + i, "%PDF-", 5) == 0) {
                    hasPdfHeader = true;
                    break;
                }
            }
            if (!hasPdfHeader) {
                result["error"] = "not a valid PDF file";
                return result;
            }

            const PdfRenderOutcome outcome = renderPdfPage(rr.bytes, page, kPdfTargetWidth);
            result["pdf"]["pageCount"] = static_cast<int>(outcome.pageCount);
            result["pdf"]["page"] = static_cast<int>(outcome.page);
            if (!outcome.ok) {
                result["error"] = outcome.error.empty() ? "PDF render failed" : outcome.error;
                return result;
            }

            const std::filesystem::path cacheDir = previewCacheDir();
            const std::string hash = cacheHashKey(
                wpath, meta, "pdf-p" + std::to_string(outcome.page) + "-w" +
                std::to_string(kPdfTargetWidth));
            const std::string cacheFileName = "pdf_" + hash + ".png";
            std::string imagePathUtf8;
            if (!writePreviewCacheFile(cacheDir, cacheFileName, outcome.png, imagePathUtf8)) {
                result["error"] = "failed to write PDF preview cache";
                return result;
            }
            result["pdf"]["width"] = static_cast<int>(outcome.width);
            result["pdf"]["height"] = static_cast<int>(outcome.height);
            result["pdf"]["imagePath"] = imagePathUtf8;
            result["pdf"]["rendered"] = true;
            result["success"] = true;
            return result;
        }

        case Kind::Archive: {
            result["kind"] = "archive";
            const ArchivePreviewResult ar = ArchivePreview::inspectArchive(wpath, kMaxArchiveEntries);
            nlohmann::json entries = nlohmann::json::array();
            for (const auto& e : ar.entries) {
                entries.push_back({
                    {"path", WinUtils::sanitizeUtf8(e.path)},
                    {"isDirectory", e.isDirectory},
                    {"uncompressedSize", e.uncompressedSize},
                    {"compressedSize", e.compressedSize},
                    {"encrypted", e.encrypted},
                    {"modified", WinUtils::sanitizeUtf8(e.modified)},
                });
            }
            result["archive"] = {
                {"format", WinUtils::sanitizeUtf8(ar.format)},
                {"totalEntries", ar.totalEntries},
                {"totalFiles", ar.totalFiles},
                {"totalFolders", ar.totalFolders},
                {"totalUncompressedBytes", ar.totalUncompressedBytes},
                {"truncated", ar.truncated || ar.entries.size() < ar.totalEntries},
                {"entries", std::move(entries)},
            };
            if (!ar.ok) {
                result["error"] = "failed to inspect archive";
                return result;
            }
            result["success"] = true;
            return result;
        }

        case Kind::Audio:
        case Kind::Video: {
            const bool isVideo = (kind == Kind::Video);
            result["kind"] = isVideo ? "video" : "audio";
            const std::filesystem::path cacheDir = previewCacheDir();
            std::string cacheFileName;
            if (isVideo) {
                cacheFileName = "video_" + cacheHashKey(wpath, meta, "thumb-v1") + ".png";
            }
            const MediaProbe probe = probeMedia(wpath, isVideo, cacheDir, cacheFileName);
            nlohmann::json frames = nlohmann::json::array();
            if (probe.thumbOk && !probe.thumbPathUtf8.empty()) {
                frames.push_back(probe.thumbPathUtf8);
                std::lock_guard<std::mutex> lock(g_cacheMutex);
                prunePreviewCacheLocked(cacheDir);
            }
            const bool hasVideo = isVideo;
            const bool hasAudio = !isVideo || probe.hasAudio;
            result["media"] = {
                {"durationMs", probe.durationMs},
                {"width", static_cast<int>(probe.width)},
                {"height", static_cast<int>(probe.height)},
                {"videoCodec", WinUtils::sanitizeUtf8(probe.videoCodec)},
                {"audioCodec", WinUtils::sanitizeUtf8(probe.audioCodec)},
                {"bitrate", probe.bitrate},
                {"hasVideo", hasVideo},
                {"hasAudio", hasAudio},
                {"framePaths", std::move(frames)},
            };
            result["success"] = true;
            return result;
        }

        case Kind::Office: {
            result["kind"] = "office";
            result["office"] = {
                {"format", ext},
                {"paragraphCount", 0},
                {"slideCount", 0},
                {"sheetNames", nlohmann::json::array()},
            };

            OfficeFlavor flavor = officeFlavorForExt(ext);
            if (flavor == OfficeFlavor::Csv || flavor == OfficeFlavor::Tsv) {
                const ReadResult rr = readFileBytes(wpath, kMaxTextReadBytes);
                if (!rr.ok) {
                    result["error"] = "failed to read table file";
                    return result;
                }
                const DecodedText dt = decodeTextBuffer(
                    rr.bytes.data(), rr.bytes.size(),
                    (std::min)(static_cast<size_t>(kHardMaxChars * 4), static_cast<size_t>(8ull * 1024ull * 1024ull)),
                    rr.truncated);
                if (!dt.ok) {
                    result["error"] = "table file is not readable text";
                    return result;
                }
                const std::string sheetName = WinUtils::sanitizeUtf8(
                    WinUtils::wstringToUtf8(fsPath.stem().wstring()));
                TableData table = parseDelimitedText(
                    dt.text, flavor == OfficeFlavor::Csv ? ',' : '\t',
                    sheetName, kMaxTableRows, kMaxTableCols, kMaxTableCellChars);
                if (rr.truncated || dt.truncated) {
                    table.truncated = true;
                }
                result["table"] = tableToJson(table);
                result["success"] = true;
                return result;
            }

            const ReadResult rr = readFileBytes(wpath, kMaxOfficeBytes);
            if (!rr.ok) {
                result["error"] = "failed to read document";
                return result;
            }
            if (rr.truncated) {
                result["error"] = "document is too large for preview";
                return result;
            }

            if (flavor == OfficeFlavor::Xlsx) {
                applyXlsxPreview(wpath, result);
                // 表格直接解析已成功时保留可读的单元格视图；仅当解析失败时才回退到本机 Office 页面渲染。
                if (!result.value("success", false) &&
                    isConvertibleOoxml(rr.bytes, OfficeFlavor::Xlsx)) {
                    (void)attachOfficePdfPreview(wpath, meta, page, result);
                }
                return result;
            }

            if (flavor == OfficeFlavor::Legacy) {
                if (looksLikeZipContainer(rr.bytes)) {
                    MemoryZipReader zip;
                    if (zip.open(rr.bytes)) {
                        if (zip.hasEntry("word/document.xml")) {
                            flavor = OfficeFlavor::Docx;
                        } else if (zip.hasEntry("ppt/presentation.xml") ||
                                   zip.hasEntry("ppt/slides/slide1.xml")) {
                            flavor = OfficeFlavor::Pptx;
                        } else if (zip.hasEntry("xl/workbook.xml")) {
                            flavor = OfficeFlavor::Xlsx;
                        }
                    }
                }
                if (flavor == OfficeFlavor::Xlsx) {
                    applyXlsxPreview(wpath, result);
                    if (!result.value("success", false) &&
                        isConvertibleOoxml(rr.bytes, OfficeFlavor::Xlsx)) {
                        (void)attachOfficePdfPreview(wpath, meta, page, result);
                    }
                    return result;
                }
                if (flavor == OfficeFlavor::Legacy) {
                    if (isConvertibleLegacyOffice(rr.bytes) &&
                        attachOfficePdfPreview(wpath, meta, page, result)) {
                        return result;
                    }
                    const DocumentPreviewResult legacy =
                        OfficeAndPdfPreview::extractLegacyOfficePreview(wpath, charLimit);
                    if (!legacy.ok) {
                        result["error"] =
                            "failed to extract legacy Office text (IFilter unavailable, encrypted, or corrupt file)";
                        return result;
                    }
                    const std::string text = WinUtils::sanitizeUtf8(legacy.markdownText);
                    result["text"] = text;
                    result["office"]["paragraphCount"] =
                        static_cast<int>(countNonEmptyLines(text));
                    result["office"]["renderer"] = "IFilter";
                    result["success"] = true;
                    return result;
                }
            }

            if (flavor == OfficeFlavor::Docx) {
                applyOfficeTextResult(extractDocxFromBytes(rr.bytes, charLimit), result);
                if (isConvertibleOoxml(rr.bytes, OfficeFlavor::Docx)) {
                    (void)attachOfficePdfPreview(wpath, meta, page, result);
                }
                return result;
            }
            if (flavor == OfficeFlavor::Pptx) {
                applyOfficeTextResult(extractPptxFromBytes(rr.bytes, charLimit), result);
                if (isConvertibleOoxml(rr.bytes, OfficeFlavor::Pptx)) {
                    (void)attachOfficePdfPreview(wpath, meta, page, result);
                }
                return result;
            }
            if (flavor == OfficeFlavor::Epub) {
                applyOfficeTextResult(extractEpubFromBytes(rr.bytes, charLimit), result);
                return result;
            }
            if (flavor == OfficeFlavor::Rtf) {
                applyOfficeTextResult(extractRtfFromBytes(rr.bytes, charLimit), result);
                if (looksLikeRtfDocument(rr.bytes)) {
                    (void)attachOfficePdfPreview(wpath, meta, page, result);
                }
                return result;
            }
            result["error"] = "unsupported Office format";
            return result;
        }

        default:
            result["error"] = "unsupported file type";
            return result;
    }
}

}  // namespace

nlohmann::json getQiankunPreview(const std::string& pathUtf8, int page, int maxChars) {
    try {
        return getQiankunPreviewImpl(pathUtf8, page, maxChars);
    } catch (const std::exception& ex) {
        nlohmann::json result = {
            {"success", false},
            {"error", std::string("preview failed: ") + ex.what()},
            {"kind", "unsupported"},
            {"title", ""},
            {"path", pathUtf8},
            {"mime", "application/octet-stream"},
            {"size", std::uint64_t{0}},
            {"text", ""},
            {"markdown", ""},
            {"toc", nlohmann::json::array()},
            {"image", nullptr},
            {"pdf", nullptr},
            {"archive", nullptr},
            {"media", nullptr},
            {"table", nullptr},
            {"office", nullptr},
        };
        return result;
    } catch (...) {
        nlohmann::json result = {
            {"success", false},
            {"error", "preview failed"},
            {"kind", "unsupported"},
            {"title", ""},
            {"path", pathUtf8},
            {"mime", "application/octet-stream"},
            {"size", std::uint64_t{0}},
            {"text", ""},
            {"markdown", ""},
            {"toc", nlohmann::json::array()},
            {"image", nullptr},
            {"pdf", nullptr},
            {"archive", nullptr},
            {"media", nullptr},
            {"table", nullptr},
            {"office", nullptr},
        };
        return result;
    }
}

}  // namespace tools3000::core
