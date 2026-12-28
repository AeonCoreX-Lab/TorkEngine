// TorkEngine portability shim for building the pinned
// FidelityFX SDK v1.1.4 (MIT) component + Vulkan backend on
// Linux. Force-included (-include) into the SDK translation
// units by .github/workflows/native-fsr.yml; it changes no
// upstream source.
//
// The SDK is built with -fshort-wchar: its private context only
// fits the 512 KiB public context with the 2-byte wchar_t ABI it
// was designed for (4-byte wchar_t trips its static_assert).
// That has three consequences this shim absorbs:
//
// 1. MSVC-isms the SDK uses without guards: _countof, wcscpy_s,
//    strcpy_s, sprintf_s, wcstombs_s, and memcpy/floor/log2
//    without <cstring>/<cmath>.
// 2. glibc's wide-string functions (wcscmp, wcsncpy, ...) assume
//    4-byte wchar_t, so they must never touch the SDK's 2-byte
//    strings — the component matches pipeline binding names
//    with wcscmp, which would read past every name. The manual
//    2-byte implementations below replace them for the SDK
//    objects (inline, so every force-included TU agrees).
// 3. libstdc++ has no std::wstring_convert / std::codecvt_utf8
//    under -fshort-wchar, and std::basic_string<wchar_t> length
//    traits call the 4-byte wcslen. The backend's
//    ConvertUTF8ToUTF16/ConvertUTF16ToUTF8 helpers only need
//    from_bytes()/to_bytes() returning something with c_str(),
//    so a minimal converter with its own buffers is provided
//    in namespace std (only when wchar_t is 2 bytes, i.e. when
//    libstdc++ does not provide the real one).
#pragma once

#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cwchar>
#include <math.h>
#include <string>
#include <vector>

#ifndef FFX_UNUSED
#define FFX_UNUSED(x) (void)(x)
#endif
#ifndef _countof
#define _countof(a) (sizeof(a) / sizeof((a)[0]))
#endif

// --- 2-byte wide-string primitives (see note 2 above) ---

extern "C" inline int wcscmp(const wchar_t* a, const wchar_t* b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return int(*a) - int(*b);
}

inline int wcscpy_s(wchar_t* dst, std::size_t n, const wchar_t* src) {
    if (!dst || !src || n == 0) return 22;
    std::size_t i = 0;
    while (i + 1 < n && src[i]) {
        dst[i] = src[i];
        ++i;
    }
    dst[i] = L'\0';
    return src[i] ? 34 : 0;  // ERANGE if truncated
}

template <std::size_t N>
inline int wcscpy_s(wchar_t (&dst)[N], const wchar_t* src) {
    return wcscpy_s(dst, N, src);
}

// UTF-16 (2-byte wchar_t) to UTF-8, MSVC wcstombs_s signature.
inline int wcstombs_s(std::size_t* return_size, char* dst,
                      std::size_t dst_size, const wchar_t* src,
                      std::size_t count) {
    if (!src || (!dst && dst_size != 0)) return 22;
    std::size_t written = 0;
    for (std::size_t i = 0; i < count && src[i]; ++i) {
        uint32_t cp = uint32_t(src[i]);
        if (cp >= 0xD800 && cp <= 0xDBFF && i + 1 < count &&
            src[i + 1] >= 0xDC00 && src[i + 1] <= 0xDFFF) {
            cp = 0x10000 + ((cp - 0xD800) << 10) + (uint32_t(src[i + 1]) - 0xDC00);
            ++i;
        }
        char encoded[4];
        int len;
        if (cp < 0x80) {
            encoded[0] = char(cp);
            len = 1;
        } else if (cp < 0x800) {
            encoded[0] = char(0xC0 | (cp >> 6));
            encoded[1] = char(0x80 | (cp & 0x3F));
            len = 2;
        } else if (cp < 0x10000) {
            encoded[0] = char(0xE0 | (cp >> 12));
            encoded[1] = char(0x80 | ((cp >> 6) & 0x3F));
            encoded[2] = char(0x80 | (cp & 0x3F));
            len = 3;
        } else {
            encoded[0] = char(0xF0 | (cp >> 18));
            encoded[1] = char(0x80 | ((cp >> 12) & 0x3F));
            encoded[2] = char(0x80 | ((cp >> 6) & 0x3F));
            encoded[3] = char(0x80 | (cp & 0x3F));
            len = 4;
        }
        if (dst && written + std::size_t(len) + 1 > dst_size) {
            dst[written] = '\0';
            if (return_size) *return_size = written + 1;
            return 34;  // ERANGE
        }
        if (dst) std::memcpy(dst + written, encoded, std::size_t(len));
        written += std::size_t(len);
    }
    if (dst && dst_size) dst[written] = '\0';
    if (return_size) *return_size = written + 1;
    return 0;
}

// --- MSVC narrow-string helpers ---

inline int strcpy_s(char* dst, std::size_t n, const char* src) {
    if (!dst || !src || n == 0) return 22;
    std::size_t i = 0;
    while (i + 1 < n && src[i]) {
        dst[i] = src[i];
        ++i;
    }
    dst[i] = '\0';
    return src[i] ? 34 : 0;
}

template <std::size_t N>
inline int strcpy_s(char (&dst)[N], const char* src) {
    return strcpy_s(dst, N, src);
}

inline int sprintf_s(char* dst, std::size_t n, const char* format, ...) {
    va_list args;
    va_start(args, format);
    int result = std::vsnprintf(dst, n, format, args);
    va_end(args);
    return result;
}

template <std::size_t N>
inline int sprintf_s(char (&dst)[N], const char* format, ...) {
    va_list args;
    va_start(args, format);
    int result = std::vsnprintf(dst, N, format, args);
    va_end(args);
    return result;
}

// --- std::wstring_convert replacement (see note 3 above) ---
// libstdc++ only: libc++ (Android NDK) provides its own
// wstring_convert, and defining ours beside it is ambiguous
// (proven by the native-fsr android-arm64 CI job).

#if defined(__GLIBCXX__) && defined(__SIZEOF_WCHAR_T__) && __SIZEOF_WCHAR_T__ == 2
namespace std {

template <typename Codecvt, typename Elem = wchar_t>
class wstring_convert {
public:
    struct wide_string {
        std::vector<wchar_t> data{0};
        const wchar_t* c_str() const { return data.data(); }
    };
    struct narrow_string {
        std::vector<char> data{0};
        const char* c_str() const { return data.data(); }
    };

    wide_string from_bytes(const char* src) {
        wide_string out;
        out.data.clear();
        const auto* p = reinterpret_cast<const unsigned char*>(src);
        while (*p) {
            uint32_t cp;
            if (*p < 0x80) {
                cp = *p++;
            } else if ((*p & 0xE0) == 0xC0 && (p[1] & 0xC0) == 0x80) {
                cp = (uint32_t(p[0] & 0x1F) << 6) | (p[1] & 0x3F);
                p += 2;
            } else if ((*p & 0xF0) == 0xE0 && (p[1] & 0xC0) == 0x80 &&
                       (p[2] & 0xC0) == 0x80) {
                cp = (uint32_t(p[0] & 0x0F) << 12) |
                     (uint32_t(p[1] & 0x3F) << 6) | (p[2] & 0x3F);
                p += 3;
            } else if ((*p & 0xF8) == 0xF0 && (p[1] & 0xC0) == 0x80 &&
                       (p[2] & 0xC0) == 0x80 && (p[3] & 0xC0) == 0x80) {
                cp = (uint32_t(p[0] & 0x07) << 18) |
                     (uint32_t(p[1] & 0x3F) << 12) |
                     (uint32_t(p[2] & 0x3F) << 6) | (p[3] & 0x3F);
                p += 4;
            } else {
                cp = 0xFFFD;
                ++p;
            }
            if (cp >= 0x10000) {
                cp -= 0x10000;
                out.data.push_back(wchar_t(0xD800 + (cp >> 10)));
                out.data.push_back(wchar_t(0xDC00 + (cp & 0x3FF)));
            } else {
                out.data.push_back(wchar_t(cp));
            }
        }
        out.data.push_back(0);
        return out;
    }

    narrow_string to_bytes(const wchar_t* src) {
        narrow_string out;
        out.data.clear();
        std::size_t count = 0;
        while (src[count]) ++count;
        std::vector<char> buffer(count * 4 + 1);
        std::size_t written = 0;
        wcstombs_s(&written, buffer.data(), buffer.size(), src, count);
        out.data.assign(buffer.begin(),
                        buffer.begin() + (written ? written - 1 : 0));
        out.data.push_back(0);
        return out;
    }
};

}  // namespace std
#endif  // __GLIBCXX__ && __SIZEOF_WCHAR_T__ == 2
