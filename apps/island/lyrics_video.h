// Song guesses for videos (YouTube and other sites in a browser). There the
// "title" is a whole headline, "Artist - Song (Official Video)" or
// "Song | Film | Singer", and the "artist" is only the channel that posted it.
#pragma once
#include <algorithm>
#include <cwctype>
#include <string>
#include <vector>

struct VideoSongGuess {
    std::wstring title;
    std::wstring artist;
};

inline std::wstring VideoLower(std::wstring s) {
    for (wchar_t& c : s) c = static_cast<wchar_t>(towlower(c));
    return s;
}

inline std::wstring VideoTrim(const std::wstring& s) {
    static const wchar_t* const kEdge = L" \t\r\n-:~\"'.,–—“”‘’";
    const size_t a = s.find_first_not_of(kEdge);
    if (a == std::wstring::npos) return std::wstring();
    const size_t b = s.find_last_not_of(kEdge);
    return s.substr(a, b - a + 1);
}

// Removes whole words only, so "Audio" goes but "Audioslave" stays.
inline void EraseVideoWords(std::wstring& text, const std::wstring& words) {
    for (;;) {
        const std::wstring lower = VideoLower(text);
        size_t at = lower.find(words);
        while (at != std::wstring::npos &&
               ((at > 0 && iswalnum(lower[at - 1])) ||
                (at + words.size() < lower.size() && iswalnum(lower[at + words.size()])))) {
            at = lower.find(words, at + 1);
        }
        if (at == std::wstring::npos) return;
        text.erase(at, words.size());
    }
}

inline std::wstring CleanVideoPart(std::wstring part) {
    // Bracketed notes are never part of the name searched for.
    for (size_t i = 0; i < part.size();) {
        const wchar_t open = part[i];
        const wchar_t close = open == L'(' ? L')' : open == L'[' ? L']' : open == L'{' ? L'}' : L'\0';
        const size_t end = close ? part.find(close, i + 1) : std::wstring::npos;
        if (end != std::wstring::npos) {
            part.erase(i, end - i + 1);
            continue;
        }
        ++i;
    }
    static const wchar_t* const kNoise[] = {
        L"official music video", L"official lyric video", L"official lyrics video", L"official video",
        L"official audio", L"music video", L"lyric video", L"lyrics video", L"video song",
        L"full video song", L"full video", L"full audio", L"full song", L"audio song", L"title track",
        L"with lyrics", L"lyrical", L"lyrics", L"official", L"visualizer", L"video", L"audio",
        L"4k", L"8k", L"hd"};
    for (const wchar_t* words : kNoise) EraseVideoWords(part, words);
    part = VideoTrim(part);
    // "Paniyon Sa Song" -> "Paniyon Sa"
    const std::wstring lower = VideoLower(part);
    if (lower.size() > 5 && lower.compare(lower.size() - 5, 5, L" song") == 0) part.resize(part.size() - 5);
    std::wstring out;
    for (wchar_t c : part) {
        if (c == L' ' && !out.empty() && out.back() == L' ') continue;
        out.push_back(c);
    }
    return VideoTrim(out);
}

inline std::wstring CleanVideoChannel(std::wstring channel) {
    for (const wchar_t* words : {L"official", L"topic", L"records", L"music"}) EraseVideoWords(channel, words);
    const std::wstring lower = VideoLower(channel);
    if (lower.size() > 4 && lower.compare(lower.size() - 4, 4, L"vevo") == 0) channel.resize(channel.size() - 4);
    return VideoTrim(channel);
}

inline std::vector<std::wstring> VideoTitleParts(const std::wstring& title) {
    static const wchar_t* const kSplit[] = {L"|", L"｜", L" - ", L" – ", L" — ",
                                            L" ~ ", L" // ", L": "};
    std::vector<std::wstring> parts;
    size_t from = 0;
    while (from <= title.size()) {
        size_t cut = std::wstring::npos, width = 0;
        for (const wchar_t* split : kSplit) {
            const size_t at = title.find(split, from);
            if (at < cut) {
                cut = at;
                width = std::wstring(split).size();
            }
        }
        const std::wstring part = CleanVideoPart(title.substr(from, cut == std::wstring::npos ? cut : cut - from));
        if (!part.empty()) parts.push_back(part);
        if (cut == std::wstring::npos) break;
        from = cut + width;
    }
    return parts;
}

// Most likely reading first. At most eight, to keep the requests few.
inline std::vector<VideoSongGuess> VideoSongGuesses(const std::wstring& title, const std::wstring& channel) {
    const std::vector<std::wstring> parts = VideoTitleParts(title);
    const std::wstring poster = CleanVideoChannel(channel);
    std::vector<VideoSongGuess> guesses;
    auto add = [&](const std::wstring& song, const std::wstring& artist) {
        if (song.size() < 2 || guesses.size() >= 8) return;
        for (const VideoSongGuess& g : guesses) {
            if (VideoLower(g.title) == VideoLower(song) && VideoLower(g.artist) == VideoLower(artist)) return;
        }
        guesses.push_back({song, artist});
    };
    if (parts.empty()) return guesses;
    // "Tu Jaane Na Full Video - Film | Actors | Singer": words like these mark the
    // first part as the song, so never ask for the film as if it were one.
    const std::wstring head = VideoLower(title.substr(0, std::min(
        {title.find(L'|'), title.find(L" - "), title.find(L" – "), title.size()})));
    for (const wchar_t* mark : {L"full video", L"full song", L"video song", L"full audio", L"audio song",
                                L"lyrical video"}) {
        if (head.find(mark) == std::wstring::npos || head.find(L": ") != std::wstring::npos) continue;
        for (size_t i = parts.size(); i-- > 1 && guesses.size() < 4;) add(parts[0], parts[i]);
        add(parts[0], L"");
        add(parts[0], poster);
        return guesses;
    }
    if (parts.size() >= 2) {
        add(parts[1], parts[0]);  // Artist - Song
        add(parts[0], parts[1]);  // Song - Artist
    }
    // "Film: Song | Actors | Singers": the song comes second and the singers
    // last, so ask for the song with them, then by name alone.
    if (parts.size() >= 3) {
        add(parts[1], parts.back());
        add(parts[1], L"");
    }
    add(parts[0], poster);
    if (parts.size() >= 3) add(parts[0], parts[2]);  // Song | Film | Singer
    add(parts[0], L"");
    return guesses;
}
