//! Built-in controls with application-owned values and composable styles.

mod input;
pub use input::{ControlEvent, ControlValue, Input, Key};
pub(super) use input::{Interaction, Widget};

use super::{Computed, Style};
use crate::ui_renderer::{Color, Rect, Scene, Text};

const ACCENT: Color = Color::rgb(72, 131, 234);
const TRACK: Color = Color::rgb(78, 89, 106);
const FIELD: Color = Color::rgb(37, 45, 59);

/// Values are supplied by the application on each composition. Apply the
/// corresponding input events to them before rebuilding the view.
#[derive(Clone, Debug)]
pub enum Control {
    Button {
        label: String,
    },
    CheckBox {
        label: String,
        checked: bool,
    },
    Switch {
        label: String,
        checked: bool,
    },
    RadioGroup {
        options: Vec<String>,
        selected: Option<usize>,
    },
    TextInput {
        value: String,
        placeholder: String,
    },
    Slider {
        value: f32,
        min: f32,
        max: f32,
        step: f32,
    },
    /// Determinate progress in the range 0–1.
    ProgressBar {
        fraction: f32,
    },
    Separator,
}

#[derive(Clone, Copy, Default)]
pub(super) struct ControlVisual {
    focused: bool,
    hovered: bool,
    pressed: bool,
    caret: usize,
}

pub(super) struct Paint<'a> {
    pub bounds: Rect,
    pub inset: Rect,
    pub style: &'a Computed,
    pub color: Color,
    pub opacity: f32,
    pub state: ControlVisual,
}

impl Control {
    pub(crate) fn interactive(&self) -> bool {
        match self {
            Self::ProgressBar { .. } | Self::Separator => false,
            Self::RadioGroup { options, .. } => !options.is_empty(),
            Self::Slider { min, max, .. } => slider_range(*min, *max).is_some(),
            _ => true,
        }
    }

    pub(super) fn default_style(&self) -> Style {
        let (padding, radius) = match self {
            Self::Button { .. } => (8.0, 6.0),
            Self::TextInput { .. } => (6.0, 5.0),
            _ => return Style::default(),
        };
        Style {
            padding: Some(padding),
            corner_radius: Some(radius),
            background: Some(FIELD),
            ..Style::default()
        }
    }

    pub(super) fn preferred_height(&self, style: &Computed) -> f32 {
        let content = match self {
            Self::Button { .. } => style.font_size + 4.0,
            Self::TextInput { .. } => style.font_size + 8.0,
            Self::RadioGroup { options, .. } => {
                (style.font_size + 12.0).max(28.0) * options.len() as f32
            }
            Self::Slider { .. } => 28.0,
            Self::ProgressBar { .. } => 10.0,
            Self::Separator => 1.0,
            _ => (style.font_size + 12.0).max(28.0),
        };
        content + style.padding * 2.0
    }

    pub(super) fn paint(&self, scene: &mut Scene, paint: Paint<'_>) {
        let Paint {
            bounds,
            inset,
            style,
            color,
            opacity,
            state,
        } = paint;
        if opacity <= 0.0 || !bounds.is_visible() {
            return;
        }
        let accent = ACCENT.with_opacity(opacity);
        let track = TRACK.with_opacity(opacity);
        let draw_text = |scene: &mut Scene, area, content: &str, color, caret| {
            scene.text_with_caret(
                area,
                Text {
                    content: content.to_owned(),
                    color,
                    size: style.font_size,
                    family: style.font_family.to_string(),
                },
                caret,
            );
        };

        match self {
            Self::Button { label } => {
                if state.hovered || state.pressed {
                    let coverage = if state.pressed { 0.38 } else { 0.18 };
                    scene.rect(bounds, style.visual.radius, accent.with_opacity(coverage));
                }
                draw_text(scene, inset, label, color, None);
            }
            Self::CheckBox { label, checked } => {
                let (mark, label_area) = marker_areas(inset, 18.0, 18.0);
                scene.rect(mark, 4.0, if *checked { accent } else { track });
                if *checked {
                    draw_text(
                        scene,
                        inset_by(mark, 2.0),
                        "✓",
                        Color::WHITE.with_opacity(opacity),
                        None,
                    );
                }
                draw_text(scene, label_area, label, color, None);
            }
            Self::Switch { label, checked } => {
                let (mark, label_area) = marker_areas(inset, 34.0, 18.0);
                scene.rect(
                    mark,
                    mark.height / 2.0,
                    if *checked { accent } else { track },
                );
                let inside = inset_by(mark, 2.0);
                let size = inside.width.min(inside.height);
                let x = if *checked {
                    inside.x + inside.width - size
                } else {
                    inside.x
                };
                scene.rect(
                    Rect::new(x, inside.y, size, size),
                    size / 2.0,
                    Color::WHITE.with_opacity(opacity),
                );
                draw_text(scene, label_area, label, color, None);
            }
            Self::RadioGroup { options, selected } => {
                for (index, label) in options.iter().enumerate() {
                    let height = inset.height / options.len() as f32;
                    let row = Rect::new(
                        inset.x,
                        inset.y + height * index as f32,
                        inset.width,
                        height,
                    );
                    let (mark, label_area) = marker_areas(row, 16.0, 16.0);
                    scene.rect(
                        mark,
                        mark.height / 2.0,
                        if *selected == Some(index) {
                            accent
                        } else {
                            track
                        },
                    );
                    if *selected == Some(index) {
                        scene.rect(inset_by(mark, 4.0), 8.0, Color::WHITE.with_opacity(opacity));
                    }
                    draw_text(scene, label_area, label, color, None);
                }
            }
            Self::TextInput { value, placeholder } => {
                if value.is_empty() {
                    let area = if state.focused {
                        Rect::new(
                            inset.x + 3.0,
                            inset.y,
                            (inset.width - 3.0).max(0.0),
                            inset.height,
                        )
                    } else {
                        inset
                    };
                    draw_text(scene, area, placeholder, color.with_opacity(0.55), None);
                }
                if !value.is_empty() || state.focused {
                    draw_text(
                        scene,
                        inset,
                        value,
                        color,
                        state.focused.then_some(state.caret),
                    );
                }
            }
            Self::Slider {
                value, min, max, ..
            } => {
                let (left, span) = slider_axis(inset);
                let fraction = slider_range(*min, *max).map_or(0.0, |(min, width)| {
                    ((f64::from(*value) - min) / width) as f32
                });
                let center = inset.y + inset.height * 0.5;
                let height = 4.0_f32.min(inset.height);
                let rail = Rect::new(left, center - height / 2.0, span, height);
                let filled = unit(fraction) * span;
                scene.rect(rail, height / 2.0, track);
                scene.rect(
                    Rect::new(rail.x, rail.y, filled, rail.height),
                    height / 2.0,
                    accent,
                );
                let thumb = 14.0_f32.min(inset.width).min(inset.height);
                scene.rect(
                    Rect::new(
                        left + filled - thumb / 2.0,
                        center - thumb / 2.0,
                        thumb,
                        thumb,
                    ),
                    thumb / 2.0,
                    accent,
                );
            }
            Self::ProgressBar { fraction } => {
                scene.rect(inset, inset.height / 2.0, track);
                let fill = Rect::new(
                    inset.x,
                    inset.y,
                    inset.width * unit(*fraction),
                    inset.height,
                );
                scene.rect(fill, fill.height / 2.0, accent);
            }
            Self::Separator => {
                let y = inset.y + (inset.height - 1.0).max(0.0) * 0.5;
                scene.rect(
                    Rect::new(inset.x, y, inset.width, inset.height.min(1.0)),
                    0.0,
                    track,
                );
            }
        }
        if state.focused {
            outline(scene, bounds, accent);
        }
    }
}

fn outline(scene: &mut Scene, bounds: Rect, color: Color) {
    let Rect {
        x,
        y,
        width,
        height,
    } = bounds;
    let line = 1.0_f32.min(width).min(height);
    for edge in [
        Rect::new(x, y, width, line),
        Rect::new(x, y + height - line, width, line),
        Rect::new(x, y + line, line, (height - 2.0 * line).max(0.0)),
        Rect::new(
            x + width - line,
            y + line,
            line,
            (height - 2.0 * line).max(0.0),
        ),
    ] {
        scene.rect(edge, 0.0, color);
    }
}

fn marker_areas(area: Rect, width: f32, height: f32) -> (Rect, Rect) {
    let width = width.min(area.width);
    let height = height.min(area.height);
    let marker = Rect::new(area.x, area.y + (area.height - height) / 2.0, width, height);
    let offset = (width + 8.0).min(area.width);
    (
        marker,
        Rect::new(area.x + offset, area.y, area.width - offset, area.height),
    )
}

fn inset_by(area: Rect, amount: f32) -> Rect {
    Rect::new(
        area.x + amount,
        area.y + amount,
        (area.width - amount * 2.0).max(0.0),
        (area.height - amount * 2.0).max(0.0),
    )
}

fn slider_axis(inset: Rect) -> (f32, f32) {
    let radius = 7.0_f32.min(inset.width / 2.0).min(inset.height / 2.0);
    (inset.x + radius, inset.width - 2.0 * radius)
}

fn unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

fn slider_range(min: f32, max: f32) -> Option<(f64, f64)> {
    (min.is_finite() && max.is_finite() && min < max)
        .then(|| (f64::from(min), f64::from(max) - f64::from(min)))
}
