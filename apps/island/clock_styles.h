// The clock faces of the island: a small one for the closed pill and a big one
// for the open island. Classic (0) is drawn by the island itself.
#pragma once
#include <windows.h>
#include <d2d1.h>
#include <dwrite.h>
#include <wrl/client.h>
#include <algorithm>
#include <cmath>
#include <initializer_list>
#include <string>
#include <unordered_map>

namespace clockface {

using Microsoft::WRL::ComPtr;

enum Style {
    kClassic = 0, kSplit, kSideDay, kShadow, kOrbit, kSunMoon, kDots,
    kFlip, kWeek, kAurora, kHollow, kRuler, kDuo,
    kStyleCount
};

inline const wchar_t* Name(int style) {
    static const wchar_t* const names[] = {L"Classic",    L"Split time",  L"Side day",   L"Shadow number",
                                           L"Orbit dial", L"Sun and moon", L"Dot matrix",
                                           L"Flip cards", L"Week row",    L"Aurora",     L"Hollow hour",
                                           L"Minute ruler", L"Light and bold"};
    return names[style < 0 || style >= kStyleCount ? 0 : style];
}

struct Time {
    SYSTEMTIME local{};
    std::wstring hour;    // as the user's clock shows it
    std::wstring minute;  // two digits
    std::wstring suffix;  // AM / PM, empty on a 24 hour clock
};

// Splits an already formatted time, so 12/24 hour and the locale are followed.
inline Time Parse(const std::wstring& shown, const SYSTEMTIME& local) {
    Time t;
    t.local = local;
    size_t i = 0;
    while (i < shown.size() && !iswdigit(shown[i])) ++i;
    const size_t before = i;
    while (i < shown.size() && iswdigit(shown[i])) t.hour += shown[i++];
    if (i < shown.size()) ++i;  // the separator
    while (i < shown.size() && iswdigit(shown[i]) && t.minute.size() < 2) t.minute += shown[i++];
    while (i < shown.size() && (iswdigit(shown[i]) || shown[i] == L':' || shown[i] == L'.')) ++i;
    std::wstring rest = shown.substr(i);
    if (rest.find_first_not_of(L' ') == std::wstring::npos) rest = shown.substr(0, before);
    for (wchar_t c : rest) {
        if (c != L' ' && c != 0x200E && c != 0x200F) t.suffix += c;
    }
    if (t.hour.empty()) t.hour = std::to_wstring(local.wHour);
    if (t.minute.size() < 2) t.minute = (local.wMinute < 10 ? L"0" : L"") + std::to_wstring(local.wMinute);
    return t;
}

class Painter {
public:
    // `target` is null while only measuring.
    Painter(IDWriteFactory* write, ID2D1RenderTarget* target, ID2D1Factory* d2d,
            D2D1_COLOR_F ink, float opacity)
        : write_(write), target_(target), d2d_(d2d), ink_(ink), opacity_(opacity) {
        if (target_) target_->CreateSolidColorBrush(ink, &brush_);
    }

    // Width of the small face, in the pill's own units.
    float Width(int style, const Time& t) {
        switch (style) {
            case kSplit: {
                Text hour = Make(Two(t.hour), kMain, 25, DWRITE_FONT_WEIGHT_BOLD);
                Text minute = Make(L"00", kMain, 12.5f, DWRITE_FONT_WEIGHT_BOLD);
                Text day = Make(Day(t.local, L"ddd"), kMain, 8.5f, DWRITE_FONT_WEIGHT_NORMAL);
                return hour.w + 4 + std::max(minute.w, day.w);
            }
            case kSideDay:
                return 13 + 4 + Make(t.hour + L":00", kNarrow, 22, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                     DWRITE_FONT_STRETCH_CONDENSED).w;
            case kShadow:
                return std::max({Make(L"00", kMain, 34, DWRITE_FONT_WEIGHT_BOLD).w,
                                 Make(Day(t.local, L"dddd"), kScript, 9.5f, DWRITE_FONT_WEIGHT_NORMAL).w,
                                 Make(L"00:00", kMain, 15, DWRITE_FONT_WEIGHT_SEMI_BOLD).w}) + 2;
            case kOrbit:
                return 24 + 6 + Make(t.hour + L":00", kMain, 13.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD).w;
            case kSunMoon:
                return std::max(48.0f, Make(Line(t), kMain, 10.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD).w);
            case kDots:
                return DotsWidth(t, kDotPitch);
            case kFlip:
                return FlipWidth(17) * 2 + 3;
            case kWeek:
                return std::max(6 * 6.5f + 8, Digits(t.hour + L":00", 16, DWRITE_FONT_WEIGHT_SEMI_BOLD).w);
            case kAurora:
                return Digits(t.hour + L":00", 21, DWRITE_FONT_WEIGHT_BOLD).w;
            case kHollow:
                return Digits(t.hour, 24, DWRITE_FONT_WEIGHT_BOLD).w + 3 + Digits(L"00", 24, DWRITE_FONT_WEIGHT_BOLD).w;
            case kRuler:
                return std::max(50.0f, Digits(t.hour + L":00", 15, DWRITE_FONT_WEIGHT_SEMI_BOLD).w);
            case kDuo:
                return Digits(t.hour, 22, DWRITE_FONT_WEIGHT_LIGHT).w + 10 + Digits(L"00", 22, DWRITE_FONT_WEIGHT_BOLD).w;
            default:
                return 0;
        }
    }

    // The small face, `left` to `left + Width`, centred on `cy`; 30 units tall.
    void Small(int style, const Time& t, float left, float cy) {
        const float w = Width(style, t);
        switch (style) {
            case kSplit: {
                Text hour = Make(Two(t.hour), kMain, 25, DWRITE_FONT_WEIGHT_BOLD);
                Draw(hour, left, cy - hour.h * 0.5f, ink_, 1.0f);
                const float x = left + hour.w + 4;
                Draw(Make(t.minute, kMain, 12.5f, DWRITE_FONT_WEIGHT_BOLD), x, cy - 13.0f, ink_, 1.0f);
                Draw(Make(Day(t.local, L"ddd"), kMain, 8.5f, DWRITE_FONT_WEIGHT_NORMAL), x, cy + 2.0f, ink_, 0.6f);
                break;
            }
            case kSideDay: {
                SideWord(Day(t.local, L"ddd"), left + 6.5f, cy, 9.0f);
                Text time = Make(t.hour + L":" + t.minute, kNarrow, 22, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                 DWRITE_FONT_STRETCH_CONDENSED);
                Draw(time, left + 17, cy - time.h * 0.5f, ink_, 1.0f);
                break;
            }
            case kShadow: {
                const float mid = left + w * 0.5f;
                Center(Make(std::to_wstring(t.local.wDay), kMain, 34, DWRITE_FONT_WEIGHT_BOLD), mid, cy, ink_, 0.24f);
                Center(Make(Day(t.local, L"dddd"), kScript, 9.5f, DWRITE_FONT_WEIGHT_NORMAL), mid, cy - 7.5f, Gold(), 1.0f);
                Center(Make(Two(t.hour) + L":" + t.minute, kMain, 15, DWRITE_FONT_WEIGHT_SEMI_BOLD), mid, cy + 5.5f, ink_, 1.0f);
                break;
            }
            case kOrbit: {
                Dial(t, left + 12, cy, 11.0f);
                Text time = Make(t.hour + L":" + t.minute, kMain, 13.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD);
                Draw(time, left + 30, cy - time.h * 0.5f, ink_, 1.0f);
                break;
            }
            case kSunMoon: {
                const float mid = left + w * 0.5f;
                Sky(t, mid, cy - 1.0f, 22.0f, 11.0f, 2.8f);
                Center(Make(Line(t), kMain, 10.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD), mid, cy + 8.0f, ink_, 1.0f);
                break;
            }
            case kDots:
                Dots(t, left, cy - kDotPitch * 2.5f, kDotPitch, 1.6f);
                break;
            case kFlip: {
                const float card = FlipWidth(17);
                Flip(Two(t.hour), L"", left, cy, card, 25, 17);
                Flip(t.minute, L"", left + card + 3, cy, card, 25, 17);
                break;
            }
            case kWeek: {
                const float mid = left + w * 0.5f;
                Middle(Digits(t.hour + L":" + t.minute, 16, DWRITE_FONT_WEIGHT_SEMI_BOLD), mid, cy - 3.5f, ink_, 1.0f);
                WeekDots(t, mid, cy + 9.5f);
                break;
            }
            case kAurora: {
                Text time = Digits(t.hour + L":" + t.minute, 21, DWRITE_FONT_WEIGHT_BOLD);
                Colours(time, left + w * 0.5f, cy, Sky3(t));
                break;
            }
            case kHollow: {
                Text hour = Digits(t.hour, 24, DWRITE_FONT_WEIGHT_BOLD);
                Outline(t.hour, hour, left, cy, 1.15f);
                Text minute = Digits(t.minute, 24, DWRITE_FONT_WEIGHT_BOLD);
                Middle(minute, left + w - minute.w * 0.5f, cy, ink_, 1.0f);
                break;
            }
            case kRuler: {
                const float mid = left + w * 0.5f;
                Middle(Digits(t.hour + L":" + t.minute, 15, DWRITE_FONT_WEIGHT_SEMI_BOLD), mid, cy - 5.0f, ink_, 1.0f);
                Ruler(t, mid, cy + 5.0f, 24.0f, 3.4f, 1.0f, false);
                break;
            }
            case kDuo: {
                Text hour = Digits(t.hour, 22, DWRITE_FONT_WEIGHT_LIGHT);
                Text minute = Digits(t.minute, 22, DWRITE_FONT_WEIGHT_BOLD);
                Middle(hour, left + hour.w * 0.5f, cy, ink_, 1.0f);
                Bar(left + hour.w + 5, cy, 2.0f, 16.0f);
                Middle(minute, left + w - minute.w * 0.5f, cy, ink_, 1.0f);
                break;
            }
            default:
                break;
        }
    }

    // The big face for the open island, centred on (cx, cy), about 100 tall.
    void Big(int style, const Time& t, float cx, float cy) {
        const std::wstring date = Day(t.local, L"dddd, MMMM d");
        switch (style) {
            case kSplit: {
                Text hour = Make(Two(t.hour), kMain, 78, DWRITE_FONT_WEIGHT_BOLD);
                Text minute = Make(t.minute, kMain, 33, DWRITE_FONT_WEIGHT_BOLD);
                const std::wstring secs = (t.local.wSecond < 10 ? L"0" : L"") + std::to_wstring(t.local.wSecond);
                Text second = Make(secs, kMain, 30, DWRITE_FONT_WEIGHT_LIGHT);
                const float left = cx - hour.w * 0.5f;
                Draw(hour, left, cy - hour.h * 0.5f, ink_, 1.0f);
                const float x = left + hour.w + 10;
                Draw(minute, x, cy - 38, ink_, 1.0f);
                Draw(second, x, cy - 2, ink_, 0.55f);
                Right(Make(Day(t.local, L"ddd") + L", " + std::to_wstring(t.local.wDay), kMain, 15, DWRITE_FONT_WEIGHT_BOLD), left - 12, cy - 18, ink_, 1.0f);
                Right(Make(Day(t.local, L"MMMM"), kMain, 12, DWRITE_FONT_WEIGHT_NORMAL), left - 12, cy + 4, ink_, 0.6f);
                break;
            }
            case kSideDay: {
                Text time = Make(t.hour + L":" + t.minute, kNarrow, 76, DWRITE_FONT_WEIGHT_SEMI_BOLD,
                                 DWRITE_FONT_STRETCH_CONDENSED);
                Text number = Make(std::to_wstring(t.local.wDay), kMain, 26, DWRITE_FONT_WEIGHT_LIGHT,
                                   DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC);
                Text month = Make(Day(t.local, L"MMM"), kMain, 17, DWRITE_FONT_WEIGHT_BOLD);
                const float side = std::max(number.w, month.w);
                const float left = cx - (30 + 16 + time.w + 14 + side) * 0.5f;
                SideWord(Day(t.local, L"ddd"), left + 15, cy, 27.0f);
                Draw(time, left + 46, cy - time.h * 0.5f, ink_, 1.0f);
                const float x = left + 46 + time.w + 14;
                Draw(number, x, cy - 30, ink_, 0.5f);
                Draw(month, x, cy + 4, ink_, 1.0f);
                break;
            }
            case kShadow: {
                Center(Make(std::to_wstring(t.local.wDay), kMain, 104, DWRITE_FONT_WEIGHT_BOLD), cx, cy - 2, ink_, 0.14f);
                Center(Make(Day(t.local, L"dddd"), kScript, 24, DWRITE_FONT_WEIGHT_NORMAL), cx, cy - 27, Gold(), 1.0f);
                Center(Make(Two(t.hour) + L":" + t.minute, kMain, 46, DWRITE_FONT_WEIGHT_SEMI_BOLD), cx, cy + 14, ink_, 1.0f);
                break;
            }
            case kOrbit: {
                Text time = Make(t.hour + L":" + t.minute, kMain, 46, DWRITE_FONT_WEIGHT_SEMI_BOLD);
                Text day = Make(date, kMain, 13.5f, DWRITE_FONT_WEIGHT_NORMAL);
                const float left = cx - (76 + 18 + std::max(time.w, day.w)) * 0.5f;
                Dial(t, left + 38, cy, 36.0f);
                Draw(time, left + 94, cy - 40, ink_, 1.0f);
                Draw(day, left + 96, cy + 20, ink_, 0.65f);
                break;
            }
            case kSunMoon: {
                Sky(t, cx, cy - 6.0f, 92.0f, 40.0f, 8.0f);
                Center(Make(Line(t), kMain, 30, DWRITE_FONT_WEIGHT_SEMI_BOLD), cx, cy + 8, ink_, 1.0f);
                Center(Make(date, kMain, 13, DWRITE_FONT_WEIGHT_NORMAL), cx, cy + 36, ink_, 0.65f);
                break;
            }
            case kDots: {
                const float pitch = 12.0f;
                Dots(t, cx - DotsWidth(t, pitch) * 0.5f, cy - 40.0f, pitch, 4.6f);
                Center(Make(date, kMain, 13.5f, DWRITE_FONT_WEIGHT_NORMAL), cx, cy + 36, ink_, 0.65f);
                break;
            }
            case kFlip: {
                constexpr float kCard = 84, kTall = 76;
                Flip(Two(t.hour), t.suffix, cx - kCard - 3.5f, cy - 13, kCard, kTall, 60);
                Flip(t.minute, L"", cx + 3.5f, cy - 13, kCard, kTall, 60);
                Center(Make(date, kMain, 13.5f, DWRITE_FONT_WEIGHT_NORMAL), cx, cy + 42, ink_, 0.65f);
                break;
            }
            case kWeek: {
                Middle(Digits(Line(t), 48, DWRITE_FONT_WEIGHT_SEMI_BOLD), cx, cy - 24, ink_, 1.0f);
                WeekRow(t, cx, cy + 17);
                break;
            }
            case kAurora: {
                const D2D1_COLOR_F* sky = Sky3(t);
                Glow(cx, cy - 10, 150, 58, sky[1], 0.20f);
                Colours(Digits(t.hour + L":" + t.minute, 76, DWRITE_FONT_WEIGHT_BOLD), cx, cy - 10, sky);
                Center(Make(date, kMain, 13.5f, DWRITE_FONT_WEIGHT_NORMAL), cx, cy + 40, ink_, 0.65f);
                break;
            }
            case kHollow: {
                Text hour = Digits(t.hour, 82, DWRITE_FONT_WEIGHT_BOLD);
                Text minute = Digits(t.minute, 82, DWRITE_FONT_WEIGHT_BOLD);
                const float left = cx - (hour.w + 10 + minute.w) * 0.5f;
                Outline(t.hour, hour, left, cy - 11, 2.2f);
                Middle(minute, left + hour.w + 10 + minute.w * 0.5f, cy - 11, ink_, 1.0f);
                Center(Make(date, kMain, 13.5f, DWRITE_FONT_WEIGHT_NORMAL), cx, cy + 41, ink_, 0.65f);
                break;
            }
            case kRuler: {
                Center(Make(date, kMain, 12.5f, DWRITE_FONT_WEIGHT_NORMAL), cx, cy - 45, ink_, 0.65f);
                Middle(Digits(Line(t), 48, DWRITE_FONT_WEIGHT_SEMI_BOLD), cx, cy - 13, ink_, 1.0f);
                Ruler(t, cx, cy + 16, 136, 9.0f, 1.9f, true);
                break;
            }
            case kDuo: {
                Text hour = Digits(t.hour, 78, DWRITE_FONT_WEIGHT_LIGHT);
                Text minute = Digits(t.minute, 78, DWRITE_FONT_WEIGHT_BOLD);
                const float left = cx - (hour.w + 30 + minute.w) * 0.5f;
                Middle(hour, left + hour.w * 0.5f, cy - 11, ink_, 1.0f);
                Bar(left + hour.w + 15, cy - 11, 4.5f, 56);
                Middle(minute, left + hour.w + 30 + minute.w * 0.5f, cy - 11, ink_, 1.0f);
                Center(Make(date, kMain, 13.5f, DWRITE_FONT_WEIGHT_NORMAL), cx, cy + 41, ink_, 0.65f);
                break;
            }
            default:
                break;
        }
    }

private:
    static constexpr float kDotPitch = 4.2f;
    static constexpr const wchar_t* kMain = L"Segoe UI Variable Display";
    static constexpr const wchar_t* kNarrow = L"Bahnschrift";
    static constexpr const wchar_t* kScript = L"Segoe Script";

    struct Text {
        ComPtr<IDWriteTextLayout> layout;
        float w = 0, h = 0;
        float middle = 0;  // from the top to half the height of a digit
    };

    // Whether the island is dark, which the light text tells.
    bool Dark() const { return ink_.r * 0.299f + ink_.g * 0.587f + ink_.b * 0.114f > 0.5f; }
    D2D1_COLOR_F Pick(UINT32 dark, UINT32 light) const { return D2D1::ColorF(Dark() ? dark : light); }
    D2D1_COLOR_F Gold() const { return Pick(0xf2b231, 0xa86a00); }

    static std::wstring Two(const std::wstring& s) { return s.size() < 2 ? L"0" + s : s; }

    static std::wstring Line(const Time& t) {
        return t.hour + L":" + t.minute + (t.suffix.empty() ? L"" : L" " + t.suffix);
    }

    static std::wstring Day(const SYSTEMTIME& local, const wchar_t* pattern) {
        wchar_t out[96]{};
        if (GetDateFormatEx(LOCALE_NAME_USER_DEFAULT, 0, &local, pattern, out, 96, nullptr) <= 0) return L"";
        std::wstring s = out;
        // Short names read as capitals on a clock face.
        if (wcslen(pattern) <= 3) CharUpperBuffW(s.data(), static_cast<DWORD>(s.size()));
        return s;
    }

    Text Make(const std::wstring& s, const wchar_t* family, float size, DWRITE_FONT_WEIGHT weight,
              DWRITE_FONT_STRETCH stretch = DWRITE_FONT_STRETCH_NORMAL,
              DWRITE_FONT_STYLE style = DWRITE_FONT_STYLE_NORMAL) {
        // The clock is drawn with every frame while music plays, but its text
        // changes once a minute: keep what was laid out.
        static thread_local std::unordered_map<std::wstring, Text> kept;
        std::wstring key = s + L'\n' + family;
        for (int part : {static_cast<int>(size * 100.0f), static_cast<int>(weight), static_cast<int>(stretch),
                         static_cast<int>(style)}) {
            key += L'\n' + std::to_wstring(part);
        }
        if (const auto found = kept.find(key); found != kept.end()) return found->second;
        Text out;
        ComPtr<IDWriteTextFormat> format;
        if (FAILED(write_->CreateTextFormat(family, nullptr, weight, style, stretch, size, L"", &format))) return out;
        format->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if (FAILED(write_->CreateTextLayout(s.c_str(), static_cast<UINT32>(s.size()), format.Get(),
                                            2000.0f, 300.0f, &out.layout))) return out;
        DWRITE_TEXT_METRICS m{};
        out.layout->GetMetrics(&m);
        out.w = m.widthIncludingTrailingWhitespace;
        out.h = m.height;
        DWRITE_LINE_METRICS line{};
        UINT32 lines = 0;
        out.layout->GetLineMetrics(&line, 1, &lines);
        out.middle = line.baseline - size * 0.355f;
        if (kept.size() > 64) kept.clear();
        kept.emplace(std::move(key), out);
        return out;
    }
    Text Digits(const std::wstring& s, float size, DWRITE_FONT_WEIGHT weight) { return Make(s, kMain, size, weight); }

    ID2D1SolidColorBrush* Paint(D2D1_COLOR_F color, float alpha) {
        brush_->SetColor(color);
        brush_->SetOpacity(alpha * opacity_);
        return brush_.Get();
    }

    void Draw(const Text& t, float x, float y, D2D1_COLOR_F color, float alpha) {
        if (target_ && brush_ && t.layout)
            target_->DrawTextLayout(D2D1::Point2F(x, y), t.layout.Get(), Paint(color, alpha),
                                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
    }
    void Center(const Text& t, float cx, float cy, D2D1_COLOR_F color, float alpha) {
        Draw(t, cx - t.w * 0.5f, cy - t.h * 0.5f, color, alpha);
    }
    // Centred on the digits themselves rather than on the line they are in.
    void Middle(const Text& t, float cx, float cy, D2D1_COLOR_F color, float alpha) {
        Draw(t, cx - t.w * 0.5f, cy - t.middle, color, alpha);
    }
    void Right(const Text& t, float right, float cy, D2D1_COLOR_F color, float alpha) {
        Draw(t, right - t.w, cy - t.h * 0.5f, color, alpha);
    }

    // The weekday on its side, in a blue to violet fade.
    void SideWord(const std::wstring& word, float cx, float cy, float size) {
        if (!target_) return;
        const Text t = Make(word, kMain, size, DWRITE_FONT_WEIGHT_BOLD);
        if (!t.layout) return;
        const D2D1_GRADIENT_STOP stops[] = {{0.0f, Pick(0x5ec8ff, 0x0b7fc4)}, {1.0f, Pick(0xd77cff, 0x9a3fd0)}};
        ComPtr<ID2D1GradientStopCollection> collection;
        ComPtr<ID2D1LinearGradientBrush> fade;
        if (FAILED(target_->CreateGradientStopCollection(stops, 2, &collection))) return;
        const float x = cx - t.w * 0.5f, y = cy - t.h * 0.5f;
        if (FAILED(target_->CreateLinearGradientBrush(
                D2D1::LinearGradientBrushProperties(D2D1::Point2F(x, y), D2D1::Point2F(x + t.w, y)),
                collection.Get(), &fade))) return;
        fade->SetOpacity(opacity_);
        D2D1_MATRIX_3X2_F before;
        target_->GetTransform(&before);
        target_->SetTransform(D2D1::Matrix3x2F::Rotation(-90.0f, D2D1::Point2F(cx, cy)) * before);
        target_->DrawTextLayout(D2D1::Point2F(x, y), t.layout.Get(), fade.Get(), D2D1_DRAW_TEXT_OPTIONS_NONE);
        target_->SetTransform(before);
    }

    static D2D1_POINT_2F OnCircle(float cx, float cy, float r, float turns) {
        const float a = turns * 6.2831853f - 1.5707963f;
        return D2D1::Point2F(cx + std::cos(a) * r, cy + std::sin(a) * r);
    }

    ComPtr<ID2D1StrokeStyle> Round(float dash = 0.0f) {
        ComPtr<ID2D1StrokeStyle> style;
        if (!d2d_) return style;
        D2D1_STROKE_STYLE_PROPERTIES p = D2D1::StrokeStyleProperties(
            D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND, 10.0f,
            dash > 0.0f ? D2D1_DASH_STYLE_CUSTOM : D2D1_DASH_STYLE_SOLID);
        const float dashes[] = {0.1f, dash};
        d2d_->CreateStrokeStyle(p, dash > 0.0f ? dashes : nullptr, dash > 0.0f ? 2 : 0, &style);
        return style;
    }

    void Arc(D2D1_POINT_2F from, D2D1_POINT_2F to, float rx, float ry, bool large, float width,
             D2D1_COLOR_F color, float alpha, float dash = 0.0f) {
        ComPtr<ID2D1PathGeometry> path;
        ComPtr<ID2D1GeometrySink> sink;
        if (!d2d_ || FAILED(d2d_->CreatePathGeometry(&path)) || FAILED(path->Open(&sink))) return;
        sink->BeginFigure(from, D2D1_FIGURE_BEGIN_HOLLOW);
        sink->AddArc(D2D1::ArcSegment(to, D2D1::SizeF(rx, ry), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                      large ? D2D1_ARC_SIZE_LARGE : D2D1_ARC_SIZE_SMALL));
        sink->EndFigure(D2D1_FIGURE_END_OPEN);
        sink->Close();
        const auto stroke = Round(dash);
        target_->DrawGeometry(path.Get(), Paint(color, alpha), width, stroke.Get());
    }

    // A ring that fills through the hour, with the two hands.
    void Dial(const Time& t, float cx, float cy, float r) {
        if (!target_ || !brush_) return;
        const float width = r * 0.17f;
        target_->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(cx, cy), r, r), Paint(ink_, 0.16f), width);
        const float part = (t.local.wMinute + t.local.wSecond / 60.0f) / 60.0f;
        if (part > 0.004f) {
            Arc(OnCircle(cx, cy, r, 0), OnCircle(cx, cy, r, part), r, r, part > 0.5f, width,
                D2D1::ColorF(0xffb457), 1.0f);
        }
        const auto stroke = Round();
        const float hours = ((t.local.wHour % 12) + t.local.wMinute / 60.0f) / 12.0f;
        const D2D1_POINT_2F mid = D2D1::Point2F(cx, cy);
        target_->DrawLine(mid, OnCircle(cx, cy, r * 0.42f, hours), Paint(ink_, 1.0f), width, stroke.Get());
        target_->DrawLine(mid, OnCircle(cx, cy, r * 0.66f, part), Paint(ink_, 0.85f), width * 0.65f, stroke.Get());
    }

    // A dotted arc with the sun by day and the moon by night, where it is in
    // its twelve hours. `base` is the horizon, `rx` half the width.
    void Sky(const Time& t, float cx, float base, float rx, float ry, float body) {
        if (!target_ || !brush_) return;
        const float now = t.local.wHour + t.local.wMinute / 60.0f;
        const bool day = now >= 6.0f && now < 18.0f;
        const float part = day ? (now - 6.0f) / 12.0f : std::fmod(now - 18.0f + 24.0f, 24.0f) / 12.0f;
        Arc(D2D1::Point2F(cx - rx, base), D2D1::Point2F(cx + rx, base), rx, ry, false, body * 0.5f,
            ink_, 0.55f, 2.6f);
        const float a = 3.1415927f * (1.0f - part);
        const D2D1_POINT_2F at = D2D1::Point2F(cx + std::cos(a) * rx, base - std::sin(a) * ry);
        if (day) {
            target_->FillEllipse(D2D1::Ellipse(at, body * 1.7f, body * 1.7f), Paint(Pick(0xffc861, 0xf0a020), 0.22f));
            target_->FillEllipse(D2D1::Ellipse(at, body, body), Paint(Pick(0xffc861, 0xf0a020), 1.0f));
            return;
        }
        // A crescent: a disc with another cut out of its upper right.
        ComPtr<ID2D1EllipseGeometry> full, bite;
        ComPtr<ID2D1PathGeometry> path;
        ComPtr<ID2D1GeometrySink> sink;
        if (!d2d_ || FAILED(d2d_->CreateEllipseGeometry(D2D1::Ellipse(at, body * 1.15f, body * 1.15f), &full)) ||
            FAILED(d2d_->CreateEllipseGeometry(D2D1::Ellipse(D2D1::Point2F(at.x + body * 0.75f, at.y - body * 0.5f),
                                                             body, body), &bite)) ||
            FAILED(d2d_->CreatePathGeometry(&path)) || FAILED(path->Open(&sink))) return;
        full->CombineWithGeometry(bite.Get(), D2D1_COMBINE_MODE_EXCLUDE, nullptr, sink.Get());
        sink->Close();
        target_->FillGeometry(path.Get(), Paint(Pick(0xcfd8ff, 0x5a6ac0), 1.0f));
    }

    ComPtr<ID2D1LinearGradientBrush> Fade(D2D1_POINT_2F from, D2D1_POINT_2F to,
                                          std::initializer_list<D2D1_COLOR_F> colours) {
        D2D1_GRADIENT_STOP stops[4];
        UINT32 count = 0;
        for (const auto& colour : colours) {
            stops[count] = {static_cast<float>(count) / std::max<size_t>(colours.size() - 1, 1), colour};
            if (++count == 4) break;
        }
        ComPtr<ID2D1GradientStopCollection> collection;
        ComPtr<ID2D1LinearGradientBrush> brush;
        if (target_ && SUCCEEDED(target_->CreateGradientStopCollection(stops, count, &collection)) &&
            SUCCEEDED(target_->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties(from, to),
                                                         collection.Get(), &brush))) {
            brush->SetOpacity(opacity_);
        }
        return brush;
    }
    static D2D1_COLOR_F Clear(D2D1_COLOR_F c, float alpha) {
        c.a = alpha;
        return c;
    }

    float FlipWidth(float size) { return Digits(L"00", size, DWRITE_FONT_WEIGHT_SEMI_BOLD).w + size * 0.44f; }

    // One card of a flip clock: two leaves that meet at a hinge.
    void Flip(const std::wstring& digits, const std::wstring& corner, float left, float cy, float w, float h, float size) {
        if (!target_ || !brush_) return;
        const D2D1_RECT_F box = D2D1::RectF(left, cy - h * 0.5f, left + w, cy + h * 0.5f);
        const float round = h * 0.2f;
        const bool dark = Dark();
        const D2D1_POINT_2F top = D2D1::Point2F(0, box.top), bottom = D2D1::Point2F(0, box.bottom);
        const auto card = D2D1::RoundedRect(box, round, round);
        if (const auto body = Fade(top, bottom, {Clear(ink_, dark ? 0.25f : 0.07f), Clear(ink_, dark ? 0.15f : 0.12f)}))
            target_->FillRoundedRectangle(card, body.Get());
        // The upper leaf leans back and catches a little light.
        target_->PushAxisAlignedClip(D2D1::RectF(box.left, box.top, box.right, cy), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        if (const auto leaf = Fade(top, D2D1::Point2F(0, cy), {Clear(D2D1::ColorF(D2D1::ColorF::White), dark ? 0.02f : 0.5f),
                                                                Clear(D2D1::ColorF(D2D1::ColorF::White), dark ? 0.07f : 0.1f)}))
            target_->FillRoundedRectangle(card, leaf.Get());
        target_->PopAxisAlignedClip();
        Middle(Digits(digits, size, DWRITE_FONT_WEIGHT_SEMI_BOLD), left + w * 0.5f, cy, ink_, 1.0f);
        const float seam = std::max(0.9f, h * 0.02f);
        target_->FillRectangle(D2D1::RectF(box.left, cy - seam * 0.5f, box.right, cy + seam * 0.5f),
                               Paint(D2D1::ColorF(dark ? 0x000000 : 0xffffff), dark ? 0.62f : 0.85f));
        if (!corner.empty()) {
            const Text small = Make(corner, kMain, 8.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            Draw(small, box.left + 7, box.bottom - small.h - 2, ink_, 0.6f);
        }
    }

    // Today's place in the week, counted from the day it starts on here.
    static int WeekPlace(const SYSTEMTIME& local) {
        DWORD first = 0;  // 0 is Monday
        GetLocaleInfoEx(LOCALE_NAME_USER_DEFAULT, LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER,
                        reinterpret_cast<LPWSTR>(&first), sizeof(first) / sizeof(wchar_t));
        return (local.wDayOfWeek + 13 - static_cast<int>(std::min<DWORD>(first, 6))) % 7;
    }

    void WeekDots(const Time& t, float cx, float y) {
        if (!target_ || !brush_) return;
        const int today = WeekPlace(t.local);
        float x = cx - (6 * 6.5f + 4) * 0.5f;
        for (int i = 0; i < 7; ++i) {
            const float half = i == today ? 3.8f : 1.5f;
            const D2D1_RECT_F dot = D2D1::RectF(x - half, y - 1.5f, x + half, y + 1.5f);
            target_->FillRoundedRectangle(D2D1::RoundedRect(dot, 1.5f, 1.5f),
                                          i == today ? Paint(Coral(), 1.0f) : Paint(ink_, i < today ? 0.5f : 0.24f));
            x += i == today || i + 1 == today ? 8.5f : 6.5f;
        }
    }

    // The seven days of this week, with today in a filled circle.
    void WeekRow(const Time& t, float cx, float y) {
        if (!target_ || !brush_) return;
        const int today = WeekPlace(t.local);
        FILETIME file{};
        SystemTimeToFileTime(&t.local, &file);
        ULARGE_INTEGER ticks{{file.dwLowDateTime, file.dwHighDateTime}};
        constexpr ULONGLONG kDay = 864000000000ULL;
        for (int i = 0; i < 7; ++i) {
            ULARGE_INTEGER then;
            then.QuadPart = ticks.QuadPart + kDay * i - kDay * today;
            file = {then.LowPart, then.HighPart};
            SYSTEMTIME day{};
            FileTimeToSystemTime(&file, &day);
            const float x = cx + (i - 3) * 33.0f;
            const std::wstring name = Day(day, L"ddd");
            Center(Make(name.substr(0, 1), kMain, 10.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD), x, y,
                   i == today ? Coral() : ink_, i == today ? 1.0f : 0.5f);
            if (i == today)
                target_->FillEllipse(D2D1::Ellipse(D2D1::Point2F(x, y + 22), 12.5f, 12.5f), Paint(Coral(), 1.0f));
            Middle(Digits(std::to_wstring(day.wDay), 13, i == today ? DWRITE_FONT_WEIGHT_BOLD : DWRITE_FONT_WEIGHT_NORMAL), x, y + 22,
                   i == today ? D2D1::ColorF(Dark() ? 0x1a0c08 : 0xffffff) : ink_, i == today ? 1.0f : i < today ? 0.5f : 0.85f);
        }
    }
    D2D1_COLOR_F Coral() const { return Pick(0xff8a66, 0xd9432a); }

    // The colours of the sky at this hour.
    const D2D1_COLOR_F* Sky3(const Time& t) {
        static constexpr UINT32 kHues[2][4][3] = {
            {{0xff9aa2, 0xffb27a, 0xffdf91}, {0x62b6ff, 0x74dcf2, 0xa6f0d0}, {0xffa06b, 0xff7fae, 0xb48bff}, {0x8fa5ff, 0xb9a0ff, 0x7fe3ea}},
            {{0xd63f63, 0xdb5f2c, 0xb87400}, {0x1763cf, 0x0a84b0, 0x0b8a69}, {0xd4541c, 0xc8327c, 0x7440d6}, {0x3b4fd0, 0x7544c8, 0x0c8292}}};
        const int hour = t.local.wHour;
        const int part = hour >= 5 && hour < 9 ? 0 : hour >= 9 && hour < 17 ? 1 : hour >= 17 && hour < 20 ? 2 : 3;
        for (int i = 0; i < 3; ++i) sky_[i] = D2D1::ColorF(kHues[Dark() ? 0 : 1][part][i]);
        return sky_;
    }

    void Colours(const Text& t, float cx, float cy, const D2D1_COLOR_F* c) {
        if (!target_ || !t.layout) return;
        const float x = cx - t.w * 0.5f;
        if (const auto brush = Fade(D2D1::Point2F(x, cy - t.h * 0.3f), D2D1::Point2F(x + t.w, cy + t.h * 0.3f), {c[0], c[1], c[2]}))
            target_->DrawTextLayout(D2D1::Point2F(x, cy - t.middle), t.layout.Get(), brush.Get(), D2D1_DRAW_TEXT_OPTIONS_NONE);
    }

    void Glow(float cx, float cy, float rx, float ry, D2D1_COLOR_F colour, float strength) {
        if (!target_) return;
        const float s = Dark() ? strength : strength * 0.6f;
        const D2D1_GRADIENT_STOP stops[] = {{0.0f, Clear(colour, s)}, {0.35f, Clear(colour, s * 0.62f)},
                                            {0.7f, Clear(colour, s * 0.16f)}, {1.0f, Clear(colour, 0.0f)}};
        ComPtr<ID2D1GradientStopCollection> collection;
        ComPtr<ID2D1RadialGradientBrush> brush;
        const D2D1_POINT_2F mid = D2D1::Point2F(cx, cy);
        if (FAILED(target_->CreateGradientStopCollection(stops, 4, &collection)) ||
            FAILED(target_->CreateRadialGradientBrush(D2D1::RadialGradientBrushProperties(mid, D2D1::Point2F(0, 0), rx, ry),
                                                      collection.Get(), &brush))) return;
        brush->SetOpacity(opacity_);
        target_->FillEllipse(D2D1::Ellipse(mid, rx, ry), brush.Get());
    }

    // The outline of digits, from their baseline, at a large size: scaled down
    // it stays exact however small the clock is.
    static constexpr float kShapeSize = 256.0f;
    ComPtr<ID2D1PathGeometry> Shape(const std::wstring& digits, const Text& t) {
        ComPtr<ID2D1PathGeometry> raw, clean;
        if (!d2d_ || !t.layout) return raw;
        // The hour stays the same for many frames; keep its shape.
        static thread_local std::wstring shapeOf;
        static thread_local ID2D1Factory* madeBy = nullptr;
        static thread_local ComPtr<ID2D1PathGeometry> kept;
        if (kept && madeBy == d2d_ && shapeOf == digits) return kept;
        ComPtr<IDWriteFontCollection> fonts;
        ComPtr<IDWriteFontFamily> group;
        ComPtr<IDWriteFont> font;
        ComPtr<IDWriteFontFace> face;
        ComPtr<ID2D1GeometrySink> sink;
        wchar_t family[128]{};
        UINT32 index = 0, codes[8]{};
        UINT16 glyphs[8]{};
        BOOL found = FALSE;
        const UINT32 count = static_cast<UINT32>(std::min<size_t>(digits.size(), 8));
        for (UINT32 i = 0; i < count; ++i) codes[i] = digits[i];
        IDWriteTextFormat* format = t.layout.Get();
        format->GetFontFamilyName(family, 128);
        const bool ready =
            SUCCEEDED(format->GetFontCollection(&fonts)) && fonts &&
            SUCCEEDED(fonts->FindFamilyName(family, &index, &found)) &&
            (found || (SUCCEEDED(fonts->FindFamilyName(L"Segoe UI", &index, &found)) && found)) &&
            SUCCEEDED(fonts->GetFontFamily(index, &group)) &&
            SUCCEEDED(group->GetFirstMatchingFont(format->GetFontWeight(), DWRITE_FONT_STRETCH_NORMAL,
                                                  DWRITE_FONT_STYLE_NORMAL, &font)) &&
            SUCCEEDED(font->CreateFontFace(&face)) && SUCCEEDED(face->GetGlyphIndices(codes, count, glyphs)) &&
            SUCCEEDED(d2d_->CreatePathGeometry(&raw)) && SUCCEEDED(raw->Open(&sink)) &&
            SUCCEEDED(face->GetGlyphRunOutline(kShapeSize, glyphs, nullptr, nullptr, count, FALSE, FALSE, sink.Get())) &&
            SUCCEEDED(sink->Close());
        if (!ready) return nullptr;
        shapeOf = digits;
        madeBy = d2d_;
        kept = raw;
        // Some letters are built from shapes that overlap; keep only the outside.
        if (SUCCEEDED(d2d_->CreatePathGeometry(&clean)) && SUCCEEDED(clean->Open(sink.ReleaseAndGetAddressOf())) &&
            SUCCEEDED(raw->Outline(nullptr, sink.Get())) && SUCCEEDED(sink->Close())) kept = clean;
        return kept;
    }

    // Digits as hollow shapes, with their left edge at `left`.
    void Outline(const std::wstring& digits, const Text& t, float left, float cy, float width) {
        if (!target_ || !brush_ || !t.layout) return;
        const auto shape = Shape(digits, t);
        if (!shape) {
            Draw(t, left, cy - t.middle, ink_, 0.55f);
            return;
        }
        D2D1_MATRIX_3X2_F before;
        target_->GetTransform(&before);
        IDWriteTextFormat* format = t.layout.Get();
        const float k = format->GetFontSize() / kShapeSize;
        target_->SetTransform(D2D1::Matrix3x2F::Scale(k, k) *
                              D2D1::Matrix3x2F::Translation(left, cy + format->GetFontSize() * 0.355f) * before);
        const auto stroke = Round();
        target_->DrawGeometry(shape.Get(), Paint(ink_, 0.92f), width / k, stroke.Get());
        target_->SetTransform(before);
    }

    // A strip of minutes that slides past a fixed needle.
    void Ruler(const Time& t, float cx, float top, float half, float pitch, float width, bool labels) {
        if (!target_ || !brush_) return;
        const float now = t.local.wMinute + (labels ? t.local.wSecond / 60.0f : 0.0f);
        const auto stroke = Round();
        const float tall = labels ? 15.0f : 6.0f;
        const int reach = static_cast<int>(half / pitch) + 1;
        const int from = static_cast<int>(std::floor(now)) - reach;
        for (int m = from; m <= from + reach * 2 + 1; ++m) {
            const float x = cx + (m - now) * pitch;
            const float edge = 1.0f - std::fabs(x - cx) / half;
            if (edge <= 0.0f) continue;
            const float alpha = std::min(1.0f, edge * 1.8f);
            const bool five = (m + 60) % 5 == 0;
            target_->DrawLine(D2D1::Point2F(x, top), D2D1::Point2F(x, top + tall * (five ? 0.8f : 0.45f)),
                              Paint(ink_, alpha * (five ? 0.75f : 0.32f)), width * (five ? 0.8f : 0.6f), stroke.Get());
            if (labels && five) {
                const int minute = (m + 60) % 60;
                Center(Make((minute < 10 ? L"0" : L"") + std::to_wstring(minute), kMain, 9.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD),
                       x, top + tall + 9, ink_, alpha * 0.6f);
            }
        }
        target_->DrawLine(D2D1::Point2F(cx, top - tall * 0.12f), D2D1::Point2F(cx, top + tall), Paint(Coral(), 1.0f),
                          width * (labels ? 1.15f : 1.6f), stroke.Get());
    }

    // The upright between the hour and the minutes.
    void Bar(float cx, float cy, float w, float h) {
        const D2D1_RECT_F box = D2D1::RectF(cx - w * 0.5f, cy - h * 0.5f, cx + w * 0.5f, cy + h * 0.5f);
        if (const auto brush = Fade(D2D1::Point2F(0, box.top), D2D1::Point2F(0, box.bottom),
                                    {Pick(0x7be0c8, 0x0d9f86), Pick(0x6aa8ff, 0x2464d8)}))
            target_->FillRoundedRectangle(D2D1::RoundedRect(box, w * 0.5f, w * 0.5f), brush.Get());
    }

    static std::wstring DotText(const Time& t) { return t.hour + L":" + t.minute; }

    float DotsWidth(const Time& t, float pitch) {
        float w = 0;
        for (wchar_t c : DotText(t)) w += (c == L':' ? 1 : 3) * pitch + pitch;
        return w - pitch;
    }

    // Digits on a 3 by 5 grid of dots.
    void Dots(const Time& t, float left, float top, float pitch, float r) {
        if (!target_ || !brush_) return;
        static constexpr const char* kDigits[10] = {
            "111101101101111", "010110010010111", "111001111100111", "111001111001111", "101101111001001",
            "111100111001111", "111100111101111", "111001001001001", "111101111101111", "111101111001111"};
        const D2D1_COLOR_F red = Pick(0xff5a4f, 0xe03a30);
        float x = left + pitch * 0.5f;
        for (wchar_t c : DotText(t)) {
            if (c == L':') {
                for (int row : {1, 3})
                    target_->FillEllipse(D2D1::Ellipse(D2D1::Point2F(x, top + row * pitch + pitch * 0.5f), r, r), Paint(red, 1.0f));
                x += pitch * 2;
                continue;
            }
            const int digit = c >= L'0' && c <= L'9' ? c - L'0' : 0;
            for (int row = 0; row < 5; ++row) {
                for (int col = 0; col < 3; ++col) {
                    const bool lit = kDigits[digit][row * 3 + col] == '1';
                    target_->FillEllipse(
                        D2D1::Ellipse(D2D1::Point2F(x + col * pitch, top + row * pitch + pitch * 0.5f), r, r),
                        Paint(red, lit ? 1.0f : 0.14f));
                }
            }
            x += pitch * 4;
        }
    }

    IDWriteFactory* write_;
    ID2D1RenderTarget* target_;
    ID2D1Factory* d2d_;
    D2D1_COLOR_F ink_;
    float opacity_;
    D2D1_COLOR_F sky_[3]{};
    ComPtr<ID2D1SolidColorBrush> brush_;
};

}  // namespace clockface
