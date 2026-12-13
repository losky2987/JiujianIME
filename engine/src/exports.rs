use crate::decoder::lexical_weights;
use crate::dictionary::ROOT;
use crate::dictionary_format::MAX_WORD_SYLLABLES;
use crate::syllables::Syllables;
use crate::{Engine, Error, learning, runtime::Base};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::{ptr, slice, str};

#[repr(C)]
pub struct State {
    digits: u32,
    cursor: u32,
    listening: u32,
    page: u32,
    selected: u32,
    candidates: u32,
}

#[repr(C)]
pub struct CandidateInfo {
    kind: u32,
    consumed: u32,
    score: i32,
}

#[repr(C)]
pub struct PinyinInfo {
    digit_end: u32,
    penalty: i32,
}

fn status(result: Result<i32, Error>) -> i32 {
    result.unwrap_or_else(|error| error as i32)
}

unsafe fn session<'a>(engine: *mut Engine) -> Result<&'a mut Engine, Error> {
    unsafe { engine.as_mut() }.ok_or(Error::Invalid)
}

unsafe fn write_text(text: &str, output: *mut u8, capacity: usize) -> isize {
    if output.is_null() && capacity != 0 {
        return Error::Invalid as isize;
    }
    if !output.is_null() && capacity >= text.len() {
        unsafe { ptr::copy_nonoverlapping(text.as_ptr(), output, text.len()) };
    }
    text.len() as isize
}

#[unsafe(no_mangle)]
pub extern "C" fn jiujianime_engine_abi_version() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_open(
    config_directory: *const u16,
    length: usize,
    output: *mut *mut Engine,
) -> i32 {
    status((|| {
        let output = unsafe { output.as_mut() }.ok_or(Error::Invalid)?;
        *output = ptr::null_mut();
        let directory = if length == 0 {
            &[]
        } else {
            if config_directory.is_null() || length > 32_767 {
                return Err(Error::Invalid);
            }
            let directory = unsafe { slice::from_raw_parts(config_directory, length) };
            if directory.contains(&0) {
                return Err(Error::Invalid);
            }
            directory
        };
        let base = Base::open(jiujianime_engine_abi_version as *const _, directory)?;
        *output = Box::into_raw(Box::new(Engine::new(base)?));
        Ok(0)
    })())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_close(engine: *mut Engine) {
    if !engine.is_null() {
        unsafe { drop(Box::from_raw(engine)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_key(
    engine: *mut Engine,
    key: u32,
    timestamp_ms: u64,
    repeated: u32,
) -> i32 {
    status(
        unsafe { session(engine) }.and_then(|engine| engine.key(key, timestamp_ms, repeated != 0)),
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_activate_fallback(engine: *const Engine) -> i32 {
    status(
        unsafe { engine.as_ref() }
            .ok_or(Error::Invalid)
            .and_then(Engine::activate_fallback),
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_commit(engine: *mut Engine, index: u32) -> i32 {
    status(unsafe { session(engine) }.and_then(|engine| engine.commit(index as usize)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_reset(engine: *mut Engine) -> i32 {
    status(unsafe { session(engine) }.map(|engine| {
        engine.reset();
        0
    }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_resume(engine: *mut Engine) -> i32 {
    status(unsafe { session(engine) }.map(|engine| {
        engine.listening = true;
        engine.pending_release = None;
        0
    }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_reload(engine: *mut Engine) -> i32 {
    status(
        unsafe { session(engine) }
            .and_then(Engine::reload)
            .map(|()| 0),
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_move_cursor(engine: *mut Engine, position: u32) -> i32 {
    status((|| {
        let engine = unsafe { session(engine) }?;
        if position as usize > engine.input.digits.len() {
            return Err(Error::Invalid);
        }
        engine.input.cursor = position as usize;
        Ok(0)
    })())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_state(engine: *const Engine, output: *mut State) -> i32 {
    let (Some(engine), Some(output)) = (unsafe { (engine.as_ref(), output.as_mut()) }) else {
        return Error::Invalid as i32;
    };
    *output = State {
        digits: engine.input.digits.len() as u32,
        cursor: engine.input.cursor as u32,
        listening: u32::from(engine.listening),
        page: engine.candidates.page as u32,
        selected: engine.candidates.selected as u32,
        candidates: engine.candidates.page_slice().len() as u32,
    };
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_candidate(
    engine: *const Engine,
    index: u32,
    output: *mut CandidateInfo,
) -> i32 {
    let (Some(engine), Some(output)) = (unsafe { (engine.as_ref(), output.as_mut()) }) else {
        return Error::Invalid as i32;
    };
    let Some(candidate) = engine.candidates.page_slice().get(index as usize) else {
        return Error::Invalid as i32;
    };
    *output = CandidateInfo {
        kind: candidate.kind as u32,
        consumed: candidate.end as u32,
        score: candidate.score,
    };
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_pinyin_count(engine: *const Engine, start: u32) -> i32 {
    unsafe { engine.as_ref() }.map_or(Error::Invalid as i32, |engine| {
        engine.dag.edges(start as usize).len() as i32
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_pinyin(
    engine: *const Engine,
    start: u32,
    index: u32,
    info: *mut PinyinInfo,
    output: *mut u8,
    capacity: usize,
) -> isize {
    let Some(edge) = (unsafe { engine.as_ref() })
        .and_then(|engine| engine.dag.edges(start as usize).get(index as usize))
    else {
        return Error::Invalid as isize;
    };
    if let Some(info) = unsafe { info.as_mut() } {
        *info = PinyinInfo {
            digit_end: edge.digit_end as u32,
            penalty: edge.penalty,
        };
    }
    unsafe { write_text(edge.syllable, output, capacity) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_pin(engine: *mut Engine, start: u32, index: u32) -> i32 {
    status(
        unsafe { session(engine) }
            .and_then(|engine| engine.pin(start as usize, index as usize))
            .map(|()| 0),
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_unpin(engine: *mut Engine, start: u32) -> i32 {
    status(unsafe { session(engine) }.map(|engine| {
        engine.input.unpin(start as usize);
        engine.rebuild(start as usize);
        0
    }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_text(
    engine: *const Engine,
    field: u32,
    index: u32,
    output: *mut u8,
    capacity: usize,
) -> isize {
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return Error::Invalid as isize;
    };
    let text: Cow<'_, str> = match field {
        0 => engine
            .input
            .digits
            .iter()
            .map(|digit| char::from(b'0' + digit))
            .collect::<String>()
            .into(),
        1 => engine.committed.as_str().into(),
        2 => engine.settings.fallback.as_str().into(),
        3 | 4 => {
            let Some(candidate) = engine.candidates.page_slice().get(index as usize) else {
                return Error::Invalid as isize;
            };
            if field == 3 {
                candidate.word.as_str().into()
            } else {
                candidate.pinyin.as_str().into()
            }
        }
        5 => engine
            .input
            .confirmed
            .iter()
            .map(|(word, _)| word.as_str())
            .collect::<String>()
            .into(),
        _ => return Error::Invalid as isize,
    };
    unsafe { write_text(&text, output, capacity) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_lookup_pinyin(
    engine: *const Engine,
    text: *const u8,
    length: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return Error::Invalid as isize;
    };
    if text.is_null() || length == 0 || length >= MAX_WORD_SYLLABLES * 7 {
        return Error::Invalid as isize;
    }
    let Ok(pinyin) = str::from_utf8(unsafe { slice::from_raw_parts(text, length) }) else {
        return Error::Invalid as isize;
    };
    let syllables = pinyin.split('\'');
    if syllables.clone().count() > MAX_WORD_SYLLABLES
        || !syllables
            .into_iter()
            .all(|syllable| Syllables::global().contains(syllable))
    {
        return Error::Invalid as isize;
    }
    let dictionary = engine.base.dictionary();
    let node = dictionary.advance(ROOT, pinyin);
    let mut words: Vec<_> = lexical_weights(
        &dictionary,
        &engine.learning,
        node,
        pinyin,
        learning::today(),
    )
    .into_iter()
    .collect();
    words.sort_unstable_by_key(|&(word, weight)| (Reverse(weight), word));
    let text = words
        .into_iter()
        .map(|(word, _)| word)
        .collect::<Vec<_>>()
        .join("\n");
    unsafe { write_text(&text, output, capacity) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_learning_export(
    engine: *const Engine,
    output: *mut u8,
    capacity: usize,
) -> isize {
    let Some(engine) = (unsafe { engine.as_ref() }) else {
        return Error::Invalid as isize;
    };
    unsafe { write_text(&engine.learning.serialize(), output, capacity) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_engine_learning_import(
    engine: *mut Engine,
    text: *const u8,
    length: usize,
) -> i32 {
    status((|| {
        let engine = unsafe { session(engine) }?;
        if text.is_null() || length == 0 || length > learning::MAX_BYTES {
            return Err(Error::Invalid);
        }
        let text = str::from_utf8(unsafe { slice::from_raw_parts(text, length) })
            .map_err(|_| Error::Invalid)?;
        engine.import(text)?;
        Ok(0)
    })())
}
