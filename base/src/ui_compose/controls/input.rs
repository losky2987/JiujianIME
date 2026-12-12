use super::{Control, ControlVisual, slider_axis, slider_range, unit};
use crate::ui_compose::ComposedFrame;
use crate::ui_renderer::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab { reverse: bool },
    Enter,
    Space,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Delete,
}

#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    PointerDown {
        x: f32,
        y: f32,
    },
    PointerMove {
        x: f32,
        y: f32,
    },
    PointerUp {
        x: f32,
        y: f32,
    },
    PointerCancel,
    Key(Key),
    /// Committed UTF-8 text, including text from the host's IME or clipboard.
    Text(&'a str),
    FocusLost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ControlEvent {
    pub action: u64,
    pub value: ControlValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlValue {
    Activated,
    Checked(bool),
    Selected(usize),
    TextChanged(String),
    ValueChanged(f32),
    Submitted,
}

pub(in crate::ui_compose) struct Widget {
    pub key: u64,
    pub action: u64,
    pub inset: Rect,
    pub control: Control,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::ui_compose) struct Interaction {
    focused: Option<u64>,
    hovered: Option<u64>,
    pressed: Option<u64>,
    caret: usize,
}

impl Interaction {
    pub(in crate::ui_compose) fn visual(
        &self,
        key: Option<u64>,
        interactive: bool,
    ) -> ControlVisual {
        ControlVisual {
            focused: interactive && self.focused == key,
            hovered: interactive && self.hovered == key,
            pressed: interactive && self.pressed == key,
            caret: self.caret,
        }
    }

    pub(in crate::ui_compose) fn retain(&mut self, frame: &ComposedFrame) {
        let retained = |key: Option<u64>| {
            key.filter(|key| frame.widgets.iter().any(|widget| widget.key == *key))
        };
        self.focused = retained(self.focused);
        self.hovered = retained(self.hovered);
        self.pressed = retained(self.pressed);
        if let Some(Control::TextInput { value, .. }) = frame
            .widgets
            .iter()
            .find(|widget| Some(widget.key) == self.focused)
            .map(|widget| &widget.control)
        {
            self.caret = value.floor_char_boundary(self.caret);
        }
    }

    pub(in crate::ui_compose) fn dispatch(
        &mut self,
        frame: &mut ComposedFrame,
        input: Input<'_>,
    ) -> (bool, Option<ControlEvent>) {
        let before = *self;
        let widget_at = |frame: &ComposedFrame, x, y| frame.hit(x, y).and_then(|hit| hit.widget);
        let event = match input {
            Input::PointerDown { x, y } => {
                let index = widget_at(frame, x, y);
                self.pressed = index.map(|index| frame.widgets[index].key);
                self.hovered = self.pressed;
                self.focus(index.map(|index| &frame.widgets[index]));
                index.and_then(|index| frame.widgets[index].drag(x))
            }
            Input::PointerMove { x, y } => {
                self.hovered = widget_at(frame, x, y).map(|index| frame.widgets[index].key);
                frame
                    .widgets
                    .iter_mut()
                    .find(|widget| Some(widget.key) == self.pressed)
                    .and_then(|widget| widget.drag(x))
            }
            Input::PointerUp { x, y } => {
                self.hovered = widget_at(frame, x, y).map(|index| frame.widgets[index].key);
                self.pressed.take().and_then(|key| {
                    let widget = frame.widgets.iter_mut().find(|widget| widget.key == key)?;
                    if matches!(widget.control, Control::Slider { .. }) {
                        return widget.drag(x);
                    }
                    (Some(key) == self.hovered)
                        .then(|| widget.click(x, y))
                        .flatten()
                })
            }
            Input::PointerCancel => {
                self.pressed = None;
                self.hovered = None;
                None
            }
            Input::FocusLost | Input::Key(Key::Escape) => {
                *self = Self::default();
                None
            }
            Input::Key(Key::Tab { reverse }) => {
                self.tab(frame, reverse);
                None
            }
            Input::Key(key) => frame
                .widgets
                .iter_mut()
                .find(|widget| Some(widget.key) == self.focused)
                .and_then(|widget| widget.key_input(key, &mut self.caret)),
            Input::Text(text) => frame
                .widgets
                .iter_mut()
                .find(|widget| Some(widget.key) == self.focused)
                .and_then(|widget| widget.text_input(text, &mut self.caret)),
        };
        (*self != before, event)
    }

    fn focus(&mut self, widget: Option<&Widget>) {
        let key = widget.map(|widget| widget.key);
        if self.focused != key {
            self.focused = key;
            self.caret = match widget.map(|widget| &widget.control) {
                Some(Control::TextInput { value, .. }) => value.len(),
                _ => 0,
            };
        }
    }

    fn tab(&mut self, frame: &ComposedFrame, reverse: bool) {
        let count = frame.widgets.len();
        if count == 0 {
            self.focus(None);
            return;
        }
        let current = frame
            .widgets
            .iter()
            .position(|widget| Some(widget.key) == self.focused);
        let next = if reverse {
            current
                .and_then(|index| index.checked_sub(1))
                .unwrap_or(count - 1)
        } else {
            current.map_or(0, |index| (index + 1) % count)
        };
        self.focus(Some(&frame.widgets[next]));
    }
}

impl Widget {
    fn click(&mut self, x: f32, y: f32) -> Option<ControlEvent> {
        let value = match &mut self.control {
            Control::RadioGroup { options, selected } if self.inset.contains(x, y) => {
                let row_height = self.inset.height / options.len() as f32;
                select(
                    selected,
                    ((y - self.inset.y) / row_height) as usize,
                    options.len(),
                )?
            }
            control => activate(control)?,
        };
        Some(ControlEvent {
            action: self.action,
            value,
        })
    }

    fn drag(&mut self, x: f32) -> Option<ControlEvent> {
        let Control::Slider {
            value,
            min,
            max,
            step,
        } = &mut self.control
        else {
            return None;
        };
        let (start, width) = slider_axis(self.inset);
        let (base, range) = slider_range(*min, *max)?;
        if width <= 0.0 || !x.is_finite() {
            return None;
        }
        let fraction = unit((x - start) / width);
        let next = if fraction == 1.0 {
            f64::from(*max)
        } else {
            base + range * f64::from(fraction)
        };
        let value = slide(value, next, *min, *max, *step)?;
        Some(ControlEvent {
            action: self.action,
            value,
        })
    }

    fn key_input(&mut self, key: Key, caret: &mut usize) -> Option<ControlEvent> {
        let value = match &mut self.control {
            Control::TextInput { value, .. } => edit_key(value, caret, key)?,
            Control::RadioGroup { options, selected } => {
                let last = options.len().checked_sub(1)?;
                let current = selected.filter(|index| *index <= last);
                let index = match key {
                    Key::Left | Key::Up => current.map_or(last, |index| index.saturating_sub(1)),
                    Key::Right | Key::Down => {
                        current.map_or(0, |index| index.saturating_add(1).min(last))
                    }
                    Key::Home => 0,
                    Key::End => last,
                    Key::Space if current.is_none() => 0,
                    _ => return None,
                };
                select(selected, index, options.len())?
            }
            Control::Slider {
                value,
                min,
                max,
                step,
            } => {
                let (base, range) = slider_range(*min, *max)?;
                let stepped = step.is_finite() && *step > 0.0;
                let increment = if stepped {
                    f64::from(*step)
                } else {
                    range / 100.0
                };
                let upper = f64::from(*max);
                let current = if value.is_nan() {
                    base
                } else {
                    f64::from(*value).clamp(base, upper)
                };
                let next = match key {
                    Key::Left | Key::Down if stepped && current == upper => {
                        base + ((range / increment).ceil() - 1.0) * increment
                    }
                    Key::Left | Key::Down => current - increment,
                    Key::Right | Key::Up => current + increment,
                    Key::Home => base,
                    Key::End => upper,
                    _ => return None,
                };
                slide(value, next, *min, *max, *step)?
            }
            control if matches!(key, Key::Enter | Key::Space) => activate(control)?,
            _ => return None,
        };
        Some(ControlEvent {
            action: self.action,
            value,
        })
    }

    fn text_input(&mut self, text: &str, caret: &mut usize) -> Option<ControlEvent> {
        let Control::TextInput { value, .. } = &mut self.control else {
            return None;
        };
        let text: String = text.chars().filter(|ch| !ch.is_control()).collect();
        if text.is_empty() {
            return None;
        }
        *caret = value.floor_char_boundary(*caret);
        value.insert_str(*caret, &text);
        *caret += text.len();
        Some(ControlEvent {
            action: self.action,
            value: ControlValue::TextChanged(value.clone()),
        })
    }
}

fn edit_key(value: &mut String, caret: &mut usize, key: Key) -> Option<ControlValue> {
    *caret = value.floor_char_boundary(*caret);
    let previous = value[..*caret]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
        .unwrap_or(0);
    let next = *caret
        + value[*caret..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(0);
    match key {
        Key::Enter => return Some(ControlValue::Submitted),
        Key::Left => *caret = previous,
        Key::Right => *caret = next,
        Key::Home => *caret = 0,
        Key::End => *caret = value.len(),
        Key::Backspace if previous < *caret => {
            value.replace_range(previous..*caret, "");
            *caret = previous;
            return Some(ControlValue::TextChanged(value.clone()));
        }
        Key::Delete if next > *caret => {
            value.replace_range(*caret..next, "");
            return Some(ControlValue::TextChanged(value.clone()));
        }
        _ => {}
    }
    None
}

fn select(selected: &mut Option<usize>, index: usize, count: usize) -> Option<ControlValue> {
    if index >= count || *selected == Some(index) {
        return None;
    }
    *selected = Some(index);
    Some(ControlValue::Selected(index))
}

fn slide(value: &mut f32, next: f64, min: f32, max: f32, step: f32) -> Option<ControlValue> {
    let (min, max) = (f64::from(min), f64::from(max));
    let next = if next.is_nan() || next <= min {
        min
    } else if next >= max {
        max
    } else if step.is_finite() && step > 0.0 {
        let step = f64::from(step);
        (min + ((next - min) / step).round() * step).clamp(min, max)
    } else {
        next
    } as f32;
    if *value == next {
        return None;
    }
    *value = next;
    Some(ControlValue::ValueChanged(next))
}

fn activate(control: &mut Control) -> Option<ControlValue> {
    match control {
        Control::Button { .. } => Some(ControlValue::Activated),
        Control::CheckBox { checked, .. } | Control::Switch { checked, .. } => {
            *checked = !*checked;
            Some(ControlValue::Checked(*checked))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_compose::{ComposeError, Composer, Direction, Node, StyleSheet};
    use crate::ui_renderer::Color;
    use std::time::Instant;

    fn compose(composer: &mut Composer, root: &Node) -> Result<ComposedFrame, ComposeError> {
        composer.compose(
            root,
            &StyleSheet::default(),
            Rect::new(0.0, 0.0, 200.0, 180.0),
            Color::BLACK,
            Instant::now(),
        )
    }

    #[test]
    fn tab_skips_disabled_and_display_only_controls() -> Result<(), ComposeError> {
        let mut composer = Composer::default();
        let tree = Node::container(
            Direction::Column,
            vec![
                Node::control(
                    1,
                    Control::Button {
                        label: "Disabled".into(),
                    },
                )
                .disabled(true),
                Node::control(
                    2,
                    Control::CheckBox {
                        label: "Check".into(),
                        checked: false,
                    },
                ),
                Node::control(3, Control::ProgressBar { fraction: 0.5 }),
                Node::control(
                    4,
                    Control::Switch {
                        label: "Switch".into(),
                        checked: true,
                    },
                ),
                Node::control(5, Control::Separator),
                Node::control(
                    6,
                    Control::Button {
                        label: "Save".into(),
                    },
                ),
            ],
        );
        let mut frame = compose(&mut composer, &tree)?;
        assert_eq!(frame.hit_test(5.0, 5.0), None);
        for (action, value) in [
            (2, ControlValue::Checked(true)),
            (4, ControlValue::Checked(false)),
            (6, ControlValue::Activated),
        ] {
            assert_eq!(
                composer.handle_input(&mut frame, Input::Key(Key::Tab { reverse: false })),
                None
            );
            assert!(composer.needs_frame());
            assert_eq!(
                composer.handle_input(&mut frame, Input::Key(Key::Space)),
                Some(ControlEvent { action, value })
            );
        }
        composer.handle_input(&mut frame, Input::Key(Key::Tab { reverse: true }));
        assert_eq!(
            composer.handle_input(&mut frame, Input::Key(Key::Enter)),
            Some(ControlEvent {
                action: 4,
                value: ControlValue::Checked(true)
            })
        );
        Ok(())
    }

    #[test]
    fn text_input_keeps_utf8_boundaries_between_frames() -> Result<(), ComposeError> {
        let mut composer = Composer::default();
        let mut frame = compose(
            &mut composer,
            &Node::control(
                9,
                Control::TextInput {
                    value: "甲乙".into(),
                    placeholder: String::new(),
                },
            ),
        )?;
        composer.handle_input(&mut frame, Input::PointerDown { x: 8.0, y: 8.0 });
        composer.handle_input(&mut frame, Input::Key(Key::Left));
        for (input, value) in [
            (Input::Text("拼\n音"), "甲拼音乙"),
            (Input::Key(Key::Backspace), "甲拼乙"),
            (Input::Key(Key::Delete), "甲拼"),
        ] {
            assert_eq!(
                composer.handle_input(&mut frame, input),
                Some(ControlEvent {
                    action: 9,
                    value: ControlValue::TextChanged(value.into()),
                })
            );
        }
        assert_eq!(
            composer.handle_input(&mut frame, Input::Key(Key::Enter)),
            Some(ControlEvent {
                action: 9,
                value: ControlValue::Submitted
            })
        );
        composer.handle_input(&mut frame, Input::FocusLost);
        assert_eq!(
            composer.handle_input(&mut frame, Input::Text("ignored")),
            None
        );
        Ok(())
    }

    #[test]
    fn radio_selection_and_slider_drag_report_values() -> Result<(), ComposeError> {
        let mut composer = Composer::default();
        let tree = Node::container(
            Direction::Row,
            vec![
                Node::control(
                    1,
                    Control::RadioGroup {
                        options: vec!["First".into(), "Second".into()],
                        selected: None,
                    },
                ),
                Node::control(
                    2,
                    Control::Slider {
                        value: 10.0,
                        min: 10.0,
                        max: 113.0,
                        step: 10.0,
                    },
                ),
            ],
        );
        let mut frame = compose(&mut composer, &tree)?;
        let mut send = |input| composer.handle_input(&mut frame, input);
        assert_eq!(send(Input::PointerDown { x: 15.0, y: 130.0 }), None);
        assert_eq!(
            send(Input::PointerUp { x: 15.0, y: 130.0 }),
            Some(ControlEvent {
                action: 1,
                value: ControlValue::Selected(1)
            })
        );
        assert_eq!(
            send(Input::Key(Key::Up)),
            Some(ControlEvent {
                action: 1,
                value: ControlValue::Selected(0)
            })
        );
        assert_eq!(
            send(Input::PointerDown { x: 150.0, y: 20.0 }),
            Some(ControlEvent {
                action: 2,
                value: ControlValue::ValueChanged(60.0)
            })
        );
        assert_eq!(
            send(Input::PointerMove { x: 240.0, y: -10.0 }),
            Some(ControlEvent {
                action: 2,
                value: ControlValue::ValueChanged(113.0)
            })
        );
        assert_eq!(send(Input::PointerUp { x: 240.0, y: -10.0 }), None);
        assert_eq!(
            send(Input::Key(Key::Left)),
            Some(ControlEvent {
                action: 2,
                value: ControlValue::ValueChanged(110.0)
            })
        );
        Ok(())
    }
}
