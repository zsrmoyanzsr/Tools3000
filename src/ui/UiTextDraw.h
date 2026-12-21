#pragma once
// DirectWrite 灰阶文字。GDI 的 ANTIALIASED_QUALITY 在深色底上边缘发虚、锯齿明显；
// 这里只用一条 DirectWrite 路径，避免再叠一层 GDI 字。

#ifndef TOOLS3000_UI_UITEXTDRAW_H
#define TOOLS3000_UI_UITEXTDRAW_H

#include <d2d1.h>
#include <dwrite.h>
#include <wrl/client.h>

#include <cstdint>
#include <string>
#include <unordered_map>
#include <vector>

#pragma comment(lib, "d2d1.lib")
#pragma comment(lib, "dwrite.lib")

class UiTextDraw {
public:
    bool draw(HDC dc, const RECT& bounds, const wchar_t* text, int px, COLORREF color,
              bool alignRight, bool trim, bool alignCenter = false,
              DWRITE_FONT_WEIGHT weight = DWRITE_FONT_WEIGHT_NORMAL) {
        if (!dc || !text || !ensure()) return false;
        const int width = bounds.right - bounds.left;
        const int height = bounds.bottom - bounds.top;
        if (width < 1 || height < 1) return false;

        Microsoft::WRL::ComPtr<IDWriteTextLayout> layout;
        if (!makeLayout(text, px, static_cast<float>(width), static_cast<float>(height),
                        alignRight, alignCenter, trim, weight, false, layout)) {
            return false;
        }
        return paintLayout(dc, bounds, layout.Get(), color);
    }

    bool drawWrapped(HDC dc, const RECT& bounds, const wchar_t* text, int px, COLORREF color) {
        if (!dc || !text || !ensure()) return false;
        const int width = bounds.right - bounds.left;
        const int height = bounds.bottom - bounds.top;
        if (width < 1 || height < 1) return false;
        Microsoft::WRL::ComPtr<IDWriteTextLayout> layout;
        if (!makeLayout(text, px, static_cast<float>(width), static_cast<float>(height),
                        false, false, false, DWRITE_FONT_WEIGHT_NORMAL, true, layout)) {
            return false;
        }
        return paintLayout(dc, bounds, layout.Get(), color);
    }

    int width(const wchar_t* text, int px, DWRITE_FONT_WEIGHT weight = DWRITE_FONT_WEIGHT_NORMAL) {
        if (!text || !ensure()) return 0;
        Microsoft::WRL::ComPtr<IDWriteTextLayout> layout;
        if (!makeLayout(text, px, 4096.0f, static_cast<float>(px + 8),
                        false, false, false, weight, false, layout)) {
            return 0;
        }
        DWRITE_TEXT_METRICS metrics{};
        if (FAILED(layout->GetMetrics(&metrics))) return 0;
        return static_cast<int>(metrics.widthIncludingTrailingWhitespace + 0.5f);
    }

    bool caretEdges(const wchar_t* text, int length, int px, std::vector<int>& edges, int& textHeight) {
        if (!text || length < 0 || !ensure()) return false;
        edges.assign(static_cast<size_t>(length) + 1, 0);
        textHeight = px;
        if (length == 0) return true;
        Microsoft::WRL::ComPtr<IDWriteTextLayout> layout;
        if (!makeLayout(text, px, 8192.0f, static_cast<float>(px + 12),
                        false, false, false, DWRITE_FONT_WEIGHT_NORMAL, false, layout)) {
            return false;
        }
        DWRITE_TEXT_METRICS metrics{};
        if (SUCCEEDED(layout->GetMetrics(&metrics))) {
            textHeight = (std::max)(1, static_cast<int>(metrics.height + 0.5f));
        }
        for (int i = 0; i < length; ++i) {
            FLOAT x = 0;
            FLOAT y = 0;
            DWRITE_HIT_TEST_METRICS hit{};
            if (SUCCEEDED(layout->HitTestTextPosition(static_cast<UINT32>(i), FALSE, &x, &y, &hit))) {
                edges[static_cast<size_t>(i)] = static_cast<int>(x + 0.5f);
            }
        }
        FLOAT endX = 0;
        FLOAT endY = 0;
        DWRITE_HIT_TEST_METRICS endHit{};
        if (SUCCEEDED(layout->HitTestTextPosition(static_cast<UINT32>(length - 1), TRUE, &endX, &endY, &endHit))) {
            edges[static_cast<size_t>(length)] = static_cast<int>(endX + 0.5f);
        }
        return true;
    }

private:
    bool ensure() {
        if (m_ready) return m_dwrite && m_d2d && m_rt;
        m_ready = true;
        if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
                                       reinterpret_cast<IUnknown**>(m_dwrite.GetAddressOf())))) {
            return false;
        }
        if (FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, m_d2d.GetAddressOf()))) {
            return false;
        }
        const D2D1_RENDER_TARGET_PROPERTIES props = D2D1::RenderTargetProperties(
            D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE),
            96.0f, 96.0f,
            D2D1_RENDER_TARGET_USAGE_NONE,
            D2D1_FEATURE_LEVEL_DEFAULT);
        if (FAILED(m_d2d->CreateDCRenderTarget(&props, m_rt.GetAddressOf()))) return false;
        m_rt->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        return true;
    }

    bool makeLayout(const wchar_t* text, int px, float width, float height,
                    bool alignRight, bool alignCenter, bool trim, DWRITE_FONT_WEIGHT weight,
                    bool wrap, Microsoft::WRL::ComPtr<IDWriteTextLayout>& layout) {
        IDWriteTextFormat* format = cachedFormat(px, weight, alignRight, alignCenter, trim, wrap);
        if (!format) return false;
        const UINT32 len = static_cast<UINT32>(wcslen(text));
        return SUCCEEDED(m_dwrite->CreateTextLayout(
            text, len, format, width, height, layout.GetAddressOf()));
    }

    bool paintLayout(HDC dc, const RECT& bounds, IDWriteTextLayout* layout, COLORREF color) {
        RECT bind = bounds;
        if (FAILED(m_rt->BindDC(dc, &bind))) return false;
        m_rt->BeginDraw();
        m_rt->SetTransform(D2D1::Matrix3x2F::Identity());
        Microsoft::WRL::ComPtr<ID2D1SolidColorBrush> brush;
        const D2D1_COLOR_F d2d = D2D1::ColorF(
            GetRValue(color) / 255.0f, GetGValue(color) / 255.0f, GetBValue(color) / 255.0f, 1.0f);
        if (FAILED(m_rt->CreateSolidColorBrush(d2d, brush.GetAddressOf()))) {
            m_rt->EndDraw();
            return false;
        }
        m_rt->DrawTextLayout(D2D1::Point2F(0.0f, 0.0f), layout, brush.Get(),
                             D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        const HRESULT hr = m_rt->EndDraw();
        if (hr == D2DERR_RECREATE_TARGET) {
            m_rt.Reset();
            m_ready = false;
            return false;
        }
        return SUCCEEDED(hr);
    }

    IDWriteTextFormat* cachedFormat(int px, DWRITE_FONT_WEIGHT weight, bool alignRight,
                                    bool alignCenter, bool trim, bool wrap) {
        const uint64_t key = (static_cast<uint64_t>(px) & 0xFFFFu) |
                             (static_cast<uint64_t>(weight) << 16) |
                             (alignRight ? 1ull << 32 : 0) |
                             (alignCenter ? 1ull << 33 : 0) |
                             (trim ? 1ull << 34 : 0) |
                             (wrap ? 1ull << 35 : 0);
        auto it = m_formats.find(key);
        if (it != m_formats.end()) return it->second.Get();
        Microsoft::WRL::ComPtr<IDWriteTextFormat> format;
        if (FAILED(m_dwrite->CreateTextFormat(
                L"HarmonyOS Sans SC", nullptr, weight, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, static_cast<float>(px), L"zh-CN",
                format.GetAddressOf()))) {
            return nullptr;
        }
        format->SetWordWrapping(wrap ? DWRITE_WORD_WRAPPING_WRAP : DWRITE_WORD_WRAPPING_NO_WRAP);
        format->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        if (alignCenter) format->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        else if (alignRight) format->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
        else format->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        if (trim) {
            DWRITE_TRIMMING trimming{DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0};
            Microsoft::WRL::ComPtr<IDWriteInlineObject> sign;
            if (SUCCEEDED(m_dwrite->CreateEllipsisTrimmingSign(format.Get(), sign.GetAddressOf()))) {
                format->SetTrimming(&trimming, sign.Get());
            }
        }
        IDWriteTextFormat* raw = format.Get();
        m_formats.emplace(key, std::move(format));
        return raw;
    }

    bool m_ready = false;
    Microsoft::WRL::ComPtr<IDWriteFactory> m_dwrite;
    Microsoft::WRL::ComPtr<ID2D1Factory> m_d2d;
    Microsoft::WRL::ComPtr<ID2D1DCRenderTarget> m_rt;
    std::unordered_map<uint64_t, Microsoft::WRL::ComPtr<IDWriteTextFormat>> m_formats;
};

inline UiTextDraw& uiText() {
    static UiTextDraw draw;
    return draw;
}

#endif
