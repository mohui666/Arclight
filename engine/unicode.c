/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Keep the server's l_intl.nls semantics, including unpaired surrogates. */
#include <unicode.c>
void arc_fold(const WCHAR *src, WCHAR *key, size_t len)
{
    for (size_t i = 0; i < len; ++i) key[i] = to_lower(src[i]);
}
