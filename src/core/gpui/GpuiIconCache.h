#pragma once

#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif

#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cwctype>
#include <filesystem>
#include <mutex>
#include <string>
#include <system_error>
#include <utility>
#include <vector>

#pragma comment(lib, "gdiplus.lib")
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "uuid.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")

namespace tools3000::core::gpui {

namespace icon_cache_detail {

inline constexpr int kIconSize = 48;
inline constexpr std::size_t kMaxCachedPngs = 512;
inline std::atomic<std::uint64_t> g_tempSequence{0};

inline std::wstring lowercaseInvariant(std::wstring value) {
    if (value.empty()) return value;
    const int length = static_cast<int>(value.size());
    const int required = LCMapStringEx(
        LOCALE_NAME_INVARIANT, LCMAP_LOWERCASE, value.c_str(), length, nullptr, 0,
        nullptr, nullptr, 0);
    if (required <= 0) return value;
    std::wstring lowered(static_cast<std::size_t>(required), L'\0');
    if (LCMapStringEx(
            LOCALE_NAME_INVARIANT, LCMAP_LOWERCASE, value.c_str(), length,
            lowered.data(), required, nullptr, nullptr, 0) != required) {
        return value;
    }
    return lowered;
}

inline bool isUnresolvableShellPath(const std::wstring& sourcePath) {
    std::wstring lowered = lowercaseInvariant(sourcePath);
    if (lowered.empty()) return true;
    if (lowered.rfind(L"shell:", 0) == 0) return true;
    if (lowered.rfind(L"http://", 0) == 0 || lowered.rfind(L"https://", 0) == 0) {
        return true;
    }
    return lowered.find(L"://") != std::wstring::npos;
}

inline constexpr wchar_t kAppsFolderPrefix[] = L"shell:AppsFolder\\";

inline bool appsFolderAppId(const std::wstring& sourcePath, std::wstring& appId) {
    const std::wstring prefix(kAppsFolderPrefix);
    if (sourcePath.size() <= prefix.size()) return false;
    if (lowercaseInvariant(sourcePath.substr(0, prefix.size())) !=
        lowercaseInvariant(prefix)) {
        return false;
    }
    appId = sourcePath.substr(prefix.size());
    while (!appId.empty() && (appId.back() == L' ' || appId.back() == L'\t')) {
        appId.pop_back();
    }
    return !appId.empty();
}

inline void hashInPlace(std::wstring& key) {
    std::uint64_t first = 1469598103934665603ULL;
    std::uint64_t second = 1099511628211ULL;
    for (const wchar_t raw : key) {
        const std::uint32_t ch = static_cast<std::uint32_t>(raw);
        for (int shift = 0; shift < 32; shift += 16) {
            const std::uint32_t unit = (ch >> shift) & 0xFFFFU;
            first ^= unit & 0xFFU;
            first *= 1099511628211ULL;
            first ^= (unit >> 8U) & 0xFFU;
            first *= 1099511628211ULL;
            second ^= unit & 0xFFU;
            second *= 1099511628211ULL;
            second ^= (unit >> 8U) & 0xFFU;
            second *= 1099511628211ULL;
        }
    }
    key.clear();
    constexpr wchar_t digits[] = L"0123456789abcdef";
    for (int nibble = 15; nibble >= 0; --nibble) {
        key.push_back(digits[(first >> (nibble * 4)) & 0xFU]);
    }
    key.push_back(L'-');
    for (int nibble = 15; nibble >= 0; --nibble) {
        key.push_back(digits[(second >> (nibble * 4)) & 0xFU]);
    }
}

inline std::wstring cacheStem(const std::wstring& sourcePath) {
    std::wstring key = lowercaseInvariant(sourcePath);
    key.push_back(L'|');
    key.append(std::to_wstring(kIconSize));
    key.push_back(L'|');
    if (!isUnresolvableShellPath(sourcePath)) {
        WIN32_FILE_ATTRIBUTE_DATA data{};
        if (GetFileAttributesExW(sourcePath.c_str(), GetFileExInfoStandard, &data)) {
            const std::uint64_t mtime =
                (static_cast<std::uint64_t>(data.ftLastWriteTime.dwHighDateTime) << 32U) |
                static_cast<std::uint64_t>(data.ftLastWriteTime.dwLowDateTime);
            key.append(std::to_wstring(mtime));
            key.push_back(L'|');
            key.append(std::to_wstring(
                (static_cast<std::uint64_t>(data.nFileSizeHigh) << 32U) |
                static_cast<std::uint64_t>(data.nFileSizeLow)));
        }
    }
    // Bump when icon extraction changes so stale placeholder PNGs are not
    // reused from an older cache.
    key.append(L"|v2");
    hashInPlace(key);
    return key;
}

inline std::wstring hexValue(std::uint64_t value) {
    constexpr wchar_t digits[] = L"0123456789abcdef";
    std::wstring result(16, L'0');
    for (int index = 15; index >= 0; --index) {
        result[static_cast<std::size_t>(index)] = digits[value & 0xFU];
        value >>= 4U;
    }
    return result;
}

inline HICON shellIconForPath(const std::wstring& sourcePath) {
    if (isUnresolvableShellPath(sourcePath)) return nullptr;
    SHFILEINFOW info{};
    if (SHGetFileInfoW(
            sourcePath.c_str(), 0, &info, sizeof(info),
            SHGFI_ICON | SHGFI_LARGEICON) != 0) {
        return info.hIcon;
    }
    return nullptr;
}

inline HBITMAP shellImageForPath(const std::wstring& sourcePath) {
    if (isUnresolvableShellPath(sourcePath)) return nullptr;
    HRESULT initialization = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    const bool shouldUninitialize = SUCCEEDED(initialization);
    HBITMAP bitmap = nullptr;
    IShellItemImageFactory* factory = nullptr;
    IShellItem* item = nullptr;
    if (SUCCEEDED(SHCreateItemFromParsingName(
            sourcePath.c_str(), nullptr, IID_PPV_ARGS(&item))) &&
        SUCCEEDED(item->QueryInterface(IID_PPV_ARGS(&factory)))) {
        const SIZE size{kIconSize, kIconSize};
        factory->GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK, &bitmap);
    }
    if (item) item->Release();
    if (factory) factory->Release();
    if (shouldUninitialize) CoUninitialize();
    return bitmap;
}

inline HBITMAP appsFolderImageForPath(const std::wstring& sourcePath) {
    std::wstring appId;
    if (!appsFolderAppId(sourcePath, appId)) return nullptr;

    static constexpr GUID kFolderIdAppsFolder = {
        0x1e87508d, 0x89c2, 0x42f0, {0x8a, 0x7e, 0x64, 0x5a, 0x0f, 0x50, 0xca, 0x58}
    };
    static constexpr GUID kBhidEnumItems = {
        0x94f60519, 0x2850, 0x4924, {0xaa, 0x5a, 0xd1, 0x5e, 0x84, 0x86, 0x80, 0x39}
    };
    const HRESULT initialization = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    const bool shouldUninitialize = SUCCEEDED(initialization);
    HBITMAP bitmap = nullptr;
    IShellItem* appsFolder = nullptr;
    IEnumShellItems* enumItems = nullptr;
    if (SUCCEEDED(SHGetKnownFolderItem(
            kFolderIdAppsFolder,
            KF_FLAG_DONT_VERIFY,
            nullptr,
            IID_PPV_ARGS(&appsFolder))) &&
        appsFolder &&
        SUCCEEDED(appsFolder->BindToHandler(
            nullptr,
            kBhidEnumItems,
            IID_PPV_ARGS(&enumItems))) &&
        enumItems) {
        const std::wstring wanted = lowercaseInvariant(appId);
        IShellItem* item = nullptr;
        ULONG fetched = 0;
        while (enumItems->Next(1, &item, &fetched) == S_OK && item != nullptr) {
            PWSTR parsing = nullptr;
            bool matched = false;
            if (SUCCEEDED(item->GetDisplayName(
                    SIGDN_DESKTOPABSOLUTEPARSING, &parsing)) &&
                parsing) {
                const std::wstring candidate = lowercaseInvariant(parsing);
                CoTaskMemFree(parsing);
                matched = candidate == wanted ||
                    (candidate.size() > wanted.size() &&
                     candidate[candidate.size() - wanted.size() - 1] == L'\\' &&
                     candidate.compare(
                         candidate.size() - wanted.size(),
                         wanted.size(),
                         wanted) == 0);
            }
            if (matched) {
                IShellItemImageFactory* factory = nullptr;
                if (SUCCEEDED(item->QueryInterface(IID_PPV_ARGS(&factory))) &&
                    factory) {
                    const SIZE size{kIconSize, kIconSize};
                    factory->GetImage(
                        size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK, &bitmap);
                    factory->Release();
                }
                item->Release();
                break;
            }
            item->Release();
            item = nullptr;
        }
    }
    if (enumItems) enumItems->Release();
    if (appsFolder) appsFolder->Release();
    if (shouldUninitialize) CoUninitialize();
    return bitmap;
}

inline bool ensureGdiplusStarted(std::uintptr_t& token, Gdiplus::GdiplusStartupInput& input) {
    static std::once_flag once;
    static bool started = false;
    static Gdiplus::GdiplusStartupOutput output{};
    std::call_once(once, [&] {
        input.SuppressBackgroundThread = TRUE;
        started = Gdiplus::GdiplusStartup(&token, &input, &output) == Gdiplus::Ok;
    });
    return started;
}

inline int pngEncoderClsid(CLSID& clsid) {
    UINT count = 0;
    UINT byteCount = 0;
    if (Gdiplus::GetImageEncodersSize(&count, &byteCount) != Gdiplus::Ok || byteCount == 0) {
        return -1;
    }
    std::vector<BYTE> bytes(byteCount);
    auto* encoders = reinterpret_cast<Gdiplus::ImageCodecInfo*>(bytes.data());
    if (Gdiplus::GetImageEncoders(count, byteCount, encoders) != Gdiplus::Ok) return -1;
    for (UINT index = 0; index < count; ++index) {
        if (encoders[index].FormatID == Gdiplus::ImageFormatPNG) {
            clsid = encoders[index].Clsid;
            return 0;
        }
    }
    return -1;
}

inline bool savePngToStream(Gdiplus::Bitmap& bitmap, IStream** stream) {
    CLSID encoder{};
    if (pngEncoderClsid(encoder) != 0) return false;
    if (CreateStreamOnHGlobal(nullptr, TRUE, stream) != S_OK || !*stream) return false;
    return bitmap.Save(*stream, &encoder, nullptr) == Gdiplus::Ok;
}

inline bool renderPng(HICON icon, HBITMAP shellBitmap, const std::filesystem::path& destination) {
    if (!icon && !shellBitmap) return false;
    std::uintptr_t token = 0;
    Gdiplus::GdiplusStartupInput input{};
    if (!ensureGdiplusStarted(token, input)) return false;

    Gdiplus::Bitmap* source = nullptr;
    if (icon) {
        source = Gdiplus::Bitmap::FromHICON(icon);
    } else {
        source = Gdiplus::Bitmap::FromHBITMAP(shellBitmap, nullptr);
    }
    if (!source || source->GetLastStatus() != Gdiplus::Ok) {
        delete source;
        return false;
    }

    Gdiplus::Bitmap target(kIconSize, kIconSize, PixelFormat32bppARGB);
    Gdiplus::Graphics graphics(&target);
    graphics.SetCompositingMode(Gdiplus::CompositingModeSourceOver);
    graphics.SetCompositingQuality(Gdiplus::CompositingQualityHighQuality);
    graphics.SetInterpolationMode(Gdiplus::InterpolationModeHighQualityBicubic);
    graphics.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHighQuality);
    graphics.Clear(Gdiplus::Color(0, 0, 0, 0));
    graphics.DrawImage(
        source, 0, 0, kIconSize, kIconSize);
    const bool drawn = graphics.GetLastStatus() == Gdiplus::Ok &&
        target.GetLastStatus() == Gdiplus::Ok;
    delete source;
    if (!drawn) return false;

    IStream* stream = nullptr;
    if (!savePngToStream(target, &stream)) {
        if (stream) stream->Release();
        return false;
    }
    HGLOBAL global = nullptr;
    if (GetHGlobalFromStream(stream, &global) != S_OK || !global) {
        stream->Release();
        return false;
    }
    const auto* bytes = static_cast<const BYTE*>(GlobalLock(global));
    const SIZE_T byteCount = GlobalSize(global);
    if (!bytes || byteCount == 0) {
        if (bytes) GlobalUnlock(global);
        stream->Release();
        return false;
    }

    const auto sequence = g_tempSequence.fetch_add(1, std::memory_order_relaxed);
    std::wstring tempName = destination.wstring();
    tempName.push_back(L'.');
    tempName.append(std::to_wstring(GetCurrentProcessId()));
    tempName.push_back(L'.');
    tempName.append(std::to_wstring(GetTickCount64()));
    tempName.push_back(L'.');
    tempName.append(hexValue(sequence));
    tempName.append(L".tmp");

    HANDLE file = CreateFileW(
        tempName.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS,
        FILE_ATTRIBUTE_TEMPORARY, nullptr);
    bool written = false;
    if (file != INVALID_HANDLE_VALUE) {
        SIZE_T offset = 0;
        bool writeOk = true;
        while (offset < byteCount) {
            const DWORD chunk = static_cast<DWORD>(
                std::min<std::size_t>(byteCount - offset, MAXDWORD));
            DWORD writtenBytes = 0;
            if (!WriteFile(
                    file, bytes + offset, chunk, &writtenBytes, nullptr) ||
                writtenBytes == 0) {
                writeOk = false;
                break;
            }
            offset += writtenBytes;
        }
        written = writeOk && FlushFileBuffers(file);
        CloseHandle(file);
    }
    GlobalUnlock(global);
    stream->Release();

    if (written && MoveFileExW(
            tempName.c_str(), destination.c_str(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        return true;
    }
    DeleteFileW(tempName.c_str());
    return false;
}

inline void pruneCache(
    const std::filesystem::path& cacheDir,
    const std::filesystem::path& protectedPng) {
    std::error_code error;
    std::vector<std::pair<std::filesystem::path, std::filesystem::file_time_type>> files;
    for (std::filesystem::directory_iterator it(
             cacheDir, std::filesystem::directory_options::skip_permission_denied, error),
         end;
         !error && it != end;
         it.increment(error)) {
        std::error_code entryError;
        if (!it->is_regular_file(entryError)) continue;
        if (_wcsicmp(it->path().extension().c_str(), L".png") != 0) continue;
        const auto modified = it->last_write_time(entryError);
        if (!entryError) files.emplace_back(it->path(), modified);
    }
    if (error || files.size() <= kMaxCachedPngs) return;
    std::sort(files.begin(), files.end(), [](const auto& left, const auto& right) {
        return left.second < right.second;
    });
    const std::size_t removeCount = files.size() - kMaxCachedPngs;
    std::size_t removed = 0;
    for (const auto& file : files) {
        if (removed >= removeCount) break;
        if (file.first == protectedPng) continue;
        std::error_code ignored;
        if (std::filesystem::remove(file.first, ignored)) ++removed;
    }
}

}  // namespace icon_cache_detail

inline std::wstring ensureIconPng(
    const std::wstring& sourcePath,
    const std::filesystem::path& cacheDir) {
    static std::mutex mutex;
    try {
        std::lock_guard lock(mutex);
        std::error_code error;
        auto absoluteCacheDir = std::filesystem::absolute(cacheDir, error);
        if (error || absoluteCacheDir.empty()) return {};
        absoluteCacheDir = absoluteCacheDir.lexically_normal();
        std::filesystem::create_directories(absoluteCacheDir, error);
        if (error) return {};

        const std::wstring key = icon_cache_detail::cacheStem(sourcePath);
        const auto destination = absoluteCacheDir / (key + L".png");
        error.clear();
        const auto cachedSize = std::filesystem::file_size(destination, error);
        if (!error && cachedSize > 0) {
            icon_cache_detail::pruneCache(absoluteCacheDir, destination);
            return destination.wstring();
        }

        HICON icon = nullptr;
        HBITMAP bitmap = nullptr;
        std::wstring appsFolderId;
        const bool isAppsFolder =
            icon_cache_detail::appsFolderAppId(sourcePath, appsFolderId);
        if (!isAppsFolder && icon_cache_detail::isUnresolvableShellPath(sourcePath)) {
            // Let the Rust layer choose a typed glyph placeholder (globe,
            // document, app) instead of baking the generic Windows app icon.
            return {};
        }
        if (isAppsFolder) {
            bitmap = icon_cache_detail::appsFolderImageForPath(sourcePath);
        } else {
            icon = icon_cache_detail::shellIconForPath(sourcePath);
            if (!icon) bitmap = icon_cache_detail::shellImageForPath(sourcePath);
        }
        const bool rendered = icon_cache_detail::renderPng(icon, bitmap, destination);
        if (icon) DestroyIcon(icon);
        if (bitmap) DeleteObject(bitmap);
        if (!rendered) return {};

        icon_cache_detail::pruneCache(absoluteCacheDir, destination);
        error.clear();
        if (std::filesystem::file_size(destination, error) > 0 && !error) {
            return destination.wstring();
        }
    } catch (...) {
    }
    return {};
}

}  // namespace tools3000::core::gpui
