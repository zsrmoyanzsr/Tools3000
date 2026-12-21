// ClipboardWindow.cpp — 原生 Win32 剪贴板历史面板。不创建 WebView2。
// 自绘深色搜索框，不用系统白色 EDIT。列表按类型显示可读预览和图片缩略图。

#include "ui/ClipboardWindow.h"
#include "ui/UiGlass.h"
#include "ui/UiTextDraw.h"
#include "clipboard/ClipboardManager.h"
#include "core/events/MainThreadDispatcher.h"
#include "core/logger/Logger.h"
#include "core/stats/FeatureUsage.h"
#include "core/utils/DpiUtils.h"
#include "core/utils/ThemeUtils.h"
#include "core/utils/WinUtils.h"

#include "../resource.h"

#include <windowsx.h>
#include <dwmapi.h>
#include <imm.h>
#include <shellapi.h>
#include <wincodec.h>
#include <nlohmann/json.hpp>

#include <algorithm>
#include <cmath>
#include <ctime>
#include <string>
#include <vector>

#pragma comment(lib, "dwmapi.lib")
#pragma comment(lib, "imm32.lib")
#pragma comment(lib, "windowscodecs.lib")

namespace tools3000::ui {
namespace {

constexpr const wchar_t* kClipboardWindowClass = L"Tools3000_ClipboardWindow";
constexpr COLORREF kSelected = UiGlassTokens::Selected;
constexpr COLORREF kHover = UiGlassTokens::Hover;
constexpr COLORREF kText = UiGlassTokens::Text;
constexpr COLORREF kMuted = UiGlassTokens::Muted;

int scale(int value, int dpi) {
    return MulDiv(value, dpi, 96);
}

std::string queryMonitorDeviceName(HMONITOR mon) {
    if (!mon) return {};
    MONITORINFOEXW mi{};
    mi.cbSize = sizeof(mi);
    if (!GetMonitorInfoW(mon, &mi)) return {};
    return tools3000::core::WinUtils::wstringToUtf8(mi.szDevice);
}

std::vector<ClipboardWindow::MonitorLayoutTarget> enumerateClipboardMonitors() {
    std::vector<ClipboardWindow::MonitorLayoutTarget> out;
    struct EnumCtx {
        std::vector<ClipboardWindow::MonitorLayoutTarget>* list;
    } ctx{&out};

    EnumDisplayMonitors(
        nullptr, nullptr,
        [](HMONITOR hMon, HDC, LPRECT, LPARAM lp) -> BOOL {
            auto* c = reinterpret_cast<EnumCtx*>(lp);
            MONITORINFOEXW mi{};
            mi.cbSize = sizeof(mi);
            if (!GetMonitorInfoW(hMon, &mi)) return TRUE;
            ClipboardWindow::MonitorLayoutTarget item;
            item.deviceName = tools3000::core::WinUtils::wstringToUtf8(mi.szDevice);
            item.workArea = mi.rcWork;
            item.dpi = tools3000::core::dpi::effectiveDpiForMonitor(hMon);
            item.isPrimary = (mi.dwFlags & MONITORINFOF_PRIMARY) != 0;
            c->list->push_back(std::move(item));
            return TRUE;
        },
        reinterpret_cast<LPARAM>(&ctx));
    return out;
}

std::wstring flattenPreview(std::wstring text) {
    for (wchar_t& ch : text) {
        if (ch == L'\r' || ch == L'\n' || ch == L'\t') ch = L' ';
    }
    while (!text.empty() && text.front() == L' ') text.erase(text.begin());
    while (!text.empty() && text.back() == L' ') text.pop_back();
    return text;
}

std::wstring stripAnsi(const std::wstring& input) {
    std::wstring out;
    out.reserve(input.size());
    for (size_t i = 0; i < input.size(); ++i) {
        const wchar_t ch = input[i];
        if (ch == 0x1B) {
            if (i + 1 < input.size() && input[i + 1] == L'[') {
                i += 2;
                while (i < input.size()) {
                    const wchar_t c = input[i];
                    if ((c >= L'A' && c <= L'Z') || (c >= L'a' && c <= L'z')) break;
                    ++i;
                }
                continue;
            }
            if (i + 1 < input.size() && input[i + 1] == L']') {
                i += 2;
                while (i < input.size() && input[i] != 0x07) {
                    if (input[i] == 0x1B && i + 1 < input.size() && input[i + 1] == L'\\') {
                        ++i;
                        break;
                    }
                    ++i;
                }
                continue;
            }
            if (i + 1 < input.size()) ++i;
            continue;
        }
        if (ch < 32 && ch != L'\t' && ch != L'\n' && ch != L'\r') continue;
        out.push_back(ch);
    }
    return out;
}

bool looksLikeControlDump(const std::wstring& text) {
    if (text.size() < 16) return false;
    int semi = 0;
    int useful = 0;
    int hexish = 0;
    for (wchar_t ch : text) {
        if (ch == L';') ++semi;
        if (ch >= 0x4E00 && ch <= 0x9FFF) return false;
        if ((ch >= L'A' && ch <= L'Z') || (ch >= L'a' && ch <= L'z')) {
            if ((ch >= L'A' && ch <= L'F') || (ch >= L'a' && ch <= L'f') ||
                ch == L'P' || ch == L'u' || ch == L's' || ch == L'h' || ch == L'l' ||
                ch == L'o' || ch == L'v' || ch == L'S') {
                ++hexish;
            } else {
                ++useful;
            }
        } else if (ch >= L'0' && ch <= L'9') {
            ++hexish;
        } else if (ch == L' ' || ch == L':' || ch == L',' || ch == L'.' || ch == L';') {
            continue;
        } else {
            ++useful;
        }
    }
    if (useful >= 8) return false;
    return semi >= 4 && hexish >= 12;
}

std::wstring firstFileName(const std::wstring& text) {
    std::wstring line = text;
    const auto nl = line.find_first_of(L"\r\n");
    if (nl != std::wstring::npos) line.resize(nl);
    while (!line.empty() && (line.back() == L'\\' || line.back() == L'/')) line.pop_back();
    const auto slash = line.find_last_of(L"\\/");
    if (slash != std::wstring::npos) line.erase(0, slash + 1);
    return line;
}

int countFileLines(const std::wstring& text) {
    if (text.empty()) return 0;
    int n = 1;
    for (wchar_t ch : text) {
        if (ch == L'\n') ++n;
    }
    if (!text.empty() && text.back() == L'\n') --n;
    return (std::max)(1, n);
}

std::wstring formatRelativeTime(uint64_t createdMs, bool zh) {
    if (createdMs == 0) return {};
    const uint64_t nowMs = static_cast<uint64_t>(time(nullptr)) * 1000ull;
    const uint64_t delta = nowMs > createdMs ? nowMs - createdMs : 0;
    if (delta < 60ull * 1000ull) return zh ? L"刚刚" : L"Just now";
    if (delta < 60ull * 60ull * 1000ull) {
        const int mins = static_cast<int>(delta / 60000ull);
        return zh ? (std::to_wstring(mins) + L" 分钟前") : (std::to_wstring(mins) + L" min ago");
    }
    const time_t created = static_cast<time_t>(createdMs / 1000ull);
    const time_t now = time(nullptr);
    std::tm localCreated{};
    std::tm localNow{};
    localtime_s(&localCreated, &created);
    localtime_s(&localNow, &now);
    wchar_t buf[32]{};
    if (localCreated.tm_year == localNow.tm_year && localCreated.tm_yday == localNow.tm_yday) {
        swprintf_s(buf, L"%02d:%02d", localCreated.tm_hour, localCreated.tm_min);
        return buf;
    }
    if (localCreated.tm_year == localNow.tm_year && localNow.tm_yday - localCreated.tm_yday == 1) {
        swprintf_s(buf, zh ? L"昨天 %02d:%02d" : L"Yesterday %02d:%02d",
                   localCreated.tm_hour, localCreated.tm_min);
        return buf;
    }
    swprintf_s(buf, L"%02d-%02d %02d:%02d", localCreated.tm_mon + 1, localCreated.tm_mday,
               localCreated.tm_hour, localCreated.tm_min);
    return buf;
}

std::wstring dayGroupLabel(uint64_t createdMs, bool pinned, bool zh) {
    if (pinned) return zh ? L"已钉住" : L"Pinned";
    if (createdMs == 0) return zh ? L"更早" : L"Earlier";
    const time_t created = static_cast<time_t>(createdMs / 1000ull);
    const time_t now = time(nullptr);
    std::tm localCreated{};
    std::tm localNow{};
    localtime_s(&localCreated, &created);
    localtime_s(&localNow, &now);
    if (localCreated.tm_year == localNow.tm_year && localCreated.tm_yday == localNow.tm_yday) {
        return zh ? L"今天" : L"Today";
    }
    if (localCreated.tm_year == localNow.tm_year && localNow.tm_yday - localCreated.tm_yday == 1) {
        return zh ? L"昨天" : L"Yesterday";
    }
    return zh ? L"更早" : L"Earlier";
}

const char* kindFilterName(int filter) {
    switch (filter) {
        case 1: return "text";
        case 2: return "image";
        case 3: return "files";
        case 4: return "color";
        default: return "all";
    }
}

IWICImagingFactory* wicFactory() {
    static IWICImagingFactory* factory = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        HRESULT hr = CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                      IID_PPV_ARGS(&factory));
        if (FAILED(hr)) factory = nullptr;
    }
    return factory;
}

HBITMAP decodeThumb(const std::wstring& path, int maxEdge) {
    IWICImagingFactory* factory = wicFactory();
    if (!factory || path.empty() || maxEdge <= 0) return nullptr;
    IWICBitmapDecoder* decoder = nullptr;
    if (FAILED(factory->CreateDecoderFromFilename(path.c_str(), nullptr, GENERIC_READ,
                                                  WICDecodeMetadataCacheOnLoad, &decoder)) || !decoder) {
        return nullptr;
    }
    IWICBitmapFrameDecode* frame = nullptr;
    HRESULT hr = decoder->GetFrame(0, &frame);
    decoder->Release();
    if (FAILED(hr) || !frame) return nullptr;

    UINT srcW = 0, srcH = 0;
    frame->GetSize(&srcW, &srcH);
    if (srcW == 0 || srcH == 0) {
        frame->Release();
        return nullptr;
    }
    UINT dstW = srcW;
    UINT dstH = srcH;
    if (static_cast<int>(srcW) > maxEdge || static_cast<int>(srcH) > maxEdge) {
        if (srcW >= srcH) {
            dstW = static_cast<UINT>(maxEdge);
            dstH = (std::max)(1u, srcH * dstW / srcW);
        } else {
            dstH = static_cast<UINT>(maxEdge);
            dstW = (std::max)(1u, srcW * dstH / srcH);
        }
    }

    IWICBitmapScaler* scaler = nullptr;
    hr = factory->CreateBitmapScaler(&scaler);
    IWICBitmapSource* source = frame;
    if (SUCCEEDED(hr) && scaler) {
        if (SUCCEEDED(scaler->Initialize(frame, dstW, dstH, WICBitmapInterpolationModeFant))) {
            source = scaler;
        }
    }

    IWICFormatConverter* converter = nullptr;
    hr = factory->CreateFormatConverter(&converter);
    HBITMAP bmp = nullptr;
    if (SUCCEEDED(hr) && converter &&
        SUCCEEDED(converter->Initialize(source, GUID_WICPixelFormat32bppBGR,
                                        WICBitmapDitherTypeNone, nullptr, 0.0,
                                        WICBitmapPaletteTypeCustom))) {
        BITMAPINFO info{};
        info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth = static_cast<LONG>(dstW);
        info.bmiHeader.biHeight = -static_cast<LONG>(dstH);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        void* bits = nullptr;
        bmp = CreateDIBSection(nullptr, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
        if (bmp && bits) {
            const UINT stride = dstW * 4;
            if (FAILED(converter->CopyPixels(nullptr, stride, stride * dstH, static_cast<BYTE*>(bits)))) {
                DeleteObject(bmp);
                bmp = nullptr;
            }
        }
    }
    if (converter) converter->Release();
    if (scaler) scaler->Release();
    frame->Release();
    return bmp;
}

class ClipText {
public:
    void draw(HDC dc, const RECT& bounds, const wchar_t* text, int px, COLORREF color,
              bool alignRight, bool trim, bool alignCenter = false,
              DWRITE_FONT_WEIGHT weight = DWRITE_FONT_WEIGHT_NORMAL) {
        uiText().draw(dc, bounds, text, px, color, alignRight, trim, alignCenter, weight);
    }

    void drawWrapped(HDC dc, const RECT& bounds, const wchar_t* text, int px, COLORREF color) {
        uiText().drawWrapped(dc, bounds, text, px, color);
    }

private:
    HFONT ensure(int px) {
        for (auto& entry : m_fonts) {
            if (entry.px == px) return entry.font;
        }
        HFONT font = CreateFontW(-px, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                                 OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                                 DEFAULT_PITCH, L"HarmonyOS Sans SC");
        if (font) {
            HDC dc = GetDC(nullptr);
            HGDIOBJ old = SelectObject(dc, font);
            wchar_t face[LF_FACESIZE]{};
            GetTextFaceW(dc, LF_FACESIZE, face);
            SelectObject(dc, old);
            ReleaseDC(nullptr, dc);
            if (_wcsicmp(face, L"HarmonyOS Sans SC") != 0) {
                DeleteObject(font);
                font = CreateFontW(-px, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                                   OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                                   DEFAULT_PITCH, L"Microsoft YaHei UI");
            }
        }
        if (!font) return nullptr;
        m_fonts.push_back({px, font});
        return font;
    }

    struct Face {
        int px = 0;
        HFONT font = nullptr;
    };
    std::vector<Face> m_fonts;
};

ClipText& clipText() {
    static ClipText text;
    return text;
}

void drawBitmapCover(HDC dc, HBITMAP bmp, const RECT& dest) {
    if (!bmp) return;
    BITMAP bm{};
    if (!GetObjectW(bmp, sizeof(bm), &bm) || bm.bmWidth <= 0 || bm.bmHeight <= 0) return;
    const int dw = dest.right - dest.left;
    const int dh = dest.bottom - dest.top;
    if (dw <= 0 || dh <= 0) return;
    int sw = bm.bmWidth;
    int sh = bm.bmHeight;
    if (sw * dh > sh * dw) {
        sw = (std::max)(1, sh * dw / dh);
    } else {
        sh = (std::max)(1, sw * dh / dw);
    }
    const int sx = (bm.bmWidth - sw) / 2;
    const int sy = (bm.bmHeight - sh) / 2;
    HDC mem = CreateCompatibleDC(dc);
    HGDIOBJ old = SelectObject(mem, bmp);
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, nullptr);
    const int saved = SaveDC(dc);
    IntersectClipRect(dc, dest.left, dest.top, dest.right, dest.bottom);
    StretchBlt(dc, dest.left, dest.top, dw, dh, mem, sx, sy, sw, sh, SRCCOPY);
    RestoreDC(dc, saved);
    SelectObject(mem, old);
    DeleteDC(mem);
}

void drawBitmapFit(HDC dc, HBITMAP bmp, const RECT& dest) {
    if (!bmp) return;
    BITMAP bm{};
    if (!GetObjectW(bmp, sizeof(bm), &bm) || bm.bmWidth <= 0 || bm.bmHeight <= 0) return;
    const int dw = dest.right - dest.left;
    const int dh = dest.bottom - dest.top;
    if (dw <= 0 || dh <= 0) return;
    int tw = dw;
    int th = bm.bmHeight * dw / bm.bmWidth;
    if (th > dh) {
        th = dh;
        tw = bm.bmWidth * dh / bm.bmHeight;
    }
    const int x = dest.left + (dw - tw) / 2;
    const int y = dest.top + (dh - th) / 2;
    HDC mem = CreateCompatibleDC(dc);
    HGDIOBJ old = SelectObject(mem, bmp);
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, nullptr);
    StretchBlt(dc, x, y, tw, th, mem, 0, 0, bm.bmWidth, bm.bmHeight, SRCCOPY);
    SelectObject(mem, old);
    DeleteDC(mem);
}

COLORREF parseHexColor(const std::string& hex) {
    std::string h = hex;
    if (!h.empty() && h.front() == '#') h.erase(h.begin());
    if (h.size() < 6) return RGB(80, 80, 80);
    auto nibble = [](char c) -> int {
        if (c >= '0' && c <= '9') return c - '0';
        if (c >= 'a' && c <= 'f') return c - 'a' + 10;
        if (c >= 'A' && c <= 'F') return c - 'A' + 10;
        return 0;
    };
    const int r = nibble(h[0]) * 16 + nibble(h[1]);
    const int g = nibble(h[2]) * 16 + nibble(h[3]);
    const int b = nibble(h[4]) * 16 + nibble(h[5]);
    return RGB(r, g, b);
}

}  // namespace

ClipboardWindow& ClipboardWindow::instance() {
    static ClipboardWindow inst;
    return inst;
}

ClipboardWindow::~ClipboardWindow() {
    destroy();
}

bool ClipboardWindow::isVisible() const noexcept {
    return m_visible.load(std::memory_order_acquire) && m_hwnd && IsWindowVisible(m_hwnd);
}

HWND ClipboardWindow::resolveValidTargetForegroundHwnd(HWND candidate, HWND selfHwnd) noexcept {
    return tools3000::clipboard::ClipboardManager::normalizeValidTargetHwnd(candidate, selfHwnd);
}

HWND ClipboardWindow::resolvePasteTargetHwnd() const noexcept {
    const HWND liveFg = GetForegroundWindow();
    if (liveFg && (!m_hwnd || (liveFg != m_hwnd && !IsChild(m_hwnd, liveFg)))) {
        if (HWND validLive = resolveValidTargetForegroundHwnd(liveFg, m_hwnd)) {
            return validLive;
        }
    }
    if (m_previousForegroundHwnd && IsWindow(m_previousForegroundHwnd)) {
        if (HWND validPrev = resolveValidTargetForegroundHwnd(m_previousForegroundHwnd, m_hwnd)) {
            return validPrev;
        }
    }
    return nullptr;
}

bool ClipboardWindow::isForegroundActive() const noexcept {
    if (!m_hwnd || !IsWindow(m_hwnd) || !IsWindowVisible(m_hwnd) || IsIconic(m_hwnd)) {
        return false;
    }
    return tools3000::clipboard::ClipboardManager::isTargetForegroundActive(m_hwnd);
}

void ClipboardWindow::installForegroundTracker() {
    if (m_fgEventHook != nullptr) return;
    m_fgEventHook = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr,
        &ClipboardWindow::foregroundWinEventProc, 0, 0, WINEVENT_OUTOFCONTEXT);
}

void ClipboardWindow::uninstallForegroundTracker() {
    if (m_fgEventHook != nullptr) {
        UnhookWinEvent(m_fgEventHook);
        m_fgEventHook = nullptr;
    }
}

void CALLBACK ClipboardWindow::foregroundWinEventProc(
    HWINEVENTHOOK, DWORD event, HWND hwnd, LONG idObject, LONG, DWORD, DWORD) {
    if (event != EVENT_SYSTEM_FOREGROUND || !hwnd || idObject != OBJID_WINDOW) return;
    auto& self = ClipboardWindow::instance();
    if (!self.m_visible.load(std::memory_order_acquire)) return;
    const HWND validRoot = resolveValidTargetForegroundHwnd(hwnd, self.m_hwnd);
    if (validRoot) self.m_previousForegroundHwnd = validRoot;
}

void ClipboardWindow::toggle(HINSTANCE hInstance) {
    const bool focusPreservingNow = !m_focusActivated.load(std::memory_order_acquire);
    if (shouldHideOnToggle(isVisible(), m_pendingReveal, isForegroundActive(), focusPreservingNow)) {
        hide();
    } else {
        show(hInstance);
    }
}

void ClipboardWindow::show(HINSTANCE hInstance) {
    tools3000::core::FeatureUsage::note("clipboard.open");
    if (!hInstance) hInstance = GetModuleHandleW(nullptr);

    tools3000::clipboard::ClipboardManager::instance().syncSystemClipboardIfNeeded();

    const HWND fgBeforeShow = GetForegroundWindow();
    if (fgBeforeShow && (!m_hwnd || (fgBeforeShow != m_hwnd && !IsChild(m_hwnd, fgBeforeShow)))) {
        m_previousForegroundHwnd = resolveValidTargetForegroundHwnd(fgBeforeShow, m_hwnd);
    }

    if (!m_hwnd || !IsWindow(m_hwnd)) {
        if (!createWindow(hInstance)) return;
    } else if (m_hwnd) {
        KillTimer(m_hwnd, IDT_IDLE_DESTROY);
        KillTimer(m_hwnd, IDT_DEFERRED_SUSPEND);
    }

    applyThemeChrome();
    updatePlacement();
    m_query.clear();
    m_composition.clear();
    m_caret = 0;
    m_kindFilter = 0;
    m_hover = -1;
    armHoverGate();
    reloadItems();
    m_showTimeTick = GetTickCount64();
    m_visible.store(true, std::memory_order_release);
    m_focusActivated.store(true, std::memory_order_release);
    m_pendingReveal = false;
    installForegroundTracker();
    ShowWindow(m_hwnd, SW_SHOW);
    SetWindowPos(m_hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    (void)tools3000::core::WinUtils::activateWindowForeground(m_hwnd);
    SetForegroundWindow(m_hwnd);
    SetFocus(m_hwnd);
    SetTimer(m_hwnd, IDT_CARET_BLINK, 530, nullptr);
    updatePreviewPopup();
    int imageRows = 0;
    int imageThumbs = 0;
    for (const auto& row : m_rows) {
        if (row.kind == "image") {
            ++imageRows;
            if (row.hasThumb) ++imageThumbs;
        }
    }
    LOG_INFO("ClipboardWindow: polished show rows={} images={} thumbs={} search=custom-dark edit=none",
             m_rows.size(), imageRows, imageThumbs);
}

void ClipboardWindow::hide() {
    if (!m_hwnd || !IsWindow(m_hwnd)) return;
    m_pendingReveal = false;
    m_dragSessionHold = false;
    m_pasteTopmostHold = false;
    m_lastPasteKeepOpenTick.store(0, std::memory_order_release);
    m_activeSelectedImageId.store(0, std::memory_order_release);
    m_focusActivated.store(false, std::memory_order_release);
    uninstallForegroundTracker();
    KillTimer(m_hwnd, IDT_CARET_BLINK);
    hidePreviewPopup();
    m_composition.clear();
    if (!m_pinned) {
        SetWindowPos(m_hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    ShowWindow(m_hwnd, SW_HIDE);
    m_visible.store(false, std::memory_order_release);
}

void ClipboardWindow::destroy() {
    m_activeSelectedImageId.store(0, std::memory_order_release);
    m_focusActivated.store(false, std::memory_order_release);
    uninstallForegroundTracker();
    ++m_generation;
    const HWND preview = std::exchange(m_preview, nullptr);
    if (preview && IsWindow(preview)) DestroyWindow(preview);
    const HWND hwnd = std::exchange(m_hwnd, nullptr);
    if (hwnd && IsWindow(hwnd)) DestroyWindow(hwnd);
    if (m_font) { DeleteObject(m_font); m_font = nullptr; }
    if (m_smallFont) { DeleteObject(m_smallFont); m_smallFont = nullptr; }
    if (m_titleFont) { DeleteObject(m_titleFont); m_titleFont = nullptr; }
    if (m_badgeFont) { DeleteObject(m_badgeFont); m_badgeFont = nullptr; }
    m_fontDpi = 0;
    m_visible.store(false, std::memory_order_release);
    m_rows.clear();
    m_list.clear();
    clearThumbs();
}

void ClipboardWindow::pushEventJson(const std::string& envelopeJson) {
    if (envelopeJson.empty()) return;
    const uint64_t generation = m_generation.load();
    tools3000::core::MainThreadDispatcher::instance().post([this, generation]() {
        if (generation != m_generation.load()) return;
        if (!m_visible.load(std::memory_order_acquire) || !m_hwnd) return;
        reloadItems();
    });
}

void ClipboardWindow::setPinned(bool pinned) {
    m_pinned = pinned;
    if (m_hwnd && IsWindow(m_hwnd)) {
        SetWindowPos(m_hwnd, (m_pinned || m_visible.load()) ? HWND_TOPMOST : HWND_NOTOPMOST,
                     0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

void ClipboardWindow::armPasteKeepOpenGrace() noexcept {
    m_lastPasteKeepOpenTick.store(GetTickCount64(), std::memory_order_release);
}

void ClipboardWindow::markPasteKeepOpenSession() {
    armPasteKeepOpenGrace();
    if (!m_hwnd || !IsWindow(m_hwnd) || m_pinned) return;
    m_pasteTopmostHold = true;
    SetWindowPos(m_hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    SetTimer(m_hwnd, IDT_PASTE_TOPMOST_RELEASE, static_cast<UINT>(PASTE_KEEP_OPEN_GRACE_MS), nullptr);
}

void ClipboardWindow::toggleMaximize() {
    if (!m_hwnd || !IsWindow(m_hwnd)) return;
    ShowWindow(m_hwnd, IsZoomed(m_hwnd) ? SW_RESTORE : SW_MAXIMIZE);
}

void ClipboardWindow::requestInteractiveFocus() {
    m_focusActivated.store(true, std::memory_order_release);
    if (m_hwnd) {
        SetForegroundWindow(m_hwnd);
        SetFocus(m_hwnd);
    }
}

void ClipboardWindow::applyThemeChrome() {
    if (!m_hwnd || !IsWindow(m_hwnd)) return;
    applyLiquidGlassChrome(m_hwnd);
}

bool ClipboardWindow::captureCurrentBoundsAsFixed() {
    auto& mgr = tools3000::clipboard::ClipboardManager::instance();
    auto s = mgr.getSettings();
    if (!m_hwnd || !IsWindow(m_hwnd) || IsIconic(m_hwnd)) return false;
    RECT rc{};
    if (!GetWindowRect(m_hwnd, &rc)) return false;
    const int physW = rc.right - rc.left;
    const int physH = rc.bottom - rc.top;
    if (physW < 200 || physH < 200) return false;

    HMONITOR mon = MonitorFromWindow(m_hwnd, MONITOR_DEFAULTTONEAREST);
    if (!mon) mon = tools3000::core::dpi::activeMonitor();
    const RECT work = tools3000::core::dpi::workArea(mon);
    const unsigned dpiValue = tools3000::core::dpi::effectiveDpiForMonitor(mon);
    const float scaleValue = tools3000::core::dpi::scaleForDpi(dpiValue);
    const int dipW = std::clamp(static_cast<int>(std::lround(physW / scaleValue)), 360, 480);
    const int dipH = std::clamp(static_cast<int>(std::lround(physH / scaleValue)), 420, 1600);
    const int availW = (std::max)(1, static_cast<int>(work.right - work.left) - physW);
    const int availH = (std::max)(1, static_cast<int>(work.bottom - work.top) - physH);

    s.windowPositionMode = "fixed";
    s.windowWidthDip = dipW;
    s.windowHeightDip = dipH;
    s.hasFixedAnchor = true;
    s.fixedX = rc.left;
    s.fixedY = rc.top;
    s.fixedRelX = std::clamp(static_cast<double>(rc.left - work.left) / static_cast<double>(availW), 0.0, 1.0);
    s.fixedRelY = std::clamp(static_cast<double>(rc.top - work.top) / static_cast<double>(availH), 0.0, 1.0);
    s.fixedMonitorDevice = queryMonitorDeviceName(mon);
    m_customBounds = rc;
    m_hasCustomBounds = true;
    return mgr.updateSettings(s);
}

bool ClipboardWindow::toggleFixedPlacement() {
    auto& mgr = tools3000::clipboard::ClipboardManager::instance();
    auto s = mgr.getSettings();
    if (s.windowPositionMode == "fixed") {
        s.windowPositionMode = "follow_mouse";
        return mgr.updateSettings(s);
    }
    return captureCurrentBoundsAsFixed();
}

void ClipboardWindow::resetPlacementToDefault() {
    auto& mgr = tools3000::clipboard::ClipboardManager::instance();
    auto s = mgr.getSettings();
    s.windowPositionMode = "follow_mouse";
    s.windowWidthDip = 440;
    s.windowHeightDip = 560;
    s.hasFixedAnchor = false;
    s.fixedX = 0;
    s.fixedY = 0;
    s.fixedRelX = 0.5;
    s.fixedRelY = 0.38;
    s.fixedMonitorDevice.clear();
    s.lockWindowBounds = false;
    m_hasCustomBounds = false;
    mgr.updateSettings(s);
    if (isVisible()) updatePlacement();
}

void ClipboardWindow::applyPlacementSettingsNow() {
    if (m_hwnd && IsWindow(m_hwnd) && isVisible()) updatePlacement();
}

void ClipboardWindow::updatePlacement() {
    if (!m_hwnd || !IsWindow(m_hwnd)) return;
    const auto cfg = tools3000::clipboard::ClipboardManager::instance().getSettings();
    PlacementInput input;
    input.mode = cfg.windowPositionMode;
    input.widthDip = std::clamp(cfg.windowWidthDip, 360, 480);
    input.heightDip = cfg.windowHeightDip;
    if (input.widthDip <= 0) input.widthDip = 440;
    if (input.heightDip < 420) input.heightDip = 560;
    input.hasAnchor = cfg.hasFixedAnchor;
    input.anchorX = cfg.fixedX;
    input.anchorY = cfg.fixedY;
    input.anchorRelX = cfg.fixedRelX;
    input.anchorRelY = cfg.fixedRelY;
    input.anchorMonitorDevice = cfg.fixedMonitorDevice;

    const auto monitors = enumerateClipboardMonitors();
    const HMONITOR activeMon = tools3000::core::dpi::activeMonitor();
    const ResolvedPlacement target = resolveTargetPlacement(input, monitors, queryMonitorDeviceName(activeMon));
    const int targetW = target.rect.right - target.rect.left;
    const int targetH = target.rect.bottom - target.rect.top;
    m_applyingProgrammaticPlacement = true;
    SetWindowPos(m_hwnd, HWND_TOPMOST, target.rect.left, target.rect.top, targetW, targetH, SWP_NOACTIVATE);
    m_applyingProgrammaticPlacement = false;
    SetWindowRgn(m_hwnd, CreateRoundRectRgn(0, 0, targetW + 1, targetH + 1, scale(16, dpi()), scale(16, dpi())), TRUE);
    layoutSearch();
    updatePreviewPopup();
}

bool ClipboardWindow::createWindow(HINSTANCE hInstance) {
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
    wc.lpfnWndProc = &ClipboardWindow::windowProc;
    wc.hInstance = hInstance;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.lpszClassName = kClipboardWindowClass;
    wc.hIcon = static_cast<HICON>(LoadImageW(
        hInstance, MAKEINTRESOURCEW(IDI_APP_ICON), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED));
    RegisterClassExW(&wc);

    m_hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        kClipboardWindowClass,
        L"Tools3000 Clipboard",
        WS_POPUP | WS_CLIPCHILDREN,
        100, 100, 440, 560,
        nullptr, nullptr, hInstance, this);
    if (!m_hwnd) {
        LOG_ERROR("ClipboardWindow: CreateWindowExW failed, err={}", GetLastError());
        return false;
    }

    applyThemeChrome();
    ensureFonts();
    layoutSearch();
    return true;
}

int ClipboardWindow::dpi() const {
    if (m_hwnd) {
        const UINT value = GetDpiForWindow(m_hwnd);
        if (value) return static_cast<int>(value);
    }
    return 96;
}

int ClipboardWindow::headerHeight() const { return scale(116, dpi()); }
int ClipboardWindow::rowHeight() const { return scale(60, dpi()); }
int ClipboardWindow::groupHeight() const { return scale(26, dpi()); }
int ClipboardWindow::previewHeight() const { return scale(100, dpi()); }
int ClipboardWindow::footerHeight() const { return scale(38, dpi()); }
int ClipboardWindow::listTop() const { return headerHeight(); }

int ClipboardWindow::listBottom(const RECT& client) const {
    return client.bottom - footerHeight();
}

bool ClipboardWindow::preferChinese() const {
    return tools3000::core::isUiLanguageChinese();
}

void ClipboardWindow::ensureFonts() {
    const int current = dpi();
    if (m_font && m_fontDpi == current) return;
    if (m_font) DeleteObject(m_font);
    if (m_smallFont) DeleteObject(m_smallFont);
    if (m_titleFont) DeleteObject(m_titleFont);
    if (m_badgeFont) DeleteObject(m_badgeFont);
    m_font = CreateFontW(-scale(16, current), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                         OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH,
                         L"HarmonyOS Sans SC");
    m_smallFont = CreateFontW(-scale(12, current), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                              OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH,
                              L"HarmonyOS Sans SC");
    m_titleFont = CreateFontW(-scale(18, current), 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                              OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH,
                              L"HarmonyOS Sans SC");
    m_badgeFont = CreateFontW(-scale(12, current), 0, 0, 0, FW_MEDIUM, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                              OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH,
                              L"HarmonyOS Sans SC");
    m_fontDpi = current;
}

void ClipboardWindow::layoutSearch() {
    if (m_hwnd) InvalidateRect(m_hwnd, nullptr, FALSE);
}

RECT ClipboardWindow::searchRect() const {
    RECT rc{};
    if (m_hwnd) GetClientRect(m_hwnd, &rc);
    const int d = dpi();
    return RECT{scale(14, d), scale(44, d), rc.right - scale(14, d), scale(76, d)};
}

RECT ClipboardWindow::chipRect(int index) const {
    RECT rc{};
    if (m_hwnd) GetClientRect(m_hwnd, &rc);
    const int d = dpi();
    const int pad = scale(16, d);
    const int gap = scale(3, d);
    const int avail = (std::max)(scale(200, d), static_cast<int>(rc.right) - pad * 2);
    const int chipW = (avail - gap * 4) / 5;
    const int left = pad + index * (chipW + gap);
    return RECT{left, scale(86, d), left + chipW, scale(108, d)};
}

std::wstring ClipboardWindow::currentQuery() const {
    return m_query;
}

void ClipboardWindow::insertQueryText(const std::wstring& text) {
    if (text.empty()) return;
    if (m_caret > m_query.size()) m_caret = m_query.size();
    m_composition.clear();
    m_query.insert(m_caret, text);
    m_caret += text.size();
    m_hover = -1;
    armHoverGate();
    reloadItems();
}

void ClipboardWindow::placeImeWindow() {
    if (!m_hwnd || m_placingIme) return;
    m_placingIme = true;
    HIMC imc = ImmGetContext(m_hwnd);
    if (imc) {
        const RECT search = searchRect();
        COMPOSITIONFORM cf{};
        cf.dwStyle = CFS_POINT;
        cf.ptCurrentPos = POINT{search.left + scale(34, dpi()), search.top + scale(6, dpi())};
        ImmSetCompositionWindow(imc, &cf);
        CANDIDATEFORM cand{};
        cand.dwIndex = 0;
        cand.dwStyle = CFS_CANDIDATEPOS;
        cand.ptCurrentPos = POINT{search.left + scale(34, dpi()), search.bottom};
        ImmSetCandidateWindow(imc, &cand);
        ImmReleaseContext(m_hwnd, imc);
    }
    m_placingIme = false;
}

HBITMAP ClipboardWindow::loadThumb(uint64_t id, int maxEdge) {
    auto it = m_thumbs.find(id);
    if (it != m_thumbs.end()) return it->second;
    const auto path = tools3000::clipboard::ClipboardManager::instance().resolveImageBlobPath(id);
    if (path.empty()) {
        m_thumbs[id] = nullptr;
        return nullptr;
    }
    HBITMAP bmp = decodeThumb(path.wstring(), maxEdge);
    m_thumbs[id] = bmp;
    return bmp;
}

void ClipboardWindow::pruneThumbs() {
    std::unordered_set<uint64_t> keep;
    for (const auto& row : m_rows) keep.insert(row.id);
    for (auto it = m_thumbs.begin(); it != m_thumbs.end();) {
        if (!keep.contains(it->first)) {
            if (it->second) DeleteObject(it->second);
            it = m_thumbs.erase(it);
        } else {
            ++it;
        }
    }
}

void ClipboardWindow::clearThumbs() {
    for (auto& [id, bmp] : m_thumbs) {
        if (bmp) DeleteObject(bmp);
    }
    m_thumbs.clear();
}

void ClipboardWindow::rebuildList() {
    m_list.clear();
    const bool zh = preferChinese();
    std::wstring lastGroup;
    for (int i = 0; i < static_cast<int>(m_rows.size()); ++i) {
        const auto& row = m_rows[static_cast<size_t>(i)];
        const std::wstring group = dayGroupLabel(row.createdAt, row.pinned, zh);
        if (group != lastGroup) {
            ListEntry header;
            header.header = true;
            header.headerText = group;
            m_list.push_back(std::move(header));
            lastGroup = group;
        }
        ListEntry item;
        item.rowIndex = i;
        m_list.push_back(item);
    }
}

void ClipboardWindow::reloadItems() {
    m_rows.clear();
    const std::string query = tools3000::core::WinUtils::wstringToUtf8(currentQuery());
    const auto page = tools3000::clipboard::ClipboardManager::instance().queryItems(
        query, kindFilterName(m_kindFilter), 120, 0);
    const bool zh = preferChinese();
    if (page.is_object() && page.contains("items") && page["items"].is_array()) {
        for (const auto& item : page["items"]) {
            if (!item.is_object()) continue;
            ClipRow row;
            row.id = item.value("id", static_cast<uint64_t>(0));
            row.kind = item.value("kind", "text");
            row.pinned = item.value("pinned", false);
            row.imageWidth = item.value("imageWidth", 0);
            row.imageHeight = item.value("imageHeight", 0);
            row.createdAt = item.value("createdAt", static_cast<uint64_t>(0));
            row.sourceApp = item.value("sourceApp", std::string{});
            row.colorHex = item.value("colorHex", std::string{});
            std::string preview = item.value("preview", std::string{});
            if (preview.empty()) preview = item.value("text", std::string{});
            const std::wstring raw = tools3000::core::WinUtils::utf8ToWstring(preview);
            std::wstring cleaned = flattenPreview(stripAnsi(raw));
            row.preview = cleaned;

            if (row.kind == "image") {
                wchar_t label[64]{};
                if (row.imageWidth > 0 && row.imageHeight > 0) {
                    swprintf_s(label, zh ? L"图片  %d × %d" : L"Image  %d × %d",
                               row.imageWidth, row.imageHeight);
                } else {
                    wcscpy_s(label, zh ? L"图片" : L"Image");
                }
                row.title = label;
                row.hasThumb = true;
            } else if (row.kind == "files") {
                const std::wstring name = firstFileName(raw);
                const int count = countFileLines(raw);
                row.title = name.empty() ? (zh ? L"文件" : L"Files") : name;
                if (count > 1) {
                    row.title += zh ? (L"  等 " + std::to_wstring(count) + L" 个文件")
                                    : (L"  +" + std::to_wstring(count - 1) + L" files");
                }
            } else if (row.kind == "color") {
                row.title = cleaned.empty()
                    ? tools3000::core::WinUtils::utf8ToWstring(row.colorHex)
                    : cleaned;
            } else {
                if (looksLikeControlDump(raw) || looksLikeControlDump(cleaned) || cleaned.empty()) {
                    row.junkHidden = looksLikeControlDump(raw) || looksLikeControlDump(cleaned);
                    row.title = row.junkHidden
                        ? (zh ? L"终端控制序列（原文已隐藏）" : L"Terminal control sequence hidden")
                        : (cleaned.empty() ? (zh ? L"(空记录)" : L"(empty)") : cleaned);
                    if (row.junkHidden) row.preview = row.title;
                } else {
                    row.title = cleaned;
                }
            }
            if (row.title.size() > 96) row.title.resize(96);

            std::wstring meta;
            if (row.kind == "image") meta = zh ? L"图片" : L"Image";
            else if (row.kind == "files") meta = zh ? L"文件" : L"Files";
            else if (row.kind == "color") meta = zh ? L"颜色" : L"Color";
            else meta = zh ? L"文本" : L"Text";
            const std::wstring when = formatRelativeTime(row.createdAt, zh);
            if (!when.empty()) {
                meta += L"  ·  ";
                meta += when;
            }
            if (!row.sourceApp.empty()) {
                meta += L"  ·  ";
                meta += tools3000::core::WinUtils::utf8ToWstring(row.sourceApp);
            }
            if (row.pinned) {
                meta += zh ? L"  ·  钉住" : L"  ·  Pinned";
            }
            row.meta = meta;
            m_rows.push_back(std::move(row));
        }
    }
    pruneThumbs();
    rebuildList();
    if (m_selected >= static_cast<int>(m_rows.size())) m_selected = m_rows.empty() ? 0 : static_cast<int>(m_rows.size()) - 1;
    if (!m_hoverArmed || m_hover >= static_cast<int>(m_rows.size())) m_hover = -1;
    if (m_hwnd) InvalidateRect(m_hwnd, nullptr, FALSE);
}

int ClipboardWindow::chipAtPoint(int x, int y) const {
    POINT pt{x, y};
    for (int i = 0; i < 5; ++i) {
        const RECT rc = chipRect(i);
        if (PtInRect(&rc, pt)) return i;
    }
    return -1;
}

int ClipboardWindow::rowAtPoint(int y) const {
    RECT rc{};
    if (m_hwnd) GetClientRect(m_hwnd, &rc);
    if (y < listTop() || y >= listBottom(rc)) return -1;
    int cursor = listTop();
    for (int i = m_scroll; i < static_cast<int>(m_list.size()); ++i) {
        const auto& entry = m_list[static_cast<size_t>(i)];
        const int h = entry.header ? groupHeight() : rowHeight();
        if (y >= cursor && y < cursor + h) {
            return entry.header ? -1 : entry.rowIndex;
        }
        cursor += h;
        if (cursor >= listBottom(rc)) break;
    }
    return -1;
}

void ClipboardWindow::setHoverIndex(int index) {
    if (index == m_hover) return;
    m_hover = index;
    if (m_hwnd) InvalidateRect(m_hwnd, nullptr, FALSE);
    updatePreviewPopup();
}

void ClipboardWindow::armHoverGate() {
    GetCursorPos(&m_hoverGateOrigin);
    m_hoverArmed = false;
}

bool ClipboardWindow::hoverMovedEnough() {
    if (m_hoverArmed) return true;
    POINT now{};
    GetCursorPos(&now);
    const int dx = now.x - m_hoverGateOrigin.x;
    const int dy = now.y - m_hoverGateOrigin.y;
    const int threshX = (std::max)(4, GetSystemMetrics(SM_CXDRAG));
    const int threshY = (std::max)(4, GetSystemMetrics(SM_CYDRAG));
    const int adx = dx < 0 ? -dx : dx;
    const int ady = dy < 0 ? -dy : dy;
    if (adx < threshX && ady < threshY) return false;
    m_hoverArmed = true;
    return true;
}

void ClipboardWindow::setSelectedIndex(int index) {
    if (m_rows.empty()) {
        m_selected = 0;
        return;
    }
    if (index < 0) index = 0;
    if (index >= static_cast<int>(m_rows.size())) index = static_cast<int>(m_rows.size()) - 1;
    m_selected = index;

    int selectedList = 0;
    for (int i = 0; i < static_cast<int>(m_list.size()); ++i) {
        if (!m_list[static_cast<size_t>(i)].header && m_list[static_cast<size_t>(i)].rowIndex == m_selected) {
            selectedList = i;
            break;
        }
    }
    RECT rc{};
    if (m_hwnd) GetClientRect(m_hwnd, &rc);
    if (selectedList < m_scroll) m_scroll = selectedList;
    int visibleBottom = listTop();
    int lastVisible = m_scroll;
    for (int i = m_scroll; i < static_cast<int>(m_list.size()); ++i) {
        const int h = m_list[static_cast<size_t>(i)].header ? groupHeight() : rowHeight();
        if (visibleBottom + h > listBottom(rc)) break;
        visibleBottom += h;
        lastVisible = i;
    }
    if (selectedList > lastVisible) {
        m_scroll = selectedList;
        int used = 0;
        const int avail = listBottom(rc) - listTop();
        while (m_scroll > 0) {
            const int h = m_list[static_cast<size_t>(m_scroll)].header ? groupHeight() : rowHeight();
            if (used + h > avail) break;
            used += h;
            --m_scroll;
        }
        if (m_list[static_cast<size_t>(m_scroll)].header && m_scroll > 0) {
            // keep header with its first row when possible
        }
    }
    if (m_hwnd) InvalidateRect(m_hwnd, nullptr, FALSE);
    updatePreviewPopup();
}

void ClipboardWindow::pasteIndex(int index, bool plainText, bool autoPaste) {
    if (index < 0 || index >= static_cast<int>(m_rows.size())) return;
    const uint64_t id = m_rows[static_cast<size_t>(index)].id;
    const HWND target = resolvePasteTargetHwnd();
    const auto settings = tools3000::clipboard::ClipboardManager::instance().getSettings();
    if (autoPaste && settings.hideOnPaste && !m_pinned) hide();
    if (autoPaste && target && IsWindow(target)) {
        (void)tools3000::core::WinUtils::activateWindowForeground(target);
    }
    (void)tools3000::clipboard::ClipboardManager::instance().activateItem(
        id, plainText || settings.plainTextByDefault, autoPaste && settings.autoPaste, target);
}

void ClipboardWindow::copyIndex(int index) {
    pasteIndex(index, false, false);
}

void ClipboardWindow::pinIndex(int index) {
    if (index < 0 || index >= static_cast<int>(m_rows.size())) return;
    (void)tools3000::clipboard::ClipboardManager::instance().togglePin(
        m_rows[static_cast<size_t>(index)].id);
    reloadItems();
}

void ClipboardWindow::openIndexLocation(int index) {
    if (index < 0 || index >= static_cast<int>(m_rows.size())) return;
    const auto item = tools3000::clipboard::ClipboardManager::instance().getItem(
        m_rows[static_cast<size_t>(index)].id);
    std::wstring path;
    if (item.is_object()) {
        const std::string kind = item.value("kind", "");
        if (kind == "files") {
            std::string text = item.value("text", "");
            const auto nl = text.find('\n');
            if (nl != std::string::npos) text.resize(nl);
            path = tools3000::core::WinUtils::utf8ToWstring(text);
        } else if (kind == "image") {
            path = tools3000::clipboard::ClipboardManager::instance().resolveImageBlobPath(
                m_rows[static_cast<size_t>(index)].id).wstring();
        }
    }
    if (path.empty()) return;
    std::wstring args = L"/select,\"" + path + L"\"";
    ShellExecuteW(m_hwnd, L"open", L"explorer.exe", args.c_str(), nullptr, SW_SHOWNORMAL);
}

void ClipboardWindow::showRowMenu(int index, POINT screenPt) {
    if (index < 0 || index >= static_cast<int>(m_rows.size())) return;
    setSelectedIndex(index);
    const bool zh = preferChinese();
    const bool pinned = m_rows[static_cast<size_t>(index)].pinned;
    HMENU menu = CreatePopupMenu();
    if (!menu) return;
    AppendMenuW(menu, MF_STRING, 1, zh ? L"粘贴" : L"Paste");
    AppendMenuW(menu, MF_STRING, 2, zh ? L"粘贴为纯文本" : L"Paste as plain text");
    AppendMenuW(menu, MF_STRING, 3, zh ? L"复制" : L"Copy");
    AppendMenuW(menu, MF_STRING, 4, pinned ? (zh ? L"取消钉住" : L"Unpin") : (zh ? L"钉住" : L"Pin"));
    if (m_rows[static_cast<size_t>(index)].kind == "files" ||
        m_rows[static_cast<size_t>(index)].kind == "image") {
        AppendMenuW(menu, MF_STRING, 5, zh ? L"打开所在位置" : L"Open file location");
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(menu, MF_STRING, 6, zh ? L"删除" : L"Delete");
    SetForegroundWindow(m_hwnd);
    const UINT cmd = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, screenPt.x, screenPt.y, m_hwnd, nullptr);
    DestroyMenu(menu);
    if (cmd == 1) pasteIndex(index);
    else if (cmd == 2) pasteIndex(index, true, true);
    else if (cmd == 3) copyIndex(index);
    else if (cmd == 4) pinIndex(index);
    else if (cmd == 5) openIndexLocation(index);
    else if (cmd == 6) deleteIndex(index);
}

void ClipboardWindow::deleteIndex(int index) {
    if (index < 0 || index >= static_cast<int>(m_rows.size())) return;
    const uint64_t id = m_rows[static_cast<size_t>(index)].id;
    if (tools3000::clipboard::ClipboardManager::instance().deleteItem(id)) {
        reloadItems();
    }
}

void ClipboardWindow::paint(HDC dc, const RECT& client) {
    ensureFonts();
    HDC mem = CreateCompatibleDC(dc);
    HBITMAP bmp = CreateCompatibleBitmap(dc, client.right, client.bottom);
    HGDIOBJ oldBmp = SelectObject(mem, bmp);

    const int d = dpi();
    const bool zh = preferChinese();
    const int listBottomY = listBottom(client);

    uiGlass().begin(mem, client);
    uiGlass().gradientV(client, UiGlassTokens::BgTop, UiGlassTokens::BgBottom);
    uiGlass().windowRim(client, static_cast<float>(scale(16, d)));

    const RECT search = searchRect();
    uiGlass().field(search, 8.0f);
    uiGlass().searchGlyph(search.left + scale(16, d), (search.top + search.bottom) / 2, kMuted);

    const wchar_t* chipsZh[] = {L"全部", L"文本", L"图片", L"文件", L"颜色"};
    const wchar_t* chipsEn[] = {L"All", L"Text", L"Images", L"Files", L"Colors"};
    RECT chipTrack = chipRect(0);
    chipTrack.right = chipRect(4).right;
    InflateRect(&chipTrack, scale(3, d), scale(3, d));
    const float chipTrackR = static_cast<float>(chipTrack.bottom - chipTrack.top) * 0.5f;
    uiGlass().glass(chipTrack, chipTrackR, UiGlassTokens::Track);
    for (int i = 0; i < 5; ++i) {
        const RECT chip = chipRect(i);
        if (m_kindFilter == i) {
            uiGlass().lightPill(chip, 8.0f);
        }
    }

    int y = listTop();
    for (int i = m_scroll; i < static_cast<int>(m_list.size()) && y < listBottomY; ++i) {
        const auto& entry = m_list[static_cast<size_t>(i)];
        const int need = entry.header ? groupHeight() : rowHeight();
        if (y + need > listBottomY) break;
        if (entry.header) {
            y += groupHeight();
            continue;
        }
        const int rowH = rowHeight();
        RECT rowRc{scale(10, d), y + scale(3, d), client.right - scale(10, d), y + rowH - scale(3, d)};
        const bool selected = entry.rowIndex == m_selected;
        const bool hover = entry.rowIndex == m_hover;
        if (selected) {
            uiGlass().selectedRow(rowRc, 6.0f);
        } else if (hover) {
            uiGlass().glass(rowRc, 6.0f, kHover, false);
        }

        const auto& row = m_rows[static_cast<size_t>(entry.rowIndex)];
        RECT thumbRc{rowRc.left + scale(12, d), rowRc.top + scale(8, d),
                     rowRc.left + scale(52, d), rowRc.bottom - scale(8, d)};
        if (row.kind != "image") {
            uiGlass().glass(thumbRc, static_cast<float>(scale(9, d)), RGB(58, 58, 64));
        }
        y += rowH;
    }

    wchar_t countBuf[32]{};
    swprintf_s(countBuf, zh ? L"%d 条" : L"%d items", static_cast<int>(m_rows.size()));
    const int countW = uiText().width(countBuf, scale(11, d)) + scale(16, d);
    RECT countPill{client.right - scale(14, d) - countW, scale(12, d),
                   client.right - scale(14, d), scale(30, d)};
    uiGlass().glass(countPill, static_cast<float>(countPill.bottom - countPill.top) * 0.5f,
                    UiGlassTokens::Track);

    uiGlass().hairlineH(scale(22, d), client.right - scale(22, d),
                        client.bottom - footerHeight(), UiGlassTokens::BgBottom);
    uiGlass().end();

    SetBkMode(mem, TRANSPARENT);
    RECT titleRc{scale(16, d), scale(10, d), client.right - scale(120, d), scale(36, d)};
    clipText().draw(mem, titleRc, zh ? L"剪贴板" : L"Clipboard", scale(17, d), kText, false, false,
                    false, DWRITE_FONT_WEIGHT_SEMI_BOLD);

    RECT countRc = countPill;
    clipText().draw(mem, countRc, countBuf, scale(11, d), kMuted, false, false, true);

    RECT searchText{search.left + scale(32, d), search.top, search.right - scale(12, d), search.bottom};
    std::wstring displayQuery = m_query;
    size_t displayCaret = m_caret;
    if (!m_composition.empty()) {
        const size_t insertAt = (std::min)(m_caret, displayQuery.size());
        displayQuery.insert(insertAt, m_composition);
        displayCaret = insertAt + m_composition.size();
    }
    if (displayQuery.empty()) {
        clipText().draw(mem, searchText, zh ? L"搜索剪贴板" : L"Search clipboard",
                        scale(15, d), kMuted, false, false);
    } else {
        clipText().draw(mem, searchText, displayQuery.c_str(), scale(15, d), kText, false, true);
        if (m_caretOn && GetFocus() == m_hwnd) {
            const std::wstring before = displayQuery.substr(0, displayCaret);
            const int caretX = searchText.left + uiText().width(before.c_str(), scale(15, d));
            HPEN caretPen = CreatePen(PS_SOLID, 1, kText);
            HGDIOBJ oldPen = SelectObject(mem, caretPen);
            MoveToEx(mem, caretX, search.top + scale(7, d), nullptr);
            LineTo(mem, caretX, search.bottom - scale(7, d));
            SelectObject(mem, oldPen);
            DeleteObject(caretPen);
        }
    }

    for (int i = 0; i < 5; ++i) {
        const RECT chip = chipRect(i);
        const bool on = m_kindFilter == i;
        clipText().draw(mem, chip, zh ? chipsZh[i] : chipsEn[i], scale(12, d),
                        on ? UiGlassTokens::ChipOnText : kMuted, false, false, true,
                        on ? DWRITE_FONT_WEIGHT_SEMI_BOLD : DWRITE_FONT_WEIGHT_NORMAL);
    }

    y = listTop();
    for (int i = m_scroll; i < static_cast<int>(m_list.size()) && y < listBottomY; ++i) {
        const auto& entry = m_list[static_cast<size_t>(i)];
        const int need = entry.header ? groupHeight() : rowHeight();
        if (y + need > listBottomY) break;
        if (entry.header) {
            RECT headerRc{scale(20, d), y, client.right - scale(16, d), y + groupHeight()};
            clipText().draw(mem, headerRc, entry.headerText.c_str(), scale(11, d), kMuted, false, false,
                            false, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            y += groupHeight();
            continue;
        }
        const int rowH = rowHeight();
        RECT rowRc{scale(10, d), y + scale(3, d), client.right - scale(10, d), y + rowH - scale(3, d)};
        const auto& row = m_rows[static_cast<size_t>(entry.rowIndex)];
        RECT thumbRc{rowRc.left + scale(12, d), rowRc.top + scale(8, d),
                     rowRc.left + scale(52, d), rowRc.bottom - scale(8, d)};
        if (row.kind == "image") {
            HBITMAP thumb = loadThumb(row.id, scale(160, d));
            if (thumb) {
                const int saved = SaveDC(mem);
                HRGN clip = CreateRoundRectRgn(thumbRc.left, thumbRc.top, thumbRc.right + 1,
                                               thumbRc.bottom + 1, scale(18, d), scale(18, d));
                SelectClipRgn(mem, clip);
                drawBitmapCover(mem, thumb, thumbRc);
                RestoreDC(mem, saved);
                DeleteObject(clip);
            } else {
                clipText().draw(mem, thumbRc, zh ? L"图" : L"IMG", scale(12, d), kMuted, false, false, true);
            }
        } else if (row.kind == "color") {
            HBRUSH swatch = CreateSolidBrush(parseHexColor(row.colorHex.empty()
                ? tools3000::core::WinUtils::wstringToUtf8(row.title) : row.colorHex));
            RECT inner{thumbRc.left + 5, thumbRc.top + 5, thumbRc.right - 5, thumbRc.bottom - 5};
            FillRect(mem, &inner, swatch);
            DeleteObject(swatch);
        } else {
            const wchar_t* mark = zh ? L"文" : L"Aa";
            if (row.kind == "files") mark = zh ? L"件" : L"File";
            clipText().draw(mem, thumbRc, mark, scale(12, d), RGB(210, 210, 214), false, false, true);
        }

        RECT textRc{thumbRc.right + scale(12, d), rowRc.top + scale(6, d),
                    rowRc.right - scale(14, d), rowRc.top + scale(32, d)};
        clipText().draw(mem, textRc, row.title.c_str(), scale(15, d),
                        row.junkHidden ? kMuted : kText, false, true, false,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD);

        RECT metaRc{textRc.left, rowRc.top + scale(30, d), textRc.right, rowRc.bottom - scale(5, d)};
        clipText().draw(mem, metaRc, row.meta.c_str(), scale(12, d), kMuted, false, true);
        y += rowH;
    }

    uiGlass().begin(mem, client);
    y = listTop();
    for (int i = m_scroll; i < static_cast<int>(m_list.size()) && y < listBottomY; ++i) {
        const auto& entry = m_list[static_cast<size_t>(i)];
        const int need = entry.header ? groupHeight() : rowHeight();
        if (y + need > listBottomY) break;
        if (entry.header) {
            y += groupHeight();
            continue;
        }
        RECT rowRc{scale(10, d), y + scale(3, d), client.right - scale(10, d), y + rowHeight() - scale(3, d)};
        RECT thumbRc{rowRc.left + scale(12, d), rowRc.top + scale(8, d),
                     rowRc.left + scale(52, d), rowRc.bottom - scale(8, d)};
        uiGlass().strokeRound(thumbRc, static_cast<float>(scale(9, d)), RGB(255, 255, 255), 1.0f, 0.12f);
        y += rowHeight();
    }
    uiGlass().end();

    if (m_rows.empty()) {
        RECT emptyRc{scale(16, d), listTop() + scale(24, d), client.right - scale(16, d), listTop() + scale(64, d)};
        clipText().draw(mem, emptyRc, zh ? L"没有匹配的剪贴板记录" : L"No matching clipboard items",
                        scale(15, d), kMuted, false, false, true);
    }

    const wchar_t* keysZh[] = {L"Enter", L"Del", L"Esc"};
    const wchar_t* actsZh[] = {L"粘贴", L"删除", L"关闭"};
    const wchar_t* keysEn[] = {L"Enter", L"Del", L"Esc"};
    const wchar_t* actsEn[] = {L"Paste", L"Delete", L"Close"};
    const int footerTop = client.bottom - footerHeight();
    int keyX = scale(16, d);
    uiGlass().begin(mem, client);
    RECT keyRects[3]{};
    for (int i = 0; i < 3; ++i) {
        const wchar_t* key = zh ? keysZh[i] : keysEn[i];
        const int kw = uiText().width(key, scale(11, d), DWRITE_FONT_WEIGHT_SEMI_BOLD) + scale(12, d);
        keyRects[i] = RECT{keyX, footerTop + scale(8, d), keyX + kw, footerTop + scale(28, d)};
        uiGlass().keycap(keyRects[i]);
        const wchar_t* act = zh ? actsZh[i] : actsEn[i];
        keyX = keyRects[i].right + scale(6, d) + uiText().width(act, scale(11, d)) + scale(14, d);
    }
    uiGlass().end();
    for (int i = 0; i < 3; ++i) {
        clipText().draw(mem, keyRects[i], zh ? keysZh[i] : keysEn[i], scale(11, d), kText, false, false, true,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD);
        const wchar_t* act = zh ? actsZh[i] : actsEn[i];
        RECT actRc{keyRects[i].right + scale(6, d), footerTop, keyRects[i].right + scale(6, d) + uiText().width(act, scale(11, d)) + 4,
                   client.bottom};
        clipText().draw(mem, actRc, act, scale(11, d), kMuted, false, false);
    }

    BitBlt(dc, 0, 0, client.right, client.bottom, mem, 0, 0, SRCCOPY);
    SelectObject(mem, oldBmp);
    DeleteObject(bmp);
    DeleteDC(mem);
}

int ClipboardWindow::previewTargetIndex() const {
    if (m_hover >= 0 && m_hover < static_cast<int>(m_rows.size())) return m_hover;
    if (m_selected >= 0 && m_selected < static_cast<int>(m_rows.size())) return m_selected;
    return -1;
}

int ClipboardWindow::rowClientY(int rowIndex) const {
    int y = listTop();
    for (int i = m_scroll; i < static_cast<int>(m_list.size()); ++i) {
        const auto& entry = m_list[static_cast<size_t>(i)];
        const int h = entry.header ? groupHeight() : rowHeight();
        if (!entry.header && entry.rowIndex == rowIndex) return y;
        y += h;
    }
    return listTop();
}

void ClipboardWindow::ensurePreviewWindow() {
    if (m_preview && IsWindow(m_preview)) return;
    HINSTANCE inst = GetModuleHandleW(nullptr);
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(wc);
    wc.style = CS_HREDRAW | CS_VREDRAW;
    wc.lpfnWndProc = &ClipboardWindow::previewProc;
    wc.hInstance = inst;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.lpszClassName = L"Tools3000_ClipboardPreview";
    RegisterClassExW(&wc);
    m_preview = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
        L"Tools3000_ClipboardPreview",
        L"",
        WS_POPUP,
        0, 0, 280, 180,
        m_hwnd, nullptr, inst, this);
    if (m_preview) {
        applyLiquidGlassChrome(m_preview);
    }
}

void ClipboardWindow::hidePreviewPopup() {
    if (m_preview && IsWindow(m_preview)) ShowWindow(m_preview, SW_HIDE);
}

void ClipboardWindow::updatePreviewPopup() {
    if (!m_hwnd || !IsWindow(m_hwnd) || !m_visible.load(std::memory_order_acquire)) {
        hidePreviewPopup();
        return;
    }
    const int index = previewTargetIndex();
    if (index < 0) {
        hidePreviewPopup();
        return;
    }
    ensurePreviewWindow();
    if (!m_preview) return;

    const int d = dpi();
    const auto& row = m_rows[static_cast<size_t>(index)];
    const int previewW = scale(292, d);
    const int previewH = row.kind == "image" ? scale(328, d) : scale(180, d);

    RECT clip{};
    GetWindowRect(m_hwnd, &clip);
    HMONITOR mon = MonitorFromWindow(m_hwnd, MONITOR_DEFAULTTONEAREST);
    MONITORINFO mi{};
    mi.cbSize = sizeof(mi);
    GetMonitorInfoW(mon, &mi);
    const RECT work = mi.rcWork;

    POINT rowPt{0, rowClientY(index)};
    ClientToScreen(m_hwnd, &rowPt);
    int x = clip.right + scale(8, d);
    if (x + previewW > work.right - 4) {
        x = clip.left - previewW - scale(8, d);
    }
    if (x < work.left + 4) x = work.left + 4;
    int y = rowPt.y;
    if (y + previewH > work.bottom - 4) y = work.bottom - previewH - 4;
    if (y < work.top + 4) y = work.top + 4;

    SetWindowPos(m_preview, HWND_TOPMOST, x, y, previewW, previewH,
                 SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SetWindowRgn(m_preview, CreateRoundRectRgn(0, 0, previewW + 1, previewH + 1, scale(14, d), scale(14, d)), TRUE);
    InvalidateRect(m_preview, nullptr, FALSE);
}

void ClipboardWindow::paintPreview(HDC dc, const RECT& client) {
    ensureFonts();
    HDC mem = CreateCompatibleDC(dc);
    HBITMAP bmp = CreateCompatibleBitmap(dc, client.right, client.bottom);
    HGDIOBJ oldBmp = SelectObject(mem, bmp);

    const int d = dpi();
    uiGlass().begin(mem, client);
    uiGlass().gradientV(client, UiGlassTokens::BgTop, UiGlassTokens::BgBottom);
    uiGlass().windowRim(client, static_cast<float>(scale(14, d)));
    uiGlass().end();

    const int index = previewTargetIndex();
    RECT inner{scale(10, d), scale(10, d), client.right - scale(10, d), client.bottom - scale(10, d)};
    if (index >= 0 && index < static_cast<int>(m_rows.size())) {
        const auto& row = m_rows[static_cast<size_t>(index)];
        if (row.kind == "image") {
            RECT imgRc = inner;
            imgRc.bottom = inner.bottom - scale(32, d);
            uiGlass().begin(mem, client);
            uiGlass().glass(imgRc, static_cast<float>(scale(10, d)), RGB(44, 44, 48));
            uiGlass().end();
            HBITMAP thumb = loadThumb(row.id, scale(640, d));
            if (thumb) {
                RECT fit = imgRc;
                InflateRect(&fit, -scale(4, d), -scale(4, d));
                drawBitmapFit(mem, thumb, fit);
            }
            RECT cap{inner.left + scale(2, d), imgRc.bottom + scale(4, d), inner.right, inner.bottom};
            clipText().draw(mem, cap, row.title.c_str(), scale(12, d), kText, false, true);
        } else {
            std::wstring previewText = row.preview;
            const auto item = tools3000::clipboard::ClipboardManager::instance().getItem(row.id);
            if (item.is_object()) {
                const std::string full = item.value("text", std::string{});
                if (!full.empty()) {
                    previewText = stripAnsi(tools3000::core::WinUtils::utf8ToWstring(full));
                    if (row.junkHidden) previewText = row.title;
                }
            }
            if (previewText.empty()) previewText = row.title;
            clipText().draw(mem, RECT{inner.left, inner.top, inner.right, inner.top + scale(20, d)},
                            row.meta.c_str(), scale(11, d), kMuted, false, true);
            uiGlass().begin(mem, client);
            uiGlass().hairlineH(inner.left + scale(4, d), inner.right - scale(4, d),
                                inner.top + scale(22, d), UiGlassTokens::Bg);
            uiGlass().end();
            RECT body{inner.left, inner.top + scale(26, d), inner.right, inner.bottom};
            clipText().drawWrapped(mem, body, previewText.c_str(), scale(13, d), kText);
        }
    }

    BitBlt(dc, 0, 0, client.right, client.bottom, mem, 0, 0, SRCCOPY);
    SelectObject(mem, oldBmp);
    DeleteObject(bmp);
    DeleteDC(mem);
}

LRESULT CALLBACK ClipboardWindow::previewProc(HWND hwnd, UINT uMsg, WPARAM wParam, LPARAM lParam) {
    ClipboardWindow* self = nullptr;
    if (uMsg == WM_NCCREATE) {
        const auto* cs = reinterpret_cast<CREATESTRUCTW*>(lParam);
        self = static_cast<ClipboardWindow*>(cs->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
    } else {
        self = reinterpret_cast<ClipboardWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    }
    switch (uMsg) {
        case WM_ERASEBKGND:
            return 1;
        case WM_PAINT: {
            PAINTSTRUCT ps{};
            HDC dc = BeginPaint(hwnd, &ps);
            RECT rc{};
            GetClientRect(hwnd, &rc);
            if (self) self->paintPreview(dc, rc);
            EndPaint(hwnd, &ps);
            return 0;
        }
        case WM_NCHITTEST:
            return HTTRANSPARENT;
        default:
            break;
    }
    return DefWindowProcW(hwnd, uMsg, wParam, lParam);
}

LRESULT CALLBACK ClipboardWindow::windowProc(HWND hwnd, UINT uMsg, WPARAM wParam, LPARAM lParam) {
    ClipboardWindow* self = nullptr;
    if (uMsg == WM_NCCREATE) {
        const auto* cs = reinterpret_cast<CREATESTRUCTW*>(lParam);
        self = static_cast<ClipboardWindow*>(cs->lpCreateParams);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        if (self) self->m_hwnd = hwnd;
    } else {
        self = reinterpret_cast<ClipboardWindow*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    }

    switch (uMsg) {
        case WM_ERASEBKGND:
            return 1;
        case WM_PAINT: {
            PAINTSTRUCT ps{};
            HDC dc = BeginPaint(hwnd, &ps);
            RECT rc{};
            GetClientRect(hwnd, &rc);
            if (self) self->paint(dc, rc);
            EndPaint(hwnd, &ps);
            return 0;
        }
        case WM_SIZE:
            if (self) {
                self->layoutSearch();
                InvalidateRect(hwnd, nullptr, FALSE);
            }
            return 0;
        case WM_MOUSEMOVE:
            if (self) {
                TRACKMOUSEEVENT tme{sizeof(tme), TME_LEAVE, hwnd, 0};
                TrackMouseEvent(&tme);
                if (self->hoverMovedEnough()) {
                    self->setHoverIndex(self->rowAtPoint(GET_Y_LPARAM(lParam)));
                }
            }
            return 0;
        case WM_MOUSELEAVE:
            if (self) self->setHoverIndex(-1);
            return 0;
        case WM_LBUTTONUP:
            if (self) {
                const int chip = self->chipAtPoint(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam));
                if (chip >= 0) {
                    self->m_kindFilter = chip;
                    self->m_hover = -1;
                    self->armHoverGate();
                    self->reloadItems();
                    return 0;
                }
                const RECT search = self->searchRect();
                POINT pt{GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)};
                if (PtInRect(&search, pt)) {
                    SetFocus(hwnd);
                    return 0;
                }
                const int index = self->rowAtPoint(GET_Y_LPARAM(lParam));
                if (index >= 0) {
                    self->setSelectedIndex(index);
                    const auto settings = tools3000::clipboard::ClipboardManager::instance().getSettings();
                    if (settings.singleClickPaste) self->pasteIndex(index);
                }
            }
            return 0;
        case WM_LBUTTONDBLCLK:
            if (self) {
                const int index = self->rowAtPoint(GET_Y_LPARAM(lParam));
                if (index >= 0) self->pasteIndex(index);
            }
            return 0;
        case WM_RBUTTONUP:
            if (self) {
                const int index = self->rowAtPoint(GET_Y_LPARAM(lParam));
                if (index >= 0) {
                    POINT pt{GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)};
                    ClientToScreen(hwnd, &pt);
                    self->showRowMenu(index, pt);
                }
            }
            return 0;
        case WM_MOUSEWHEEL:
            if (self) {
                const int delta = GET_WHEEL_DELTA_WPARAM(wParam);
                self->m_scroll += (delta > 0) ? -1 : 1;
                if (self->m_scroll < 0) self->m_scroll = 0;
                const int maxScroll = (std::max)(0, static_cast<int>(self->m_list.size()) - 1);
                if (self->m_scroll > maxScroll) self->m_scroll = maxScroll;
                InvalidateRect(hwnd, nullptr, FALSE);
                self->updatePreviewPopup();
            }
            return 0;
        case WM_CHAR:
            if (!self) break;
            if (wParam == VK_BACK) {
                if (self->m_caret > 0 && !self->m_query.empty()) {
                    self->m_query.erase(self->m_caret - 1, 1);
                    --self->m_caret;
                    self->m_hover = -1;
                    self->armHoverGate();
                    self->reloadItems();
                }
                return 0;
            }
            if (wParam >= 32) {
                wchar_t ch = static_cast<wchar_t>(wParam);
                self->insertQueryText(std::wstring(1, ch));
                return 0;
            }
            break;
        case WM_KEYDOWN:
            if (!self) break;
            if (wParam == VK_ESCAPE) {
                self->hide();
                return 0;
            }
            if (wParam == VK_DOWN) {
                self->setSelectedIndex(self->m_selected + 1);
                return 0;
            }
            if (wParam == VK_UP) {
                self->setSelectedIndex(self->m_selected - 1);
                return 0;
            }
            if (wParam == VK_RETURN) {
                const bool shift = (GetKeyState(VK_SHIFT) & 0x8000) != 0;
                self->pasteIndex(self->m_selected, shift, true);
                return 0;
            }
            if (wParam == 'P' && (GetKeyState(VK_CONTROL) & 0x8000)) {
                self->pinIndex(self->m_selected);
                return 0;
            }
            if (wParam == VK_DELETE) {
                if (self->m_query.empty()) self->deleteIndex(self->m_selected);
                else if (self->m_caret < self->m_query.size()) {
                    self->m_query.erase(self->m_caret, 1);
                    self->m_hover = -1;
                    self->armHoverGate();
                    self->reloadItems();
                }
                return 0;
            }
            if (wParam == VK_LEFT) {
                if (self->m_caret > 0) --self->m_caret;
                InvalidateRect(hwnd, nullptr, FALSE);
                return 0;
            }
            if (wParam == VK_RIGHT) {
                if (self->m_caret < self->m_query.size()) ++self->m_caret;
                InvalidateRect(hwnd, nullptr, FALSE);
                return 0;
            }
            if (wParam == VK_HOME) {
                self->m_caret = 0;
                InvalidateRect(hwnd, nullptr, FALSE);
                return 0;
            }
            if (wParam == VK_END) {
                self->m_caret = self->m_query.size();
                InvalidateRect(hwnd, nullptr, FALSE);
                return 0;
            }
            if (wParam == 'V' && (GetKeyState(VK_CONTROL) & 0x8000)) {
                if (OpenClipboard(hwnd)) {
                    HANDLE data = GetClipboardData(CF_UNICODETEXT);
                    if (data) {
                        const wchar_t* text = static_cast<const wchar_t*>(GlobalLock(data));
                        if (text) {
                            self->insertQueryText(text);
                            GlobalUnlock(data);
                        }
                    }
                    CloseClipboard();
                }
                return 0;
            }
            break;
        case WM_IME_SETCONTEXT:
            lParam &= ~static_cast<LPARAM>(ISC_SHOWUICOMPOSITIONWINDOW);
            return DefWindowProcW(hwnd, uMsg, wParam, lParam);
        case WM_IME_STARTCOMPOSITION:
            if (self) self->placeImeWindow();
            return DefWindowProcW(hwnd, uMsg, wParam, lParam);
        case WM_IME_COMPOSITION:
            if (self) {
                self->placeImeWindow();
                HIMC imc = ImmGetContext(hwnd);
                if (!imc) return 0;
                if (lParam & GCS_COMPSTR) {
                    const LONG bytes = ImmGetCompositionStringW(imc, GCS_COMPSTR, nullptr, 0);
                    if (bytes > 0) {
                        self->m_composition.assign(static_cast<size_t>(bytes) / sizeof(wchar_t), L'\0');
                        ImmGetCompositionStringW(imc, GCS_COMPSTR, self->m_composition.data(),
                                                 static_cast<DWORD>(bytes));
                    } else {
                        self->m_composition.clear();
                    }
                    InvalidateRect(hwnd, nullptr, FALSE);
                }
                if (lParam & GCS_RESULTSTR) {
                    self->m_composition.clear();
                    const LONG bytes = ImmGetCompositionStringW(imc, GCS_RESULTSTR, nullptr, 0);
                    if (bytes > 0) {
                        std::wstring result(static_cast<size_t>(bytes) / sizeof(wchar_t), L'\0');
                        ImmGetCompositionStringW(imc, GCS_RESULTSTR, result.data(), static_cast<DWORD>(bytes));
                        self->insertQueryText(result);
                    } else {
                        InvalidateRect(hwnd, nullptr, FALSE);
                    }
                }
                ImmReleaseContext(hwnd, imc);
                return 0;
            }
            break;
        case WM_IME_ENDCOMPOSITION:
            if (self) {
                self->m_composition.clear();
                InvalidateRect(hwnd, nullptr, FALSE);
            }
            return 0;
        case WM_IME_NOTIFY:
            if (self && (wParam == IMN_OPENCANDIDATE || wParam == IMN_CHANGECANDIDATE ||
                         wParam == IMN_SETCANDIDATEPOS)) {
                self->placeImeWindow();
            }
            return 0;
        case WM_ACTIVATE:
            if (self && LOWORD(wParam) == WA_INACTIVE) {
                const auto settings = tools3000::clipboard::ClipboardManager::instance().getSettings();
                if (shouldAutoHideOnDeactivate(
                        self->m_visible.load(std::memory_order_acquire),
                        self->m_pendingReveal,
                        self->m_pinned,
                        self->m_inSizeMove,
                        self->m_inNativeDrag.load(std::memory_order_acquire),
                        GetTickCount64(),
                        self->m_showTimeTick,
                        self->m_lastNativeDragEndTick,
                        self->m_dragSessionHold,
                        settings.hideOnBlur,
                        self->m_lastPasteKeepOpenTick.load(std::memory_order_acquire))) {
                    self->hide();
                }
            }
            return 0;
        case WM_TIMER:
            if (self && wParam == IDT_PASTE_TOPMOST_RELEASE) {
                KillTimer(hwnd, IDT_PASTE_TOPMOST_RELEASE);
                self->m_pasteTopmostHold = false;
            }
            if (self && wParam == IDT_CARET_BLINK) {
                self->m_caretOn = !self->m_caretOn;
                InvalidateRect(hwnd, nullptr, FALSE);
            }
            return 0;
        case WM_NCHITTEST: {
            const LRESULT hit = DefWindowProcW(hwnd, uMsg, wParam, lParam);
            if (hit == HTCLIENT && self) {
                POINT pt{GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)};
                ScreenToClient(hwnd, &pt);
                if (pt.y < scale(42, self->dpi())) return HTCAPTION;
            }
            return hit;
        }
        case WM_DESTROY:
            if (self) {
                self->m_hwnd = nullptr;
                self->m_visible.store(false, std::memory_order_release);
            }
            return 0;
        default:
            break;
    }
    return DefWindowProcW(hwnd, uMsg, wParam, lParam);
}

}  // namespace tools3000::ui
