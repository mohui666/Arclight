/* WineCX Mac driver bridge. Keep CoreGraphics references on this side of
 * the ABI. Rust may reorder rows but never dereferences an Apple object.
 * Based on Wine's display.c, Copyright 2003 Alexander James Pasadyn and
 * 2011-2013 Ken Thomases for CodeWeavers Inc., LGPL-2.1-or-later. */

struct arc_mode
{
    uint32_t width, height, pixels_w, pixels_h;
    uint32_t encoding, flags, bpp, traits;
    double refresh;
    uint32_t ordinal, reserved;
};
_Static_assert(sizeof(struct arc_mode) == 48 && offsetof(struct arc_mode, refresh) == 32 &&
               offsetof(struct arc_mode, ordinal) == 40, "arc-mac ABI");
extern size_t arc_mac_select(struct arc_mode *, size_t, int32_t, int32_t);

struct arc_encoding
{
    CFStringRef key;
    uint32_t bpp;
};

static CFArrayRef arc_filter_modes(CFArrayRef modes, const struct display_mode_descriptor *desc,
                                   BOOL include_unsupported, BOOL retina)
{
    CFIndex count = CFArrayGetCount(modes);
    CFMutableArrayRef output = NULL;
    struct arc_mode *rows;
    struct arc_encoding *encodings;
    size_t i, used = 0, kept;

    if (!count) return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks);
    if (count < 0 || count > UINT32_MAX) return NULL;
    rows = calloc(count, sizeof(*rows));
    encodings = calloc(count, sizeof(*encodings));
    if (!rows || !encodings) goto done;
    for (i = 0; i < count; i++)
    {
        CGDisplayModeRef mode = (CGDisplayModeRef)CFArrayGetValueAtIndex(modes, i);
        CFStringRef encoding = CGDisplayModeCopyPixelEncoding(mode);
        struct arc_mode *row = rows + i;
        size_t index;

        /* Keep different 64-bit encodings distinct. Typically only a handful
           of strings are shared by hundreds of low- and high-DPI modes. */
        if (encoding)
        {
            for (index = 0; index < used; index++)
                if (CFEqual(encoding, encodings[index].key)) break;
            if (index == used)
            {
                encodings[index].key = encoding;
                encodings[index].bpp = display_mode_bits_per_pixel(mode);
                used++;
            }
            else CFRelease(encoding);
            row->encoding = index + 1;
            row->bpp = encodings[index].bpp;
            if (desc && desc->pixel_encoding && display_mode_matches_descriptor(mode, desc))
                row->traits |= 1;
        }
        if (display_mode_is_supported(mode)) row->traits |= 2;
        if (CGDisplayModeIsUsableForDesktopGUI(mode)) row->traits |= 4;
        row->width = CGDisplayModeGetWidth(mode);
        row->height = CGDisplayModeGetHeight(mode);
        row->pixels_w = CGDisplayModeGetPixelWidth(mode);
        row->pixels_h = CGDisplayModeGetPixelHeight(mode);
        row->flags = CGDisplayModeGetIOFlags(mode) &
            (kDisplayModeInterlacedFlag | kDisplayModeStretchedFlag | kDisplayModeTelevisionFlag);
        row->refresh = CGDisplayModeGetRefreshRate(mode);
        row->ordinal = i;
    }

    kept = arc_mac_select(rows, count, include_unsupported, retina);
    output = CFArrayCreateMutable(NULL, kept, &kCFTypeArrayCallBacks);
    if (output)
        for (i = 0; i < kept; i++)
            CFArrayAppendValue(output, CFArrayGetValueAtIndex(modes, rows[i].ordinal));
done:
    for (i = 0; i < used; i++) CFRelease(encodings[i].key);
    free(encodings);
    free(rows);
    return output;
}

static CFArrayRef copy_display_modes(CGDirectDisplayID display, BOOL include_unsupported)
{
    CFArrayRef modes, output;
    struct display_mode_descriptor *desc;
    CFDictionaryRef options = CFDictionaryCreate(NULL, (const void **)&kCGDisplayShowDuplicateLowResolutionModes,
                                                (const void **)&kCFBooleanTrue, 1,
                                                &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    modes = CGDisplayCopyAllDisplayModes(display, options);
    if (options) CFRelease(options);
    if (!modes) return NULL;

    desc = create_original_display_mode_descriptor(display);
    output = arc_filter_modes(modes, desc, include_unsupported, retina_enabled);
    free_display_mode_descriptor(desc);
    CFRelease(modes);
    return output;
}
