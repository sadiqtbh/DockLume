// The lyric styles of the island: their names, and how the newer ones
// (Spotlight onwards) are drawn. The older ones are in island.cpp.
#pragma once
#include <windows.h>
#include <d2d1.h>
#include <dwrite.h>
#include <wrl/client.h>
#include <algorithm>
#include <cmath>

namespace lyricstyle {

using Microsoft::WRL::ComPtr;

// Settings offers the same list, in the same order (island-look.tsx).
inline constexpr const wchar_t* kNames[] = {
    L"Silk scroll", L"Word glow", L"Color fill", L"One word", L"Rise in", L"Typewriter",
    L"Gradient flow", L"Soft glow", L"Moving capsule", L"Wave", L"Roll up", L"Zoom focus",
    L"Underline trail", L"Fade drift", L"Spotlight", L"Glass pill", L"Neon vapor", L"Fade type",
    L"Spring pop", L"Marker"};
inline constexpr int kCount = 20;
static_assert(sizeof(kNames) / sizeof(kNames[0]) == kCount);

enum Style { kFadeDrift = 13, kSpotlight, kGlassPill, kNeonVapor, kFadeType, kSpringPop, kMarker };

// Styles that keep the word being sung in the middle when the line is too long.
inline bool FollowsWord(int style) {
    return style == 1 || style == 4 || (style >= 7 && style <= 11) || style == kFadeDrift ||
           (style >= kSpotlight && style <= kNeonVapor) || style == kSpringPop;
}

inline float Unit(float v) { return std::max(0.0f, std::min(1.0f, v)); }

inline float Smooth(float v) {
    v = Unit(v);
    return v * v * (3.0f - 2.0f * v);
}

// Smoother still: it also starts and ends without a change of pace.
inline float Smoother(float v) {
    v = Unit(v);
    return v * v * v * (v * (v * 6.0f - 15.0f) + 10.0f);
}

inline float Mix(float from, float to, float t) { return from + (to - from) * t; }

// How much of the way to its target a value moves in `seconds`, the same at
// any frame rate. `rate` is per second.
inline float Glide(float seconds, float rate) { return 1.0f - std::exp(-seconds * rate); }

// 0 to 1 on a damped spring: it passes 1 once by about a quarter, then settles
// within half a second.
inline float Settle(float seconds) {
    if (seconds <= 0.0f) return 0.0f;
    constexpr float kPace = 14.0f, kDamping = 0.42f;
    const float swing = kPace * std::sqrt(1.0f - kDamping * kDamping);
    const float a = kPace * kDamping;
    return 1.0f - std::exp(-a * seconds) * (std::cos(swing * seconds) + a / swing * std::sin(swing * seconds));
}

// A value on a spring, moved by the exact solution, so it looks the same at any
// frame rate and keeps its speed when the target changes. `pace` is how quick
// it is; `damping` 1 never overshoots, a little less overshoots a little.
struct Spring {
    float at = 0.0f;
    float speed = 0.0f;
    void Step(float target, float seconds, float pace, float damping = 1.0f) {
        const float y = at - target;
        const float a = pace * damping;
        const float fade = std::exp(-a * seconds);
        if (damping >= 0.999f) {
            const float b = speed + pace * y;
            at = target + fade * (y + b * seconds);
            speed = fade * (speed - b * pace * seconds);
        } else {
            const float swing = pace * std::sqrt(1.0f - damping * damping);
            const float c = std::cos(swing * seconds), s = std::sin(swing * seconds);
            at = target + fade * (y * c + (speed + a * y) / swing * s);
            speed = fade * (speed * c - (a * speed + pace * pace * y) / swing * s);
        }
    }
};

// What glides from frame to frame, reset with the line.
struct Motion {
    Spring word;         // which word is in focus, moving between their indexes
    Spring front;        // how far along the line the voice is
    Spring left, right;  // the sides of the glass
    bool placed = false;
};

struct Frame {
    D2D1_POINT_2F at;    // top left of the line
    float restY;         // where `at.y` ends up once the line has arrived
    float intoMs;        // time since the line began
    float sungForMs;     // how long it takes to sing
    float opacity;
    float seconds;       // since the last frame
    bool calm;           // the user asked for less motion
    D2D1_COLOR_F ink;    // the text colour
    D2D1_COLOR_F tint;   // from the album cover
};

inline float Luminance(const D2D1_COLOR_F& c) { return c.r * 0.299f + c.g * 0.587f + c.b * 0.114f; }

// `tint` made dark (or light) enough to read `ink` on top of it.
inline D2D1_COLOR_F Behind(D2D1_COLOR_F tint, const D2D1_COLOR_F& ink) {
    const float now = Luminance(tint);
    if (Luminance(ink) > 0.5f) {
        const float k = now > 0.42f ? 0.42f / now : 1.0f;
        return D2D1::ColorF(tint.r * k, tint.g * k, tint.b * k);
    }
    const float k = now < 0.72f ? (0.72f - now) / (1.0f - now) : 0.0f;
    return D2D1::ColorF(tint.r + (1.0f - tint.r) * k, tint.g + (1.0f - tint.g) * k,
                        tint.b + (1.0f - tint.b) * k);
}

inline ComPtr<ID2D1LinearGradientBrush> Gradient(ID2D1RenderTarget* target, D2D1_POINT_2F from, D2D1_POINT_2F to,
                                                 const D2D1_GRADIENT_STOP* stops, UINT32 count) {
    ComPtr<ID2D1GradientStopCollection> collection;
    ComPtr<ID2D1LinearGradientBrush> brush;
    if (SUCCEEDED(target->CreateGradientStopCollection(stops, count, &collection))) {
        target->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties(from, to), collection.Get(), &brush);
    }
    return brush;
}

inline D2D1_COLOR_F Blend(const D2D1_COLOR_F& a, const D2D1_COLOR_F& b, float t) {
    return D2D1::ColorF(Mix(a.r, b.r, t), Mix(a.g, b.g, t), Mix(a.b, b.b, t), Mix(a.a, b.a, t));
}

// A brush across a line `width` wide from `x`: whole up to `front - soft`, then
// easing down to `dim` at `front`. `colourAt` gives the colour at 0 to 1.
template <class Colour>
ComPtr<ID2D1LinearGradientBrush> Wipe(ID2D1RenderTarget* target, float x, float width, float front, float soft,
                                      float dim, Colour colourAt) {
    constexpr int kEven = 5, kFront = 7, kStops = kEven + kFront;
    width = std::max(width, 1.0f);
    float places[kStops];
    for (int i = 0; i < kEven; ++i) places[i] = static_cast<float>(i) / (kEven - 1);
    for (int i = 0; i < kFront; ++i) {
        places[kEven + i] = Unit((front - soft + soft * i / (kFront - 1)) / width);
    }
    std::sort(places, places + kStops);
    D2D1_GRADIENT_STOP stops[kStops];
    for (int i = 0; i < kStops; ++i) {
        D2D1_COLOR_F colour = colourAt(places[i]);
        colour.a *= Mix(1.0f, dim, Smooth((places[i] * width - (front - soft)) / soft));
        stops[i] = {places[i], colour};
    }
    return Gradient(target, D2D1::Point2F(x, 0.0f), D2D1::Point2F(x + width, 0.0f), stops, kStops);
}

// How far to move the line so that its letters rest exactly on a pixel row.
// They are drawn without snapping, which keeps slow movement smooth.
template <class Line>
float Sharpen(ID2D1RenderTarget* target, const Line& line, float restY) {
    DWRITE_LINE_METRICS row{};
    UINT32 rows = 0;
    if (FAILED(line.words.front().layout->GetLineMetrics(&row, 1, &rows)) || rows == 0) return 0.0f;
    D2D1_MATRIX_3X2_F to;
    target->GetTransform(&to);
    float dpiX = 96.0f, dpiY = 96.0f;
    target->GetDpi(&dpiX, &dpiY);
    const float scale = to._22 * dpiY / 96.0f;
    if (scale < 0.1f) return 0.0f;
    const float base = (restY + row.baseline) * scale + to._32 * dpiY / 96.0f;
    return (std::round(base) - base) / scale;
}

// Draws `line` (its `words`, each with `layout`, `x`, `width`, `from` and `to`,
// and its `width` and `height`) in one of the styles from Spotlight on.
template <class Line>
void Draw(ID2D1RenderTarget* target, const Line& line, int style, const Frame& f, Motion& motion) {
    ComPtr<ID2D1SolidColorBrush> ink;
    if (line.words.empty() || FAILED(target->CreateSolidColorBrush(f.ink, &ink))) return;
    const int count = static_cast<int>(line.words.size());
    const float x0 = f.at.x;
    const float y0 = f.at.y + Sharpen(target, line, f.restY);
    const float mid = y0 + line.height * 0.5f;
    const bool onDark = Luminance(f.ink) > 0.5f;

    // Springs trail what they follow by about this much, so they start early.
    constexpr float kLeadMs = 100.0f;
    const float into = f.intoMs + kLeadMs;
    int sung = -1;  // the word being sung, or -1 before the first
    for (int i = 0; i < count; ++i) {
        if (into >= line.words[i].from * f.sungForMs) sung = i;
    }
    float voice = 0.0f;  // where along the line the voice is
    if (sung >= 0) {
        const auto& word = line.words[sung];
        const float stop = sung + 1 == count ? line.width : line.words[sung + 1].x;
        const float part = Unit((into - word.from * f.sungForMs) /
                                std::max((word.to - word.from) * f.sungForMs, 1.0f));
        voice = Mix(word.x, stop, 0.6f * part + 0.4f * Smooth(part));
    }
    constexpr float kFeather = 20.0f;
    const float front = voice + kFeather * Unit(voice / std::max(line.width, 1.0f));
    constexpr float kPad = 3.5f;  // glass on each side of a word
    const float left = line.words[std::max(sung, 0)].x - kPad;
    const float right = left + line.words[std::max(sung, 0)].width + kPad * 2.0f;
    if (!motion.placed || f.calm) {
        motion = {{static_cast<float>(sung)}, {front}, {left}, {right}, true};
    } else {
        motion.word.Step(static_cast<float>(sung), f.seconds, 14.0f);
        motion.front.Step(front, f.seconds, 20.0f);
        // The side in front sets off first, so the glass stretches as it goes.
        const bool ahead = left >= motion.left.at;
        motion.left.Step(left, f.seconds, ahead ? 14.0f : 18.0f, 0.88f);
        motion.right.Step(right, f.seconds, ahead ? 18.0f : 14.0f, 0.88f);
    }
    // How far a word is from the focus: 0 in it, whole words away from it.
    auto away = [&](int i) { return std::fabs(static_cast<float>(i) - motion.word.at); };
    // 0 for a word still to come, 1 once the focus has moved past it.
    auto passed = [&](int i) { return Smooth(motion.word.at - static_cast<float>(i)); };

    auto draw = [&](const auto& word, ID2D1Brush* brush, float dx, float dy, float scale, float opacity) {
        if (opacity * f.opacity <= 0.002f) return;
        D2D1_MATRIX_3X2_F before;
        target->GetTransform(&before);
        if (std::fabs(scale - 1.0f) > 0.0005f) {
            target->SetTransform(D2D1::Matrix3x2F::Scale(scale, scale,
                                     D2D1::Point2F(x0 + word.x + word.width * 0.5f + dx, mid)) * before);
        }
        brush->SetOpacity(f.opacity * opacity);
        target->DrawTextLayout(D2D1::Point2F(x0 + word.x + dx, y0 + dy), word.layout.Get(), brush,
                               D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
        target->SetTransform(before);
    };
    // A soft light around a word, in three faint rings.
    auto halo = [&](const auto& word, ID2D1Brush* brush, float strength, float spread) {
        if (strength <= 0.02f) return;
        constexpr float kRadius[] = {0.9f, 2.0f, 3.4f}, kAlpha[] = {0.046f, 0.026f, 0.014f};
        constexpr int kStamps[] = {8, 10, 12};
        for (int ring = 0; ring < 3; ++ring) {
            for (int k = 0; k < kStamps[ring]; ++k) {
                const float angle = 6.2831853f * (k + 0.5f * ring) / kStamps[ring];
                draw(word, brush, std::cos(angle) * kRadius[ring] * spread, std::sin(angle) * kRadius[ring] * spread,
                     1.0f, strength * kAlpha[ring]);
            }
        }
    };

    switch (style) {
        case kSpotlight: {
            // The focus glides along the line. A word near it is sharp, bright
            // and a touch larger; the others fall softly out of focus.
            ComPtr<ID2D1SolidColorBrush> light;
            target->CreateSolidColorBrush(Blend(f.ink, f.tint, onDark ? 0.45f : 0.8f), &light);
            for (int i = 0; i < count; ++i) {
                const auto& word = line.words[i];
                const float distance = away(i);
                const float focus = Smoother(1.0f - distance);
                const float beyond = std::max(0.0f, distance - 0.7f);
                const float rest = Mix(0.40f, 0.52f, passed(i)) * (0.55f + 0.45f * std::exp(-0.45f * beyond));
                const float opacity = Mix(rest, 1.0f, focus);
                const float blur = 0.85f * (1.0f - std::exp(-0.45f * beyond));
                if (light) halo(word, light.Get(), focus * (onDark ? 0.8f : 0.45f), 1.0f);
                if (blur > 0.03f) {
                    // Copies that add up to `opacity` where they overlap, so a
                    // word goes in and out of focus without changing brightness.
                    constexpr int kCopies = 5;
                    const float each = 1.0f - std::pow(1.0f - opacity, 1.0f / kCopies);
                    draw(word, ink.Get(), 0.0f, 0.0f, 1.0f, each);
                    for (int k = 0; k < 4; ++k) {
                        draw(word, ink.Get(), (k & 1 ? blur : -blur) * 0.75f, (k & 2 ? blur : -blur) * 0.6f, 1.0f, each);
                    }
                } else {
                    draw(word, ink.Get(), 0.0f, 0.0f, f.calm ? 1.0f : 1.0f + 0.045f * focus, opacity);
                }
            }
            break;
        }

        case kGlassPill: {
            const float half = line.height * 0.5f + 0.75f;
            const float from = motion.left.at, to = std::max(from + half * 2.0f, motion.right.at);
            const float in = f.opacity * Smooth((into + 60.0f) / 240.0f);
            auto shade = [&](float a) { return D2D1::ColorF(f.ink.r, f.ink.g, f.ink.b, a); };
            auto white = [](float a) { return D2D1::ColorF(1.0f, 1.0f, 1.0f, a); };
            const auto top = D2D1::Point2F(0.0f, mid - half), bottom = D2D1::Point2F(0.0f, mid + half);
            auto capsule = [&](float grow) {
                return D2D1::RoundedRect(D2D1::RectF(x0 + from - grow, mid - half - grow, x0 + to + grow, mid + half + grow),
                                         half + grow, half + grow);
            };
            // Light spilling just outside the glass, its body, and a thin rim.
            const float body = onDark ? 1.0f : 0.5f;
            if (ComPtr<ID2D1SolidColorBrush> spill; SUCCEEDED(target->CreateSolidColorBrush(shade(1.0f), &spill))) {
                spill->SetOpacity(in * 0.035f * body);
                target->FillRoundedRectangle(capsule(1.4f), spill.Get());
            }
            const D2D1_GRADIENT_STOP fill[] = {{0.0f, shade(0.21f * body)}, {0.45f, shade(0.10f * body)}, {1.0f, shade(0.15f * body)}};
            if (const auto brush = Gradient(target, top, bottom, fill, 3)) {
                brush->SetOpacity(in);
                target->FillRoundedRectangle(capsule(0.0f), brush.Get());
            }
            const D2D1_GRADIENT_STOP rim[] = {{0.0f, shade(0.34f * body)}, {0.55f, shade(0.09f * body)}, {1.0f, shade(0.20f * body)}};
            if (const auto brush = Gradient(target, top, bottom, rim, 3)) {
                brush->SetOpacity(in);
                target->DrawRoundedRectangle(capsule(-0.25f), brush.Get(), 0.5f);
            }
            // A hairline of light along the top that fades before the corners.
            const float x1 = x0 + from + half * 0.7f, x2 = x0 + to - half * 0.7f;
            const D2D1_GRADIENT_STOP shine[] = {{0.0f, white(0.0f)}, {0.4f, white(0.80f)}, {1.0f, white(0.0f)}};
            if (const auto brush = Gradient(target, D2D1::Point2F(x1, 0.0f), D2D1::Point2F(x2, 0.0f), shine, 3)) {
                brush->SetOpacity(in);
                target->FillRectangle(D2D1::RectF(x1, mid - half, x2, mid - half + 0.6f), brush.Get());
            }
            for (int i = 0; i < count; ++i) {
                const auto& word = line.words[i];
                // A word lights up as the glass slides over it, and its
                // neighbours make a little room.
                const float shift = f.calm ? 0.0f : 2.4f * std::max(-1.0f, std::min(1.0f, i - std::max(motion.word.at, 0.0f)));
                const float over = std::min(to, word.x + word.width) - std::max(from, word.x);
                const float lit = Smoother(over / std::max(word.width, 1.0f)) * Smooth((into + 60.0f) / 240.0f);
                draw(word, ink.Get(), shift, 0.0f, 1.0f, Mix(Mix(0.44f, 0.64f, passed(i)), 1.0f, lit));
            }
            break;
        }

        case kNeonVapor: {
            // Soft magenta, violet and pale cyan; the voice pours the colour in.
            const D2D1_COLOR_F colours[] = {D2D1::ColorF(onDark ? 0xf2a7d6 : 0xb03a80), D2D1::ColorF(onDark ? 0xbcaaf8 : 0x6b4cc4),
                                            D2D1::ColorF(onDark ? 0xa3def2 : 0x23799c)};
            auto colourAt = [&](float u) {
                return u < 0.5f ? Blend(colours[0], colours[1], Smooth(u * 2.0f) * 0.5f + u)
                                : Blend(colours[1], colours[2], Smooth(u * 2.0f - 1.0f) * 0.5f + u - 0.5f);
            };
            const auto text = Wipe(target, x0, line.width, motion.front.at, kFeather, 0.40f, colourAt);
            const auto bloom = Wipe(target, x0, line.width, line.width + kFeather, kFeather, 1.0f, colourAt);
            if (!text || !bloom) break;
            for (int i = 0; i < count; ++i) {
                const float distance = away(i);
                halo(line.words[i], bloom.Get(), std::exp(-1.3f * distance * distance) * (onDark ? 1.0f : 0.6f), 1.05f);
            }
            for (const auto& word : line.words) draw(word, text.Get(), 0.0f, 0.0f, 1.0f, 1.0f);
            break;
        }

        case kFadeType: {
            // Letters come up out of nothing behind a soft front while their
            // word rises the last few pixels.
            const auto brush = Wipe(target, x0, line.width, motion.front.at, kFeather, 0.0f, [&](float) { return f.ink; });
            if (!brush) break;
            for (const auto& word : line.words) {
                const float up = Smoother((motion.front.at - word.x) / (word.width + kFeather));
                if (motion.front.at > word.x) draw(word, brush.Get(), 0.0f, f.calm ? 0.0f : (1.0f - up) * 3.0f, 1.0f, 1.0f);
            }
            break;
        }

        case kSpringPop:
            for (const auto& word : line.words) {
                const float since = (f.intoMs + 40.0f - word.from * f.sungForMs) / 1000.0f;
                if (since <= 0.0f) continue;
                const float settled = f.calm ? 1.0f : Settle(since);  // peaks 4 % above its size
                draw(word, ink.Get(), 0.0f, f.calm ? 0.0f : 2.5f * (1.0f - Smoother(since / 0.32f)),
                     0.82f + 0.18f * settled, Smoother(since / 0.24f));
            }
            break;

        case kMarker: {
            // A highlighter in the album's colour, its leading edge still wet;
            // the letters darken into full ink as it reaches them.
            constexpr float kEnd = 5.0f;
            const float reach = motion.front.at;
            const D2D1_COLOR_F colour = Behind(f.tint, f.ink);
            const auto marker = Wipe(target, x0 - kEnd, line.width + kEnd * 2.0f, reach + kEnd * 1.4f, kFeather, 0.0f,
                                     [&](float) { return colour; });
            if (marker) {
                marker->SetOpacity(f.opacity * (onDark ? 0.66f : 0.60f) * Smooth(reach / 16.0f));
                const float half = line.height * 0.5f + 0.5f;
                target->FillRoundedRectangle(
                    D2D1::RoundedRect(D2D1::RectF(x0 - kEnd, mid - half, x0 + line.width + kEnd, mid + half), 5.0f, 5.0f),
                    marker.Get());
            }
            const auto text = Wipe(target, x0, line.width, reach, kFeather, 0.5f, [&](float) { return f.ink; });
            if (!text) break;
            for (const auto& word : line.words) draw(word, text.Get(), 0.0f, 0.0f, 1.0f, 1.0f);
            break;
        }
    }
}

}  // namespace lyricstyle
