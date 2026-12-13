#ifndef JIUJIANIME_ENGINE_H
#define JIUJIANIME_ENGINE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct JiujianIMEEngine JiujianIMEEngine;

enum JiujianIMEEngineStatus {
    JIUJIANIME_ENGINE_INVALID_ARGUMENT = -1,
    JIUJIANIME_ENGINE_BASE_ERROR = -2,
    JIUJIANIME_ENGINE_DICTIONARY_ERROR = -3,
    JIUJIANIME_ENGINE_CONFIG_ERROR = -4,
    JIUJIANIME_ENGINE_CONFIG_CONFLICT = -5,
    JIUJIANIME_ENGINE_FALLBACK_UNAVAILABLE = -6,
    JIUJIANIME_ENGINE_HANDLED = 1,
    JIUJIANIME_ENGINE_COMMITTED = 2,
    JIUJIANIME_ENGINE_RELEASED = 4,
    JIUJIANIME_ENGINE_FALLBACK = 8,
};

enum JiujianIMEEngineKey {
    JIUJIANIME_ENGINE_NUMPAD_0 = 0x100,
    JIUJIANIME_ENGINE_NUMPAD_1,
    JIUJIANIME_ENGINE_NUMPAD_2,
    JIUJIANIME_ENGINE_NUMPAD_3,
    JIUJIANIME_ENGINE_NUMPAD_4,
    JIUJIANIME_ENGINE_NUMPAD_5,
    JIUJIANIME_ENGINE_NUMPAD_6,
    JIUJIANIME_ENGINE_NUMPAD_7,
    JIUJIANIME_ENGINE_NUMPAD_8,
    JIUJIANIME_ENGINE_NUMPAD_9,
    JIUJIANIME_ENGINE_NUMPAD_SUBTRACT,
    JIUJIANIME_ENGINE_NUMPAD_ADD,
    JIUJIANIME_ENGINE_NUMPAD_ENTER,
    JIUJIANIME_ENGINE_NUMPAD_DIVIDE,
    JIUJIANIME_ENGINE_NUMPAD_MULTIPLY,
    JIUJIANIME_ENGINE_BACKSPACE,
};

enum JiujianIMEEngineText {
    JIUJIANIME_ENGINE_DIGITS = 0,
    JIUJIANIME_ENGINE_COMMITTED_TEXT = 1,
    JIUJIANIME_ENGINE_FALLBACK_IME = 2,
    JIUJIANIME_ENGINE_CANDIDATE_TEXT = 3,
    JIUJIANIME_ENGINE_CANDIDATE_PINYIN = 4,
    JIUJIANIME_ENGINE_CONFIRMED_PREFIX = 5,
};

enum JiujianIMEEngineCandidateKind {
    JIUJIANIME_ENGINE_SENTENCE = 1,
    JIUJIANIME_ENGINE_PHRASE = 2,
    JIUJIANIME_ENGINE_CHARACTER = 3,
    JIUJIANIME_ENGINE_PREDICTION = 4,
};

typedef struct JiujianIMEEngineState {
    uint32_t digits, cursor, listening, page, selected, candidates;
} JiujianIMEEngineState;

typedef struct JiujianIMEEngineCandidateInfo {
    uint32_t kind, consumed; /* Consumed input units, including separators. */
    int32_t score;
} JiujianIMEEngineCandidateInfo;

typedef struct JiujianIMEEnginePinyinInfo {
    uint32_t digit_end; /* Exclusive offset before any following separator. */
    int32_t penalty;
} JiujianIMEEnginePinyinInfo;

/* Calls on one handle must be serialized. Close it before unloading the DLL.
 * The matching Base DLL and .dict file are loaded from the Engine DLL's directory.
 * A NULL directory and zero length select the usual per-user configuration.
 * Otherwise pass a UTF-16 directory as a counted range without its terminator. */
uint32_t jiujianime_engine_abi_version(void);
int32_t jiujianime_engine_open(const uint16_t *config_directory, size_t length, JiujianIMEEngine **output);
void jiujianime_engine_close(JiujianIMEEngine *engine);

/* Translate physical keypad keys into the enum before calling. Pass VK_A to
 * VK_Z for alphabetic input. Other raw virtual keys pass through.
 * Pass monotonic milliseconds and set repeated for an auto-repeat keydown.
 * Call on the thread handling the key message so NumLock is read from its input
 * queue. With NumLock off, mapped keypad and editing keys pass through.
 * RELEASED pauses keypad handling until the caller calls resume.
 * FALLBACK leaves the original letter for the destination input method. */
int32_t jiujianime_engine_key(JiujianIMEEngine *engine, uint32_t key, uint64_t timestamp_ms, uint32_t repeated);
/* After FALLBACK, call on the destination application's TSF input thread,
 * then let that thread process the original key. Returns 0 on activation
 * or FALLBACK_UNAVAILABLE if neither profile could be activated. */
int32_t jiujianime_engine_activate_fallback(const JiujianIMEEngine *engine);
int32_t jiujianime_engine_commit(JiujianIMEEngine *engine, uint32_t index);
int32_t jiujianime_engine_reset(JiujianIMEEngine *engine);
int32_t jiujianime_engine_resume(JiujianIMEEngine *engine);
int32_t jiujianime_engine_reload(JiujianIMEEngine *engine);
int32_t jiujianime_engine_move_cursor(JiujianIMEEngine *engine, uint32_t position);

/* All offsets, pages and candidate indices are zero-based. Candidate indices
 * are local to the current page. Cursor positions count logical digits and
 * separators. A pinyin option identifies both a spelling and its digit span. */
int32_t jiujianime_engine_state(const JiujianIMEEngine *engine, JiujianIMEEngineState *output);
int32_t jiujianime_engine_candidate(const JiujianIMEEngine *engine, uint32_t index, JiujianIMEEngineCandidateInfo *output);
int32_t jiujianime_engine_pinyin_count(const JiujianIMEEngine *engine, uint32_t start);
intptr_t jiujianime_engine_pinyin(const JiujianIMEEngine *engine, uint32_t start, uint32_t index,
    JiujianIMEEnginePinyinInfo *info, uint8_t *output, size_t capacity);
int32_t jiujianime_engine_pin(JiujianIMEEngine *engine, uint32_t start, uint32_t index);
int32_t jiujianime_engine_unpin(JiujianIMEEngine *engine, uint32_t start);

/* Text is counted UTF-8. Query size with NULL and zero capacity, then supply
 * a buffer of that size. Small buffers are left untouched. No NUL is appended.
 * Read COMMITTED_TEXT after a key or commit returns the COMMITTED flag. */
intptr_t jiujianime_engine_text(const JiujianIMEEngine *engine, uint32_t field, uint32_t index, uint8_t *output, size_t capacity);
/* Returns exact entries, one word per line, for counted canonical pinyin.
 * Separate syllables with apostrophes, for example "ni'hao". */
intptr_t jiujianime_engine_lookup_pinyin(const JiujianIMEEngine *engine, const uint8_t *text, size_t length, uint8_t *output, size_t capacity);
intptr_t jiujianime_engine_learning_export(const JiujianIMEEngine *engine, uint8_t *output, size_t capacity);
int32_t jiujianime_engine_learning_import(JiujianIMEEngine *engine, const uint8_t *text, size_t length);

/* SQLite settings for Config:
 * engine.key_mapping maps physical keys in enum order to action numbers 0–15.
 * Actions 0–8 enter logical digits (0 is a separator), then previous/next page,
 * commit, previous/next candidate, double-press release, backspace.
 * Default CSV: 14,6,7,8,3,4,5,0,1,2,9,10,11,12,13,15
 * engine.page_size is 1–16 and defaults to 5. engine.abbreviation,
 * engine.completion, engine.fuzzy and engine.correction accept 0 or 1
 * and default to 1. engine.fallback_ime holds the preferred Windows InputMethodTip
 * (LANGID:{CLSID}{PROFILE-GUID}). If empty or unavailable, use Microsoft Pinyin.
 *
 * User lexicon interchange: UTF-8 TSV with a first line of
 * "JiujianIME user lexicon v1", then w<TAB>pinyin<TAB>word<TAB>count<TAB>UTC_day
 * or b<TAB>previous<TAB>word<TAB>count<TAB>UTC_day. UTC_day is days since
 * 1970-01-01. Use apostrophes between lower-case syllables and v for ü. */

#ifdef __cplusplus
}
#endif
#endif
