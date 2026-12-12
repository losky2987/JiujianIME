use super::{INVALID_ARGUMENT, MAX_NODES, UiElement, UiSession, render_elements, utf8};
use crate::ui_compose::controls::{Control, ControlEvent, ControlValue, Input, Key};
use crate::ui_renderer::Color;
use std::slice;

#[repr(C)]
pub struct UiControl {
    element_index: usize,
    kind: u32,
    flags: u32,
    placeholder: *const u8,
    placeholder_length: usize,
    selected_index: usize,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
}

impl UiControl {
    pub(super) fn disabled(&self) -> bool {
        self.flags & 1 != 0
    }

    pub(super) fn decode(&self, element: &UiElement) -> Option<Control> {
        let label = || unsafe { utf8(element.text, element.text_length) }.map(str::to_owned);
        let checked = self.flags & 2 != 0;
        Some(match self.kind {
            1 => Control::Button { label: label()? },
            2 => Control::CheckBox {
                label: label()?,
                checked,
            },
            3 => Control::Switch {
                label: label()?,
                checked,
            },
            4 => {
                let labels = unsafe { utf8(element.text, element.text_length) }?;
                let options: Vec<_> = labels.lines().map(str::to_owned).collect();
                let selected = (self.selected_index < options.len()).then_some(self.selected_index);
                Control::RadioGroup { options, selected }
            }
            5 => Control::TextInput {
                value: label()?,
                placeholder: unsafe { utf8(self.placeholder, self.placeholder_length) }?.to_owned(),
            },
            6 => Control::Slider {
                value: self.value,
                min: self.min,
                max: self.max,
                step: self.step,
            },
            7 => Control::ProgressBar {
                fraction: self.value,
            },
            8 => Control::Separator,
            _ => return None,
        })
    }
}

#[repr(C)]
pub struct UiInput {
    kind: u32,
    virtual_key: u32,
    modifiers: u32,
    x: f32,
    y: f32,
    text: *const u8,
    text_length: usize,
}

#[repr(C)]
#[derive(Default)]
pub struct UiEvent {
    action: u64,
    kind: u32,
    checked: u32,
    selected_index: usize,
    value: f32,
    text: *const u8,
    text_length: usize,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_ui_render_controls(
    session: *mut UiSession,
    elements: *const UiElement,
    count: usize,
    controls: *const UiControl,
    control_count: usize,
    background: Color,
) -> i32 {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return INVALID_ARGUMENT;
    };
    if elements.is_null() || !(1..=MAX_NODES).contains(&count) || control_count > count {
        return INVALID_ARGUMENT;
    }
    let elements = unsafe { slice::from_raw_parts(elements, count) };
    if control_count == 0 {
        return render_elements(session, elements, &[], background);
    }
    if controls.is_null() {
        return INVALID_ARGUMENT;
    }
    let controls = unsafe { slice::from_raw_parts(controls, control_count) };
    let mut by_index = vec![None; count];
    for control in controls {
        let Some(slot) = by_index.get_mut(control.element_index) else {
            return INVALID_ARGUMENT;
        };
        if slot.replace(control).is_some() {
            return INVALID_ARGUMENT;
        }
    }
    render_elements(session, elements, &by_index, background)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_ui_input(
    session: *mut UiSession,
    input: *const UiInput,
    output: *mut UiEvent,
) -> i32 {
    if output.is_null() {
        return INVALID_ARGUMENT;
    }
    unsafe { output.write(UiEvent::default()) };
    let (Some(session), Some(input)) = (unsafe { (session.as_mut(), input.as_ref()) }) else {
        return INVALID_ARGUMENT;
    };
    session.event_text.clear();
    let event = match input.kind {
        1 => Input::PointerDown {
            x: input.x,
            y: input.y,
        },
        2 => Input::PointerMove {
            x: input.x,
            y: input.y,
        },
        3 => Input::PointerUp {
            x: input.x,
            y: input.y,
        },
        4 => Input::PointerCancel,
        5 => {
            let Some(key) = virtual_key(input.virtual_key, input.modifiers & 1 != 0) else {
                return 0;
            };
            Input::Key(key)
        }
        6 => {
            let Some(text) = (unsafe { utf8(input.text, input.text_length) }) else {
                return INVALID_ARGUMENT;
            };
            Input::Text(text)
        }
        7 => Input::FocusLost,
        _ => return INVALID_ARGUMENT,
    };
    let Some(frame) = session.frame.as_mut() else {
        return 0;
    };
    let event = session.composer.handle_input(frame, event);
    let flags = i32::from(session.composer.needs_frame());
    if let Some(event) = event {
        unsafe { output.write(pack_event(event, &mut session.event_text)) };
        flags | 2
    } else {
        flags
    }
}

fn virtual_key(code: u32, shift: bool) -> Option<Key> {
    Some(match code {
        0x08 => Key::Backspace,
        0x09 => Key::Tab { reverse: shift },
        0x0d => Key::Enter,
        0x1b => Key::Escape,
        0x20 => Key::Space,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::Left,
        0x26 => Key::Up,
        0x27 => Key::Right,
        0x28 => Key::Down,
        0x2e => Key::Delete,
        _ => return None,
    })
}

fn pack_event(event: ControlEvent, storage: &mut String) -> UiEvent {
    let mut output = UiEvent {
        action: event.action,
        ..UiEvent::default()
    };
    output.kind = match event.value {
        ControlValue::Activated => 1,
        ControlValue::Checked(checked) => {
            output.checked = u32::from(checked);
            2
        }
        ControlValue::Selected(index) => {
            output.selected_index = index;
            3
        }
        ControlValue::TextChanged(text) => {
            *storage = text;
            output.text = storage.as_ptr();
            output.text_length = storage.len();
            4
        }
        ControlValue::ValueChanged(value) => {
            output.value = value;
            5
        }
        ControlValue::Submitted => 6,
    };
    output
}
