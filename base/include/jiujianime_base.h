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

#ifdef __cplusplus
}
#endif

#endif
