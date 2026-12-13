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

typedef struct JiujianIMEBaseConfig JiujianIMEBaseConfig;
typedef struct JiujianIMEBaseMapping JiujianIMEBaseMapping;

/* Pass NULL and zero length for the default configuration directory. Other
 * paths are counted UTF-16 with no terminator. Serialize calls on each handle. */
__declspec(dllimport) JiujianIMEBaseConfig *jiujianime_base_config_open(
    const uint16_t *directory, size_t length);
__declspec(dllimport) void jiujianime_base_config_close(JiujianIMEBaseConfig *database);
__declspec(dllimport) intptr_t jiujianime_base_config_read(
    const JiujianIMEBaseConfig *database, const uint8_t *key, size_t key_length,
    uint8_t *output, size_t capacity);
/* Returns 1 on write, 0 on mismatch. NULL/0 means the setting must be absent.
 * A non-NULL zero-length expected value matches an existing empty setting. */
__declspec(dllimport) intptr_t jiujianime_base_config_compare_exchange(
    const JiujianIMEBaseConfig *database, const uint8_t *key, size_t key_length,
    const uint8_t *expected, size_t expected_length, const uint8_t *value, size_t value_length);

/* Maps a nonempty file read-only. Bytes remain valid until map_close. */
__declspec(dllimport) JiujianIMEBaseMapping *jiujianime_base_map_open(const uint16_t *path, size_t length);
__declspec(dllimport) const uint8_t *jiujianime_base_map_bytes(const JiujianIMEBaseMapping *mapping, size_t *length);
__declspec(dllimport) void jiujianime_base_map_close(JiujianIMEBaseMapping *mapping);

/* Returns 0 through 9 for VK_NUMPAD0 through VK_NUMPAD9, or -1 otherwise. */
__declspec(dllimport) int32_t jiujianime_base_numpad_digit(uint32_t virtual_key);
/* Pass thread ID 0 for the current thread. Returns 0 if no layout was found. */
__declspec(dllimport) uintptr_t jiujianime_base_keyboard_layout(uint32_t thread_id);
__declspec(dllimport) int32_t jiujianime_base_num_lock_enabled(void);
/* Activates an enabled Windows InputMethodTip on the calling input thread.
 * Returns 1 on activation, 0 if unavailable, -1 for an invalid identifier or
 * -2 on a TSF error. The identifier is a counted UTF-8 byte range. */
__declspec(dllimport) int32_t jiujianime_base_activate_input_profile(const uint8_t *tip, size_t length);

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
    JIUJIANIME_BASE_UI_CONTROL = 3,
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

typedef enum JiujianIMEBaseControlKind {
    JIUJIANIME_BASE_CONTROL_BUTTON = 1,
    JIUJIANIME_BASE_CONTROL_CHECKBOX = 2,
    JIUJIANIME_BASE_CONTROL_SWITCH = 3,
    JIUJIANIME_BASE_CONTROL_RADIO_GROUP = 4,
    JIUJIANIME_BASE_CONTROL_TEXT_INPUT = 5,
    JIUJIANIME_BASE_CONTROL_SLIDER = 6,
    JIUJIANIME_BASE_CONTROL_PROGRESS_BAR = 7,
    JIUJIANIME_BASE_CONTROL_SEPARATOR = 8,
} JiujianIMEBaseControlKind;

#define JIUJIANIME_BASE_CONTROL_DISABLED 1u
#define JIUJIANIME_BASE_CONTROL_CHECKED 2u

typedef struct JiujianIMEBaseUiControl {
    size_t element_index;
    uint32_t kind, flags;
    const uint8_t *placeholder;
    size_t placeholder_length;
    size_t selected_index; /* Zero-based, SIZE_MAX for no selection. */
    float value, min, max, step;
} JiujianIMEBaseUiControl;

/* Provide one control descriptor per UI_CONTROL element and stable, nonzero
 * keys and actions for interactive controls. Use the element's text for the
 * label, current input value, or newline-separated radio labels. Progress
 * uses value in [0, 1]. A nonpositive slider step gives continuous dragging.
 * Zero padding/radius and zero-alpha colors use the control's default style. */
__declspec(dllimport) int32_t jiujianime_base_ui_render_controls(
    JiujianIMEBaseUi *ui, const JiujianIMEBaseUiElement *elements, size_t count,
    const JiujianIMEBaseUiControl *controls, size_t control_count,
    JiujianIMEBaseColor background);

typedef enum JiujianIMEBaseInputKind {
    JIUJIANIME_BASE_INPUT_POINTER_DOWN = 1,
    JIUJIANIME_BASE_INPUT_POINTER_MOVE = 2,
    JIUJIANIME_BASE_INPUT_POINTER_UP = 3,
    JIUJIANIME_BASE_INPUT_POINTER_CANCEL = 4,
    JIUJIANIME_BASE_INPUT_KEY = 5,
    JIUJIANIME_BASE_INPUT_TEXT = 6,
    JIUJIANIME_BASE_INPUT_FOCUS_LOST = 7,
} JiujianIMEBaseInputKind;

#define JIUJIANIME_BASE_INPUT_SHIFT 1u
#define JIUJIANIME_BASE_INPUT_REDRAW 1
#define JIUJIANIME_BASE_INPUT_EVENT 2

typedef struct JiujianIMEBaseUiInput {
    uint32_t kind, virtual_key, modifiers;
    float x, y;
    const uint8_t *text;
    size_t text_length;
} JiujianIMEBaseUiInput;

typedef enum JiujianIMEBaseEventKind {
    JIUJIANIME_BASE_EVENT_ACTIVATED = 1,
    JIUJIANIME_BASE_EVENT_CHECKED = 2,
    JIUJIANIME_BASE_EVENT_SELECTED = 3,
    JIUJIANIME_BASE_EVENT_TEXT_CHANGED = 4,
    JIUJIANIME_BASE_EVENT_VALUE_CHANGED = 5,
    JIUJIANIME_BASE_EVENT_SUBMITTED = 6,
} JiujianIMEBaseEventKind;

typedef struct JiujianIMEBaseUiEvent {
    uint64_t action;
    uint32_t kind, checked;
    size_t selected_index;
    float value;
    const uint8_t *text;
    size_t text_length;
} JiujianIMEBaseUiEvent;

/* Send client coordinates, Win32 virtual keys, or committed UTF-8 text.
 * Forward drag events through pointer release/cancel and focus-loss events.
 * Returns REDRAW/EVENT flags or a negative status. Apply event values before
 * rebuilding the tree. Copy returned text before the next ui_input or ui_close. */
__declspec(dllimport) int32_t jiujianime_base_ui_input(
    JiujianIMEBaseUi *ui, const JiujianIMEBaseUiInput *input, JiujianIMEBaseUiEvent *event);

#ifdef __cplusplus
}
#endif

#endif
