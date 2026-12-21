#pragma once
// 苹果液态玻璃：Direct2D 抗锯齿圆角、顶部高光、发丝分割。
// 分割线两端淡出，不再画满宽实心灰线。GDI RoundRect 只作 D2D 失败时的兜底。

#ifndef TOOLS3000_UI_UIGLASS_H
#define TOOLS3000_UI_UIGLASS_H

#include <windows.h>
#include <d2d1.h>
#include <dwmapi.h>
#include <wrl/client.h>

#include <algorithm>
#include <cmath>
#include <cstdint>

#pragma comment(lib, "d2d1.lib")
#pragma comment(lib, "dwmapi.lib")

namespace UiGlassTokens {
constexpr COLORREF BgTop = RGB(44, 44, 48);
constexpr COLORREF BgBottom = RGB(32, 32, 36);
constexpr COLORREF Bg = RGB(36, 36, 40);
constexpr COLORREF Sidebar = RGB(28, 28, 32);
constexpr COLORREF Card = RGB(52, 52, 58);
constexpr COLORREF Field = RGB(58, 58, 64);
constexpr COLORREF Hover = RGB(56, 56, 62);
constexpr COLORREF Selected = RGB(64, 64, 72);
constexpr COLORREF ChipOn = RGB(72, 72, 80);
constexpr COLORREF ChipOnText = RGB(245, 245, 247);
constexpr COLORREF Track = RGB(40, 40, 46);
constexpr COLORREF Text = RGB(245, 245, 247);
constexpr COLORREF Muted = RGB(174, 174, 180);
constexpr COLORREF Accent = RGB(10, 132, 255);
constexpr COLORREF Danger = RGB(255, 69, 58);
constexpr COLORREF Keycap = RGB(58, 58, 64);
constexpr COLORREF Hairline = RGB(78, 78, 86);
constexpr COLORREF Tile = RGB(50, 50, 56);
}  // namespace UiGlassTokens

inline COLORREF uiGlassMix(COLORREF a, COLORREF b, float t) {
    t = (std::max)(0.0f, (std::min)(1.0f, t));
    const auto ch = [t](int x, int y) {
        return static_cast<int>(x + (y - x) * t + 0.5f);
    };
    return RGB(ch(GetRValue(a), GetRValue(b)),
               ch(GetGValue(a), GetGValue(b)),
               ch(GetBValue(a), GetBValue(b)));
}

inline void applyLiquidGlassChrome(HWND hwnd) {
    if (!hwnd || !IsWindow(hwnd)) return;
    BOOL dark = TRUE;
    DwmSetWindowAttribute(hwnd, 20, &dark, sizeof(dark));
    const DWORD corner = 2;
    DwmSetWindowAttribute(hwnd, 33, &corner, sizeof(corner));
}

class UiGlass {
public:
    bool begin(HDC dc, const RECT& bounds) {
        m_dc = dc;
        m_bounds = bounds;
        m_drawing = false;
        if (!dc || !ensure()) return false;
        RECT bind = bounds;
        if (FAILED(m_rt->BindDC(dc, &bind))) return false;
        m_rt->BeginDraw();
        m_rt->SetTransform(D2D1::Matrix3x2F::Identity());
        m_rt->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        m_drawing = true;
        return true;
    }

    void end() {
        if (!m_drawing || !m_rt) {
            m_drawing = false;
            return;
        }
        const HRESULT hr = m_rt->EndDraw();
        m_drawing = false;
        if (hr == D2DERR_RECREATE_TARGET) {
            dropBrushes();
            m_rt.Reset();
            m_ready = false;
        }
    }

    void fill(const RECT& rc, COLORREF color) {
        if (rc.right <= rc.left || rc.bottom <= rc.top) return;
        if (!m_drawing) {
            if (m_dc) {
                HBRUSH brush = CreateSolidBrush(color);
                FillRect(m_dc, &rc, brush);
                DeleteObject(brush);
            }
            return;
        }
        ID2D1SolidColorBrush* brush = solidBrush(color, 1.0f);
        if (!brush) return;
        m_rt->FillRectangle(toRect(rc), brush);
    }

    void gradientV(const RECT& rc, COLORREF top, COLORREF bottom) {
        if (rc.right <= rc.left || rc.bottom <= rc.top) return;
        if (!m_drawing) {
            fill(rc, bottom);
            return;
        }
        D2D1_GRADIENT_STOP stops[2] = {
            {0.0f, toD2d(top, 1.0f)},
            {1.0f, toD2d(bottom, 1.0f)},
        };
        Microsoft::WRL::ComPtr<ID2D1GradientStopCollection> collection;
        if (FAILED(m_rt->CreateGradientStopCollection(stops, 2, collection.GetAddressOf()))) {
            fill(rc, bottom);
            return;
        }
        Microsoft::WRL::ComPtr<ID2D1LinearGradientBrush> brush;
        const D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES props = D2D1::LinearGradientBrushProperties(
            D2D1::Point2F(0.0f, static_cast<float>(rc.top)),
            D2D1::Point2F(0.0f, static_cast<float>(rc.bottom)));
        if (FAILED(m_rt->CreateLinearGradientBrush(props, collection.Get(), brush.GetAddressOf()))) {
            fill(rc, bottom);
            return;
        }
        m_rt->FillRectangle(toRect(rc), brush.Get());
    }

    void fillRound(const RECT& rc, float radius, COLORREF fillColor) {
        if (rc.right <= rc.left || rc.bottom <= rc.top) return;
        if (!m_drawing) {
            gdiRound(rc, static_cast<int>(radius + 0.5f), fillColor, fillColor, true, false);
            return;
        }
        ID2D1SolidColorBrush* brush = solidBrush(fillColor, 1.0f);
        if (!brush) return;
        m_rt->FillRoundedRectangle(rounded(rc, radius), brush);
    }

    void strokeRound(const RECT& rc, float radius, COLORREF stroke, float width, float alpha) {
        if (!m_drawing || rc.right <= rc.left || rc.bottom <= rc.top) return;
        ID2D1SolidColorBrush* brush = solidBrush(stroke, alpha);
        if (!brush) return;
        RECT inset = rc;
        const int pad = (std::max)(1, static_cast<int>(width + 0.5f) / 2);
        InflateRect(&inset, -pad, -pad);
        m_rt->DrawRoundedRectangle(rounded(inset, (std::max)(1.0f, radius - static_cast<float>(pad))),
                                   brush, width);
    }

    void glass(const RECT& rc, float radius, COLORREF fillColor, bool selected = false) {
        fillRound(rc, radius, fillColor);
        if (!m_drawing) return;
        strokeRound(rc, radius, RGB(255, 255, 255), 1.0f, selected ? 0.16f : 0.10f);
        ID2D1SolidColorBrush* hi = solidBrush(RGB(255, 255, 255), selected ? 0.16f : 0.10f);
        if (!hi) return;
        const float y = static_cast<float>(rc.top) + 1.15f;
        const float left = static_cast<float>(rc.left) + radius * 0.62f;
        const float right = static_cast<float>(rc.right) - radius * 0.62f;
        if (right > left) {
            m_rt->DrawLine(D2D1::Point2F(left, y), D2D1::Point2F(right, y), hi, 1.0f);
        }
    }

    void field(const RECT& rc, float radius) {
        glass(rc, radius, UiGlassTokens::Field, false);
    }

    void lightPill(const RECT& rc, float radius) {
        glass(rc, radius, UiGlassTokens::ChipOn, true);
    }

    void selectedRow(const RECT& rc, float radius) {
        glass(rc, radius, UiGlassTokens::Selected, true);
    }

    void keycap(const RECT& rc) {
        glass(rc, 6.0f, UiGlassTokens::Keycap, false);
    }

    void pill(const RECT& rc, float radius, COLORREF fillColor) {
        glass(rc, radius, fillColor, false);
    }

    void hairlineH(int left, int right, int y, COLORREF surface) {
        if (right - left < 8) return;
        if (!m_drawing) {
            if (!m_dc) return;
            HPEN pen = CreatePen(PS_SOLID, 1, uiGlassMix(surface, RGB(255, 255, 255), 0.12f));
            HGDIOBJ old = SelectObject(m_dc, pen);
            MoveToEx(m_dc, left, y, nullptr);
            LineTo(m_dc, right, y);
            SelectObject(m_dc, old);
            DeleteObject(pen);
            return;
        }
        const COLORREF mid = uiGlassMix(surface, RGB(255, 255, 255), 0.16f);
        D2D1_GRADIENT_STOP stops[3] = {
            {0.0f, toD2d(surface, 0.0f)},
            {0.5f, toD2d(mid, 1.0f)},
            {1.0f, toD2d(surface, 0.0f)},
        };
        Microsoft::WRL::ComPtr<ID2D1GradientStopCollection> collection;
        if (FAILED(m_rt->CreateGradientStopCollection(stops, 3, collection.GetAddressOf()))) return;
        Microsoft::WRL::ComPtr<ID2D1LinearGradientBrush> brush;
        const D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES props = D2D1::LinearGradientBrushProperties(
            D2D1::Point2F(static_cast<float>(left), static_cast<float>(y)),
            D2D1::Point2F(static_cast<float>(right), static_cast<float>(y)));
        if (FAILED(m_rt->CreateLinearGradientBrush(props, collection.Get(), brush.GetAddressOf()))) return;
        m_rt->DrawLine(D2D1::Point2F(static_cast<float>(left), static_cast<float>(y) + 0.5f),
                       D2D1::Point2F(static_cast<float>(right), static_cast<float>(y) + 0.5f),
                       brush.Get(), 1.0f);
    }

    void hairlineV(int x, int top, int bottom, COLORREF surface) {
        if (bottom - top < 8) return;
        if (!m_drawing) {
            if (!m_dc) return;
            HPEN pen = CreatePen(PS_SOLID, 1, uiGlassMix(surface, RGB(255, 255, 255), 0.12f));
            HGDIOBJ old = SelectObject(m_dc, pen);
            MoveToEx(m_dc, x, top, nullptr);
            LineTo(m_dc, x, bottom);
            SelectObject(m_dc, old);
            DeleteObject(pen);
            return;
        }
        const COLORREF mid = uiGlassMix(surface, RGB(255, 255, 255), 0.14f);
        D2D1_GRADIENT_STOP stops[3] = {
            {0.0f, toD2d(surface, 0.0f)},
            {0.5f, toD2d(mid, 1.0f)},
            {1.0f, toD2d(surface, 0.0f)},
        };
        Microsoft::WRL::ComPtr<ID2D1GradientStopCollection> collection;
        if (FAILED(m_rt->CreateGradientStopCollection(stops, 3, collection.GetAddressOf()))) return;
        Microsoft::WRL::ComPtr<ID2D1LinearGradientBrush> brush;
        const D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES props = D2D1::LinearGradientBrushProperties(
            D2D1::Point2F(static_cast<float>(x), static_cast<float>(top)),
            D2D1::Point2F(static_cast<float>(x), static_cast<float>(bottom)));
        if (FAILED(m_rt->CreateLinearGradientBrush(props, collection.Get(), brush.GetAddressOf()))) return;
        m_rt->DrawLine(D2D1::Point2F(static_cast<float>(x) + 0.5f, static_cast<float>(top)),
                       D2D1::Point2F(static_cast<float>(x) + 0.5f, static_cast<float>(bottom)),
                       brush.Get(), 1.0f);
    }

    void windowRim(const RECT& client, float radius) {
        if (!m_drawing) return;
        strokeRound(client, radius, UiGlassTokens::Hairline, 1.0f, 1.0f);
    }

    void chevronDown(int cx, int cy, COLORREF color) {
        if (!m_drawing) return;
        ID2D1SolidColorBrush* brush = solidBrush(color, 0.92f);
        if (!brush) return;
        m_rt->DrawLine(D2D1::Point2F(static_cast<float>(cx - 4), static_cast<float>(cy - 1)),
                       D2D1::Point2F(static_cast<float>(cx), static_cast<float>(cy + 3)),
                       brush, 1.35f);
        m_rt->DrawLine(D2D1::Point2F(static_cast<float>(cx), static_cast<float>(cy + 3)),
                       D2D1::Point2F(static_cast<float>(cx + 4), static_cast<float>(cy - 1)),
                       brush, 1.35f);
    }

    void searchGlyph(int cx, int cy, COLORREF color) {
        if (!m_drawing) return;
        ID2D1SolidColorBrush* brush = solidBrush(color, 0.88f);
        if (!brush) return;
        const float r = 5.2f;
        m_rt->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(static_cast<float>(cx), static_cast<float>(cy - 1)),
                                       r, r),
                          brush, 1.35f);
        m_rt->DrawLine(D2D1::Point2F(static_cast<float>(cx) + 3.6f, static_cast<float>(cy) + 2.6f),
                       D2D1::Point2F(static_cast<float>(cx) + 7.2f, static_cast<float>(cy) + 6.2f),
                       brush, 1.45f);
    }

private:
    ID2D1SolidColorBrush* solidBrush(COLORREF color, float alpha) {
        if (!m_rt) return nullptr;
        const uint32_t key = (static_cast<uint32_t>(color) & 0x00FFFFFFu) |
                             (static_cast<uint32_t>(static_cast<int>(alpha * 255.0f + 0.5f)) << 24);
        for (auto& slot : m_brushes) {
            if (slot.brush && slot.key == key) return slot.brush.Get();
        }
        CachedBrush* dest = nullptr;
        for (auto& slot : m_brushes) {
            if (!slot.brush) {
                dest = &slot;
                break;
            }
        }
        if (!dest) {
            dest = &m_brushes[m_brushClock++ % 24];
            dest->brush.Reset();
        }
        if (FAILED(m_rt->CreateSolidColorBrush(toD2d(color, alpha), dest->brush.GetAddressOf()))) {
            dest->brush.Reset();
            return nullptr;
        }
        dest->key = key;
        return dest->brush.Get();
    }

    void dropBrushes() {
        for (auto& slot : m_brushes) {
            slot.brush.Reset();
            slot.key = 0;
        }
        m_brushClock = 0;
    }
    bool ensure() {
        if (m_ready) return m_d2d && m_rt;
        m_ready = true;
        if (FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, m_d2d.GetAddressOf()))) {
            return false;
        }
        const D2D1_RENDER_TARGET_PROPERTIES props = D2D1::RenderTargetProperties(
            D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED),
            96.0f, 96.0f,
            D2D1_RENDER_TARGET_USAGE_NONE,
            D2D1_FEATURE_LEVEL_DEFAULT);
        return SUCCEEDED(m_d2d->CreateDCRenderTarget(&props, m_rt.GetAddressOf()));
    }

    static D2D1_COLOR_F toD2d(COLORREF color, float alpha) {
        return D2D1::ColorF(GetRValue(color) / 255.0f, GetGValue(color) / 255.0f,
                            GetBValue(color) / 255.0f, alpha);
    }

    static D2D1_RECT_F toRect(const RECT& rc) {
        return D2D1::RectF(static_cast<float>(rc.left), static_cast<float>(rc.top),
                           static_cast<float>(rc.right), static_cast<float>(rc.bottom));
    }

    static D2D1_ROUNDED_RECT rounded(const RECT& rc, float radius) {
        const float w = static_cast<float>(rc.right - rc.left);
        const float h = static_cast<float>(rc.bottom - rc.top);
        const float r = (std::max)(1.0f, (std::min)(radius, (std::min)(w, h) * 0.5f));
        return D2D1::RoundedRect(toRect(rc), r, r);
    }

    void gdiRound(const RECT& rc, int radius, COLORREF fillColor, COLORREF border,
                  bool fill, bool stroke) {
        if (!m_dc) return;
        HBRUSH brush = fill ? CreateSolidBrush(fillColor)
                            : static_cast<HBRUSH>(GetStockObject(NULL_BRUSH));
        HPEN pen = CreatePen(PS_SOLID, 1, border);
        HGDIOBJ oldBrush = SelectObject(m_dc, brush);
        HGDIOBJ oldPen = SelectObject(m_dc, pen);
        RoundRect(m_dc, rc.left, rc.top, rc.right, rc.bottom, radius * 2, radius * 2);
        SelectObject(m_dc, oldBrush);
        SelectObject(m_dc, oldPen);
        DeleteObject(pen);
        if (fill) DeleteObject(brush);
        (void)stroke;
    }

    struct CachedBrush {
        uint32_t key = 0;
        Microsoft::WRL::ComPtr<ID2D1SolidColorBrush> brush;
    };

    bool m_ready = false;
    bool m_drawing = false;
    HDC m_dc = nullptr;
    RECT m_bounds{};
    Microsoft::WRL::ComPtr<ID2D1Factory> m_d2d;
    Microsoft::WRL::ComPtr<ID2D1DCRenderTarget> m_rt;
    CachedBrush m_brushes[24]{};
    size_t m_brushClock = 0;
};

inline UiGlass& uiGlass() {
    static UiGlass glass;
    return glass;
}

#endif
