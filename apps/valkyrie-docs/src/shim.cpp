// A small C interface over poppler-cpp for Forseti (valkyrie-docs).
//
// poppler-cpp keeps a stable ABI (libpoppler-cpp.so.3), unlike poppler's core library, whose
// soname changes with most releases: Forseti uses only this. Nothing here throws across the C
// boundary, and every string or picture handed out is freed with forseti_free.

#include <poppler-document.h>
#include <poppler-global.h>
#include <poppler-image.h>
#include <poppler-page-renderer.h>
#include <poppler-page.h>

#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

namespace {

void quiet(const std::string &, void *) {}

char *copy_out(const std::string &s, size_t *len) {
    char *out = static_cast<char *>(std::malloc(s.size() + 1));
    if (!out) return nullptr;
    std::memcpy(out, s.data(), s.size());
    out[s.size()] = 0;
    if (len) *len = s.size();
    return out;
}

std::string utf8(const poppler::ustring &u) {
    poppler::byte_array bytes = u.to_utf8();
    return std::string(bytes.begin(), bytes.end());
}

// Tabs and line ends would break the lines the Rust side reads.
std::string flat(std::string s) {
    for (char &c : s)
        if (c == '\t' || c == '\n' || c == '\r') c = ' ';
    return s;
}

poppler::rotation_enum rotation(int degrees) {
    switch (((degrees % 360) + 360) % 360) {
    case 90: return poppler::rotate_90;
    case 180: return poppler::rotate_180;
    case 270: return poppler::rotate_270;
    default: return poppler::rotate_0;
    }
}

struct Doc {
    std::unique_ptr<poppler::document> doc;
    std::vector<std::unique_ptr<poppler::page>> pages;

    poppler::page *page(int index) {
        if (index < 0 || index >= (int)pages.size()) return nullptr;
        if (!pages[index]) pages[index].reset(doc->create_page(index));
        return pages[index].get();
    }
};

} // namespace

extern "C" {

// 0: opened; 1: needs a (different) password; 2: could not be read.
int forseti_open(const char *path, const char *password, Doc **out) {
    *out = nullptr;
    try {
        poppler::set_debug_error_function(quiet, nullptr);
        std::unique_ptr<poppler::document> doc(poppler::document::load_from_file(path));
        if (!doc) return 2;
        // unlock() answers whether the document is still locked.
        if (doc->is_locked()) {
            std::string pw = password ? password : "";
            if (pw.empty() || doc->unlock(pw, pw)) return 1;
        }
        Doc *d = new Doc();
        d->pages.resize(doc->pages());
        d->doc = std::move(doc);
        *out = d;
        return 0;
    } catch (...) {
        return 2;
    }
}

void forseti_close(Doc *d) { delete d; }

void forseti_free(void *p) { std::free(p); }

int forseti_pages(Doc *d) { return d ? (int)d->pages.size() : 0; }

char *forseti_title(Doc *d, size_t *len) {
    try {
        return copy_out(flat(utf8(d->doc->get_title())), len);
    } catch (...) {
        return nullptr;
    }
}

// The page's size in points as it is shown (its own turn applied), and its label ("iv").
int forseti_page_size(Doc *d, int index, double *width, double *height) {
    try {
        poppler::page *p = d->page(index);
        if (!p) return 0;
        poppler::rectf r = p->page_rect();
        bool turned = p->orientation() == poppler::page::landscape || p->orientation() == poppler::page::seascape;
        *width = turned ? r.height() : r.width();
        *height = turned ? r.width() : r.height();
        return 1;
    } catch (...) {
        return 0;
    }
}

char *forseti_label(Doc *d, int index, size_t *len) {
    try {
        poppler::page *p = d->page(index);
        if (!p) return nullptr;
        return copy_out(flat(utf8(p->label())), len);
    } catch (...) {
        return nullptr;
    }
}

// Draws a page at `dpi`, turned by `degrees`, as RGBA bytes (width * height * 4).
unsigned char *forseti_render(Doc *d, int index, double dpi, int degrees, int *width, int *height) {
    try {
        poppler::page *p = d->page(index);
        if (!p) return nullptr;
        poppler::page_renderer renderer;
        renderer.set_render_hint(poppler::page_renderer::antialiasing, true);
        renderer.set_render_hint(poppler::page_renderer::text_antialiasing, true);
        renderer.set_render_hint(poppler::page_renderer::text_hinting, true);
        renderer.set_image_format(poppler::image::format_argb32);
        renderer.set_paper_color(0xffffffff);
        poppler::image img = renderer.render_page(p, dpi, dpi, -1, -1, -1, -1, rotation(degrees));
        if (!img.is_valid()) return nullptr;
        int w = img.width(), h = img.height(), stride = img.bytes_per_row();
        unsigned char *out = static_cast<unsigned char *>(std::malloc((size_t)w * h * 4));
        if (!out) return nullptr;
        const unsigned char *src = reinterpret_cast<const unsigned char *>(img.const_data());
        for (int y = 0; y < h; y++) {
            const unsigned char *row = src + (size_t)y * stride;
            unsigned char *dst = out + (size_t)y * w * 4;
            for (int x = 0; x < w; x++) {
                // ARGB32 in memory on little-endian machines: B, G, R, A.
                dst[x * 4 + 0] = row[x * 4 + 2];
                dst[x * 4 + 1] = row[x * 4 + 1];
                dst[x * 4 + 2] = row[x * 4 + 0];
                dst[x * 4 + 3] = row[x * 4 + 3];
            }
        }
        *width = w;
        *height = h;
        return out;
    } catch (...) {
        return nullptr;
    }
}

// The page's words, one a line: "x\ty\twidth\theight\tword", in points from the top left of
// the page as shown.
char *forseti_words(Doc *d, int index, size_t *len) {
    try {
        poppler::page *p = d->page(index);
        if (!p) return nullptr;
        std::string out;
        for (const poppler::text_box &box : p->text_list()) {
            poppler::rectf r = box.bbox();
            out += std::to_string(r.x()) + "\t" + std::to_string(r.y()) + "\t" + std::to_string(r.width()) + "\t" +
                   std::to_string(r.height()) + "\t" + flat(utf8(box.text())) + "\n";
        }
        return copy_out(out, len);
    } catch (...) {
        return nullptr;
    }
}

// Every place `query` is found on the page, one a line: "x\ty\twidth\theight", in points from
// the top left. Case is ignored unless `match_case`.
char *forseti_search(Doc *d, int index, const char *query, int match_case, size_t *len) {
    try {
        poppler::page *p = d->page(index);
        if (!p) return nullptr;
        poppler::ustring q = poppler::ustring::from_utf8(query);
        poppler::case_sensitivity_enum cs = match_case ? poppler::case_sensitive : poppler::case_insensitive;
        std::string out;
        poppler::rectf r;
        poppler::page::search_direction_enum dir = poppler::page::search_from_top;
        double last_x = -1, last_y = -1;
        for (int found = 0; found < 2000 && p->search(q, r, dir, cs); found++) {
            if (r.x() == last_x && r.y() == last_y) break;
            last_x = r.x();
            last_y = r.y();
            out += std::to_string(r.x()) + "\t" + std::to_string(r.y()) + "\t" + std::to_string(r.width()) + "\t" +
                   std::to_string(r.height()) + "\n";
            dir = poppler::page::search_next_result;
        }
        return copy_out(out, len);
    } catch (...) {
        return nullptr;
    }
}

} // extern "C"
