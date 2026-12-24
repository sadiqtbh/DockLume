// The island's right-click menu, drawn in the island's own theme colours.
//
// It stays a native popup menu (keyboard, submenus and dismissal behave as
// Windows users expect); only the painting is ours.
#pragma once
#include <windows.h>
#include <d2d1.h>
#include <dwmapi.h>

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <utility>
#include <vector>

class FancyMenu {
   public:
    FancyMenu(HWND owner, const D2D1_COLOR_F& bg, const D2D1_COLOR_F& text,
              const D2D1_COLOR_F& muted, const D2D1_COLOR_F& border)
        : dpi(static_cast<int>(GetDpiForWindow(owner))), bg(Opaque(bg)), text(Opaque(text)),
          muted(Opaque(muted)), border(Opaque(border)) {
        brush = CreateSolidBrush(Ref(this->bg));
        font = CreateFontW(-Px(13), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                           OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
                           DEFAULT_PITCH, L"Segoe UI");
        D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, &factory);
        if (factory) {
            const D2D1_RENDER_TARGET_PROPERTIES props = D2D1::RenderTargetProperties(
                D2D1_RENDER_TARGET_TYPE_DEFAULT,
                D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE), 96.0f, 96.0f);
            factory->CreateDCRenderTarget(&props, &target);
        }
        current = this;
        hook = SetWindowsHookExW(WH_CBT, &FancyMenu::CreateHook, nullptr, GetCurrentThreadId());
    }
    ~FancyMenu() {
        if (hook) UnhookWindowsHookEx(hook);
        if (target) target->Release();
        if (factory) factory->Release();
        DeleteObject(font);
        DeleteObject(brush);
        if (current == this) current = nullptr;
    }
    FancyMenu(const FancyMenu&) = delete;
    FancyMenu& operator=(const FancyMenu&) = delete;

    // Gives a command its tile.
    void Command(HMENU menu, UINT command, const uint8_t* icon) {
        const int count = GetMenuItemCount(menu);
        for (int i = 0; i < count; ++i) {
            if (GetMenuItemID(menu, i) == command) icons.push_back({menu, i, icon});
        }
    }
    // Gives the submenu appended last its tile.
    void Last(HMENU menu, const uint8_t* icon) {
        icons.push_back({menu, GetMenuItemCount(menu) - 1, icon});
    }

    // Call once, after every item has been added.
    void Apply(HMENU root) {
        MENUINFO info = {};
        info.cbSize = sizeof(info);
        info.fMask = MIM_BACKGROUND | MIM_APPLYTOSUBMENUS;
        info.hbrBack = brush;
        SetMenuInfo(root, &info);
        Convert(root);
    }

    // WM_MEASUREITEM and WM_DRAWITEM from the owner window.
    static bool Measure(MEASUREITEMSTRUCT* m) {
        if (!current || m->CtlType != ODT_MENU || !m->itemData) return false;
        current->OnMeasure(m, *reinterpret_cast<const Item*>(m->itemData));
        return true;
    }
    static bool Draw(const DRAWITEMSTRUCT* d) {
        if (!current || d->CtlType != ODT_MENU || !d->itemData) return false;
        current->OnDraw(d, *reinterpret_cast<const Item*>(d->itemData));
        return true;
    }

   private:
    struct Item {
        std::wstring label;
        const uint8_t* icon = nullptr;
        bool separator = false;
        bool submenu = false;
        bool checked = false;
        bool column = false;  // this menu reserves room for tiles
    };
    struct Assigned {
        HMENU menu;
        int position;
        const uint8_t* icon;
    };

    static D2D1_COLOR_F Opaque(D2D1_COLOR_F c) {
        c.a = 1.0f;
        return c;
    }
    static COLORREF Ref(const D2D1_COLOR_F& c) {
        return RGB(static_cast<BYTE>(c.r * 255.0f + 0.5f), static_cast<BYTE>(c.g * 255.0f + 0.5f),
                   static_cast<BYTE>(c.b * 255.0f + 0.5f));
    }
    static D2D1_COLOR_F Mix(const D2D1_COLOR_F& a, const D2D1_COLOR_F& b, float t) {
        return D2D1::ColorF(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1.0f);
    }
    int Px(int logical) const { return MulDiv(logical, dpi, 96); }

    void Convert(HMENU menu) {
        const int count = GetMenuItemCount(menu);
        bool column = false;
        for (const Assigned& a : icons) column = column || a.menu == menu;
        for (int i = 0; i < count; ++i) {
            wchar_t label[256] = {};
            MENUITEMINFOW entry = {};
            entry.cbSize = sizeof(entry);
            entry.fMask = MIIM_FTYPE | MIIM_STATE | MIIM_SUBMENU | MIIM_STRING;
            entry.dwTypeData = label;
            entry.cch = ARRAYSIZE(label);
            if (!GetMenuItemInfoW(menu, i, TRUE, &entry)) continue;

            auto item = std::make_unique<Item>();
            item->label = label;
            item->separator = (entry.fType & MFT_SEPARATOR) != 0;
            item->submenu = entry.hSubMenu != nullptr;
            item->checked = (entry.fState & MFS_CHECKED) != 0;
            item->column = column;
            for (const Assigned& a : icons) {
                if (a.menu == menu && a.position == i) item->icon = a.icon;
            }

            MENUITEMINFOW change = {};
            change.cbSize = sizeof(change);
            change.fMask = MIIM_FTYPE | MIIM_DATA;
            change.fType = entry.fType | MFT_OWNERDRAW;
            change.dwItemData = reinterpret_cast<ULONG_PTR>(item.get());
            SetMenuItemInfoW(menu, i, TRUE, &change);
            items.push_back(std::move(item));
            if (entry.hSubMenu) Convert(entry.hSubMenu);
        }
    }

    void OnMeasure(MEASUREITEMSTRUCT* m, const Item& item) const {
        if (item.separator) {
            m->itemWidth = 1;
            m->itemHeight = Px(9);
            return;
        }
        HDC dc = GetDC(nullptr);
        const HGDIOBJ old = SelectObject(dc, font);
        SIZE size = {};
        GetTextExtentPoint32W(dc, item.label.c_str(), static_cast<int>(item.label.size()), &size);
        SelectObject(dc, old);
        ReleaseDC(nullptr, dc);
        const int wanted = size.cx + Px(item.column ? 42 : 16) + Px(44);
        // Windows adds room for its own tick column to whatever is asked for.
        const int added = GetSystemMetricsForDpi(SM_CXMENUCHECK, dpi);
        m->itemWidth = std::max(wanted, Px(item.column ? 248 : 172)) - added;
        m->itemHeight = Px(28);
    }

    void Stroke(float x1, float y1, float x2, float y2, ID2D1SolidColorBrush* ink,
                ID2D1StrokeStyle* round) const {
        target->DrawLine(D2D1::Point2F(x1, y1), D2D1::Point2F(x2, y2), ink,
                         static_cast<float>(dpi) / 96.0f * 1.5f, round);
    }

    void OnDraw(const DRAWITEMSTRUCT* d, const Item& item) const {
        const int width = d->rcItem.right - d->rcItem.left;
        const int height = d->rcItem.bottom - d->rcItem.top;
        HDC dc = CreateCompatibleDC(d->hDC);
        HBITMAP surface = CreateCompatibleBitmap(d->hDC, width, height);
        const HGDIOBJ oldSurface = SelectObject(dc, surface);
        const RECT all = {0, 0, width, height};
        FillRect(dc, &all, brush);

        const bool disabled = (d->itemState & (ODS_DISABLED | ODS_GRAYED)) != 0;
        const bool selected = (d->itemState & ODS_SELECTED) != 0 && !disabled && !item.separator;
        const D2D1_COLOR_F ink = disabled ? muted : text;
        const D2D1_COLOR_F behind = selected ? Mix(bg, text, 0.11f) : bg;

        ID2D1SolidColorBrush* paint = nullptr;
        ID2D1StrokeStyle* round = nullptr;
        if (target && factory && SUCCEEDED(target->BindDC(dc, &all)) &&
            SUCCEEDED(target->CreateSolidColorBrush(bg, &paint))) {
            factory->CreateStrokeStyle(
                D2D1::StrokeStyleProperties(D2D1_CAP_STYLE_ROUND, D2D1_CAP_STYLE_ROUND,
                                            D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND),
                nullptr, 0, &round);
            target->BeginDraw();
            if (item.separator) {
                paint->SetColor(Mix(bg, text, 0.13f));
                const float y = static_cast<float>(height / 2);
                target->FillRectangle(D2D1::RectF(static_cast<float>(Px(10)), y,
                                                  static_cast<float>(width - Px(10)), y + 1.0f),
                                      paint);
            }
            if (selected) {
                paint->SetColor(behind);
                const float radius = static_cast<float>(Px(7));
                target->FillRoundedRectangle(
                    D2D1::RoundedRect(D2D1::RectF(static_cast<float>(Px(5)), 0.0f,
                                                  static_cast<float>(width - Px(5)),
                                                  static_cast<float>(height)),
                                      radius, radius),
                    paint);
            }
            const float middle = height / 2.0f;
            const float unit = dpi / 96.0f;
            if (item.submenu) {
                paint->SetColor(muted);
                const float x = width - 18.0f * unit;
                Stroke(x, middle - 4 * unit, x + 4 * unit, middle, paint, round);
                Stroke(x + 4 * unit, middle, x, middle + 4 * unit, paint, round);
            } else if (item.checked) {
                paint->SetColor(ink);
                const float x = width - 24.0f * unit;
                Stroke(x, middle, x + 3.5f * unit, middle + 3.5f * unit, paint, round);
                Stroke(x + 3.5f * unit, middle + 3.5f * unit, x + 10 * unit, middle - 4 * unit, paint,
                       round);
            }
            target->EndDraw();
        }
        if (round) round->Release();
        if (paint) paint->Release();

        if (item.icon) DrawTile(dc, item.icon, Px(13), (height - Px(20)) / 2, disabled ? 100 : 255);
        if (!item.separator) {
            const HGDIOBJ oldFont = SelectObject(dc, font);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, Ref(ink));
            RECT where = {Px(item.column ? 43 : 16), 0, width - Px(28), height};
            DrawTextW(dc, item.label.c_str(), -1, &where,
                      DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(dc, oldFont);
        }

        BitBlt(d->hDC, d->rcItem.left, d->rcItem.top, width, height, dc, 0, 0, SRCCOPY);
        SelectObject(dc, oldSurface);
        DeleteObject(surface);
        DeleteDC(dc);
        // Windows paints its own arrow after this returns; keep it off ours.
        if (item.submenu) {
            ExcludeClipRect(d->hDC, d->rcItem.left, d->rcItem.top, d->rcItem.right, d->rcItem.bottom);
        }
    }

    // The sizes 20, 25, 30, 35 and 40 are stored one after another.
    void DrawTile(HDC dc, const uint8_t* icon, int x, int y, BYTE alpha) const {
        const int wanted = Px(20);
        size_t offset = 0;
        int size = 20;
        for (int candidate : {20, 25, 30, 35, 40}) {
            size = candidate;
            if (wanted <= candidate || candidate == 40) break;
            offset += static_cast<size_t>(candidate) * candidate * 4;
        }
        BITMAPINFO info = {};
        info.bmiHeader.biSize = sizeof(info.bmiHeader);
        info.bmiHeader.biWidth = size;
        info.bmiHeader.biHeight = -size;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        void* bits = nullptr;
        HBITMAP bitmap = CreateDIBSection(nullptr, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
        if (!bitmap) return;
        std::memcpy(bits, icon + offset, static_cast<size_t>(size) * size * 4);
        HDC source = CreateCompatibleDC(dc);
        const HGDIOBJ old = SelectObject(source, bitmap);
        const BLENDFUNCTION blend = {AC_SRC_OVER, 0, alpha, AC_SRC_ALPHA};
        AlphaBlend(dc, x, y, wanted, wanted, source, 0, 0, size, size, blend);
        SelectObject(source, old);
        DeleteDC(source);
        DeleteObject(bitmap);
    }

    void PaintFrame(HWND menu, HDC dc) const {
        RECT window = {};
        RECT client = {};
        GetWindowRect(menu, &window);
        GetClientRect(menu, &client);
        MapWindowPoints(menu, nullptr, reinterpret_cast<POINT*>(&client), 2);
        OffsetRect(&client, -window.left, -window.top);
        OffsetRect(&window, -window.left, -window.top);
        const int saved = SaveDC(dc);
        ExcludeClipRect(dc, client.left, client.top, client.right, client.bottom);
        FillRect(dc, &window, brush);
        RestoreDC(dc, saved);
    }

    // Windows 11 rounded corners and a border in the theme colour. Asked for
    // again once the menu is on screen: a request made while it is still being
    // created is not always honoured.
    static void Round(HWND menu, const D2D1_COLOR_F& colour) {
        const DWORD corners = 2;
        const COLORREF edge = Ref(colour);
        DwmSetWindowAttribute(menu, 33, &corners, sizeof(corners));
        DwmSetWindowAttribute(menu, 34, &edge, sizeof(edge));
    }

    static LRESULT CALLBACK MenuProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
        const WNDPROC previous = reinterpret_cast<WNDPROC>(GetPropW(hwnd, kProc));
        if ((msg == WM_WINDOWPOSCHANGED || msg == WM_NCPAINT) && current) Round(hwnd, current->border);
        if (msg == WM_NCPAINT && current) {
            HDC dc = GetWindowDC(hwnd);
            current->PaintFrame(hwnd, dc);
            ReleaseDC(hwnd, dc);
            return 0;
        }
        if (msg == WM_NCDESTROY) {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(previous));
            RemovePropW(hwnd, kProc);
        }
        const LRESULT result = CallWindowProcW(previous, hwnd, msg, wParam, lParam);
        if (msg == WM_PRINT && current && (lParam & PRF_NONCLIENT)) {
            current->PaintFrame(hwnd, reinterpret_cast<HDC>(wParam));
        }
        return result;
    }

    static LRESULT CALLBACK CreateHook(int code, WPARAM wParam, LPARAM lParam) {
        if (code == HCBT_CREATEWND && current) {
            const HWND hwnd = reinterpret_cast<HWND>(wParam);
            wchar_t name[16] = {};
            GetClassNameW(hwnd, name, ARRAYSIZE(name));
            if (std::wstring(name) == L"#32768") {
                const LONG_PTR previous = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
                SetPropW(hwnd, kProc, reinterpret_cast<HANDLE>(previous));
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&FancyMenu::MenuProc));
                Round(hwnd, current->border);
            }
        }
        return CallNextHookEx(nullptr, code, wParam, lParam);
    }

    static constexpr const wchar_t* kProc = L"DocklumeMenuProc";
    static inline FancyMenu* current = nullptr;

    int dpi;
    D2D1_COLOR_F bg, text, muted, border;
    HBRUSH brush = nullptr;
    HFONT font = nullptr;
    ID2D1Factory* factory = nullptr;
    ID2D1DCRenderTarget* target = nullptr;
    HHOOK hook = nullptr;
    std::vector<Assigned> icons;
    std::vector<std::unique_ptr<Item>> items;
};
