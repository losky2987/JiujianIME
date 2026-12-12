#ifndef JIUJIANIME_BASE_H
#define JIUJIANIME_BASE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define JIUJIANIME_BASE_NOT_FOUND (-1)
#define JIUJIANIME_BASE_INVALID_ARGUMENT (-2)
#define JIUJIANIME_BASE_DATABASE_ERROR (-3)

/* Keys and values are UTF-8 byte ranges. A zero-length range may be NULL. */
/* Get returns the byte count or a negative status. Pass NULL and capacity 0
 * to query the size. It writes the bytes only when the buffer is large enough
 * and appends no terminator. Check the returned size on every call. */
__declspec(dllimport) intptr_t jiujianime_base_config_get(
    const uint8_t *key, size_t key_length, uint8_t *output, size_t capacity);
__declspec(dllimport) intptr_t jiujianime_base_config_set(
    const uint8_t *key, size_t key_length, const uint8_t *value, size_t value_length);
__declspec(dllimport) intptr_t jiujianime_base_config_remove(
    const uint8_t *key, size_t key_length);

/* Returns 0 through 9 for VK_NUMPAD0 through VK_NUMPAD9, or -1 otherwise. */
__declspec(dllimport) int32_t jiujianime_base_numpad_digit(uint32_t virtual_key);
/* Pass thread ID 0 for the current thread. Returns 0 if no layout was found. */
__declspec(dllimport) uintptr_t jiujianime_base_keyboard_layout(uint32_t thread_id);
__declspec(dllimport) int32_t jiujianime_base_num_lock_enabled(void);

#define JIUJIANIME_BASE_UI_UNAVAILABLE (-4)
#define JIUJIANIME_BASE_UI_RENDER_ERROR (-5)
#define JIUJIANIME_BASE_UI_PRESENTED 1
#define JIUJIANIME_BASE_UI_ANIMATING 2

typedef struct JiujianIMEBaseUi JiujianIMEBaseUi;

typedef struct JiujianIMEBaseColor {
    uint8_t red, green, blue, alpha;
} JiujianIMEBaseColor;

typedef enum JiujianIMEBaseUiKind {
    JIUJIANIME_BASE_UI_COLUMN = 0,
    JIUJIANIME_BASE_UI_ROW = 1,
    JIUJIANIME_BASE_UI_TEXT = 2,
} JiujianIMEBaseUiKind;

typedef struct JiujianIMEBaseUiElement {
    size_t parent; /* Index of an earlier container, ignored for the root at index 0. */
    const uint8_t *text;
    size_t text_length;
    uint64_t key, action; /* Zero disables the key or click action. */
    uint32_t kind, transition_ms;
    float width, height, grow, padding, gap, radius, font_size;
    float opacity, offset_x, offset_y;
    JiujianIMEBaseColor foreground, background;
} JiujianIMEBaseUiElement;

/* HWND must stay valid through ui_close. Calls on the window thread must not be reentrant.
 * ui_open returns zero on success or a negative status and clears output on failure. */
__declspec(dllimport) int32_t jiujianime_base_ui_open(void *hwnd, JiujianIMEBaseUi **output);
__declspec(dllimport) void jiujianime_base_ui_close(JiujianIMEBaseUi *ui);

/* Client coordinates are pixels. Set opacity to 1 for an opaque element.
 * Use positive width, height, grow and font_size to override automatic layout.
 * Text uses UTF-8. Submit 1 to 4096 nodes with up to 64 nested levels below the root.
 * Returns a bitmask of PRESENTED and ANIMATING, or a negative status.
 * A zero PRESENTED flag means the frame was skipped. Submit again as the window redraws.
 * Repeat while ANIMATING is set and retain stable, unique keys for transitions. */
__declspec(dllimport) int32_t jiujianime_base_ui_render(
    JiujianIMEBaseUi *ui, const JiujianIMEBaseUiElement *elements, size_t count,
    JiujianIMEBaseColor background);
/* Returns the hit element's click action from the last presented frame, or zero. */
__declspec(dllimport) uint64_t jiujianime_base_ui_hit_test(
    const JiujianIMEBaseUi *ui, float x, float y);

#ifdef __cplusplus
}
#endif

#endif
