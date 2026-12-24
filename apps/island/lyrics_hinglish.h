// Hindi (Devanagari) lyric lines written the way people type them: Hinglish.
#pragma once
#include <string>
#include <vector>

inline bool HasDevanagari(const std::wstring& s) {
    for (wchar_t c : s) {
        if (c >= 0x0900 && c <= 0x097F) return true;
    }
    return false;
}

namespace Hinglish {

struct Akshara {
    wchar_t base = 0;            // consonant or independent vowel
    const char* cons = nullptr;  // null for an independent vowel
    wchar_t vowel = 0;           // matra, or the independent vowel; 0 = inherent a
    bool virama = false;         // no vowel: joins the next consonant
    bool nasal = false;          // anusvara / chandrabindu
    bool visarga = false;
    bool dropA = false;          // inherent a that is not spoken
};

inline const char* Consonant(wchar_t c, bool nukta) {
    if (nukta) {
        switch (c) {
            case 0x0915: return "q";   case 0x0916: return "kh"; case 0x0917: return "gh";
            case 0x091C: return "z";   case 0x0921: return "d";  case 0x0922: return "dh";
            case 0x092B: return "f";   default: break;
        }
    }
    static const char* const k[] = {
        "k","kh","g","gh","n",  "ch","chh","j","jh","n",  "t","th","d","dh","n",
        "t","th","d","dh","n","n",  "p","ph","b","bh","m",  "y","r","r","l","l","l",
        "v","sh","sh","s","h"};
    if (c >= 0x0915 && c <= 0x0939) return k[c - 0x0915];
    static const char* const n[] = {"q","kh","gh","z","d","dh","f","y"};  // U+0958..095F
    if (c >= 0x0958 && c <= 0x095F) return n[c - 0x0958];
    return nullptr;
}

inline bool IsIndependentVowel(wchar_t c) { return c >= 0x0904 && c <= 0x0914; }
inline bool IsMatra(wchar_t c) { return (c >= 0x093E && c <= 0x094C) || c == 0x0962; }

// Spellings everybody uses, which letter-by-letter rules would miss.
inline const char* CommonWord(const std::wstring& w) {
    struct E { const wchar_t* from; const char* to; };
    static const E k[] = {
        {L"में", "mein"}, {L"मैं", "main"}, {L"नहीं", "nahi"}, {L"यह", "yeh"}, {L"ये", "ye"},
        {L"वह", "woh"}, {L"वो", "woh"}, {L"हूँ", "hoon"}, {L"हूं", "hoon"}, {L"क्यूँ", "kyun"},
        {L"क्यूं", "kyun"}, {L"क्यों", "kyun"}, {L"हाँ", "haan"}, {L"हां", "haan"}, {L"माँ", "maa"},
        {L"यूँ", "yun"}, {L"यूं", "yun"}, {L"प्यार", "pyar"}, {L"प्यारा", "pyara"},
        {L"ज़्यादा", "zyada"}, {L"एक", "ek"}, {L"वफ़ा", "wafa"}, {L"हम", "hum"}};
    for (const E& e : k) {
        if (w == e.from) return e.to;
    }
    return nullptr;
}

inline std::string Word(const std::wstring& w) {
    if (const char* c = CommonWord(w)) return c;

    std::vector<Akshara> a;
    for (size_t i = 0; i < w.size(); ++i) {
        const wchar_t c = w[i];
        const bool nukta = i + 1 < w.size() && w[i + 1] == 0x093C;
        if (const char* cons = Consonant(c, nukta)) {
            Akshara x;
            x.base = c;
            x.cons = cons;
            a.push_back(x);
            if (nukta) ++i;
        } else if (IsIndependentVowel(c)) {
            Akshara x;
            x.base = c;
            x.vowel = c;
            a.push_back(x);
        } else if (!a.empty() && IsMatra(c)) {
            a.back().vowel = c;
        } else if (!a.empty() && c == 0x094D) {
            a.back().virama = true;
        } else if (!a.empty() && (c == 0x0901 || c == 0x0902)) {
            a.back().nasal = true;
        } else if (!a.empty() && c == 0x0903) {
            a.back().visarga = true;
        }
    }
    const size_t n = a.size();
    if (n == 0) return std::string();

    auto inherent = [&](size_t i) {
        return a[i].cons && !a[i].vowel && !a[i].virama && !a[i].nasal && !a[i].visarga;
    };
    auto spoken = [&](size_t i) { return !a[i].virama && !(inherent(i) && a[i].dropA); };

    // The a at the end of a word is silent (dil, raat), except after a cluster.
    // (kept in satya, mitra, where it is heard: dard, ishq, dost lose it).
    if (n > 1 && inherent(n - 1) &&
        !(a[n - 2].virama && (a[n - 1].base == 0x092F || a[n - 1].base == 0x0930 || a[n - 1].base == 0x0935)))
        a[n - 1].dropA = true;
    // And inside a word between two vowels (kitne, samajhna), right to left.
    for (size_t i = n >= 2 ? n - 2 : 0; i >= 1 && n >= 3; --i) {
        if (inherent(i) && !a[i - 1].virama && !a[i - 1].nasal && spoken(i - 1) &&
            a[i + 1].cons && !a[i + 1].virama && spoken(i + 1)) {
            a[i].dropA = true;
        }
    }

    std::string out;
    for (size_t i = 0; i < n; ++i) {
        const Akshara& x = a[i];
        const bool last = i + 1 == n;
        const bool beforeFinalConsonant = i + 2 == n && inherent(n - 1) && a[n - 1].dropA;
        const bool longForm = !last && (i == 0 || beforeFinalConsonant);
        if (x.cons) {
            if (x.base == 0x0935 && (x.vowel == 0 || x.vowel == 0x093E || x.vowel == 0x094B)) out += "w";
            else if (x.base == 0x091A && x.virama && !last && a[i + 1].base == 0x091B) out += "c";
            else out += x.cons;
        }
        switch (x.vowel) {
            case 0:
                if (x.cons && !x.virama && !x.dropA) out += "a";
                break;
            case 0x0905: out += "a"; break;
            case 0x0906: out += (last && i > 0) ? "a" : "aa"; break;
            case 0x093E: out += longForm ? "aa" : "a"; break;
            case 0x0907: case 0x093F: out += "i"; break;
            case 0x0908: case 0x0940: out += last ? "i" : "ee"; break;
            case 0x0909: case 0x0941: out += "u"; break;
            case 0x090A: case 0x0942: out += last && !x.nasal ? "u" : "oo"; break;
            case 0x090B: case 0x0943: out += "ri"; break;
            case 0x090F:
                // aaye, gaye, but hue
                if (i > 0 && (a[i - 1].vowel == 0x093E || a[i - 1].vowel == 0x0906 ||
                              (a[i - 1].cons && !a[i - 1].vowel))) out += "ye";
                else out += "e";
                break;
            case 0x090D: case 0x090E: case 0x0945: case 0x0946: case 0x0947:
                out += (x.nasal && last) ? "ei" : "e";
                break;
            case 0x0910: case 0x0948: out += "ai"; break;
            case 0x0911: case 0x0912: case 0x0913:
            case 0x0949: case 0x094A: case 0x094B: out += "o"; break;
            case 0x0914: case 0x094C: out += "au"; break;
            default: break;
        }
        if (x.nasal) {
            const wchar_t next = last ? 0 : a[i + 1].base;
            out += (next >= 0x092A && next <= 0x092E) ? "m" : "n";
        }
        if (x.visarga) out += "h";
    }
    return out;
}

}  // namespace Hinglish

// "तुम हो, पास मेरे" -> "Tum ho, paas mere". Other text is left as it is.
inline std::wstring ToHinglish(const std::wstring& line) {
    if (!HasDevanagari(line)) return line;
    std::wstring out, word;
    auto flush = [&]() {
        for (char c : Hinglish::Word(word)) out.push_back(static_cast<wchar_t>(c));
        word.clear();
    };
    for (wchar_t c : line) {
        const bool letter = (c >= 0x0900 && c <= 0x0963) || (c >= 0x0971 && c <= 0x097F);
        if (letter) {
            word.push_back(c);
            continue;
        }
        if (c == 0x200C || c == 0x200D) continue;
        flush();
        if (c >= 0x0966 && c <= 0x096F) out.push_back(static_cast<wchar_t>(L'0' + (c - 0x0966)));
        else if (c == 0x0964 || c == 0x0965) out.push_back(L'.');
        else out.push_back(c);
    }
    flush();
    for (wchar_t& c : out) {
        if ((c >= L'a' && c <= L'z')) { c = static_cast<wchar_t>(c - L'a' + L'A'); break; }
        if (c >= L'A' && c <= L'Z') break;
    }
    return out;
}
