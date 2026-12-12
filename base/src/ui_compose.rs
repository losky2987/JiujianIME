//! Declarative UI composition with component trees, styles, state and transitions.

pub mod controls;

use crate::ui_renderer::{Color, Rect, Scene, Text};
use controls::{Control, ControlEvent, Input, Interaction, Paint, Widget};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A component owns its props and state and describes its current view as a node.
pub trait Component {
    fn view(&self) -> Node;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    Row,
    #[default]
    Column,
}

#[derive(Clone, Debug)]
pub struct Node {
    key: Option<u64>,
    action: Option<u64>,
    disabled: bool,
    classes: Vec<String>,
    style: Style,
    transition: Option<Transition>,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    Container(Direction, Vec<Node>),
    Label(String),
    Control(Control),
}

impl Node {
    pub fn container(direction: Direction, children: Vec<Node>) -> Self {
        Self::new(Kind::Container(direction, children))
    }

    pub fn label(text: impl Into<String>) -> Self {
        Self::new(Kind::Label(text.into()))
    }

    /// Builds a control with a stable key and event ID.
    pub fn control(id: u64, control: Control) -> Self {
        Self::from_control(control).key(id).on_click(id)
    }

    pub(crate) fn from_control(control: Control) -> Self {
        Self::new(Kind::Control(control))
    }

    /// Marks the node as disabled while keeping it in the layout.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    fn new(kind: Kind) -> Self {
        Self {
            key: None,
            action: None,
            disabled: false,
            classes: Vec::new(),
            style: Style::default(),
            transition: None,
            kind,
        }
    }

    pub fn key(mut self, key: u64) -> Self {
        self.key = Some(key);
        self
    }

    pub fn on_click(mut self, action: u64) -> Self {
        self.action = Some(action);
        self
    }

    pub fn class(mut self, name: impl Into<String>) -> Self {
        self.classes.push(name.into());
        self
    }

    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Applies transitions to visual changes. Keep the node's key stable across frames.
    pub fn transition(mut self, transition: Transition) -> Self {
        self.transition = Some(transition);
        self
    }

    fn validate_keys(&self, keys: &mut HashSet<u64>) -> Result<(), ComposeError> {
        if let Some(key) = self.key
            && !keys.insert(key)
        {
            return Err(ComposeError::DuplicateKey(key));
        }
        if let Kind::Container(_, children) = &self.kind {
            for child in children {
                child.validate_keys(keys)?;
            }
        }
        Ok(())
    }
}

/// Style properties in client pixels. An unset property leaves earlier styles in effect.
#[derive(Clone, Debug, Default)]
pub struct Style {
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub grow: Option<f32>,
    pub padding: Option<f32>,
    pub gap: Option<f32>,
    pub background: Option<Color>,
    pub color: Option<Color>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub corner_radius: Option<f32>,
    pub opacity: Option<f32>,
    pub offset_x: Option<f32>,
    pub offset_y: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct StyleSheet(BTreeMap<String, Style>);

impl StyleSheet {
    pub fn insert(&mut self, name: impl Into<String>, style: Style) {
        self.0.insert(name.into(), style);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    Linear,
    #[default]
    EaseInOut,
}

#[derive(Clone, Copy, Debug)]
pub struct Transition {
    pub duration: Duration,
    pub easing: Easing,
}

impl Transition {
    pub fn new(duration: Duration) -> Self {
        Self {
            duration,
            easing: Easing::default(),
        }
    }
}

/// Mutable component state. A change requests another frame from its composer.
pub struct Signal<T> {
    value: Rc<RefCell<T>>,
    dirty: Rc<Cell<bool>>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self {
            value: Rc::clone(&self.value),
            dirty: Rc::clone(&self.dirty),
        }
    }
}

impl<T> Signal<T> {
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.value.borrow().clone()
    }

    pub fn set(&self, value: T) {
        self.update(|current| *current = value);
    }

    pub fn update(&self, change: impl FnOnce(&mut T)) {
        self.dirty.set(true);
        change(&mut self.value.borrow_mut());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeError {
    DuplicateKey(u64),
}

impl std::fmt::Display for ComposeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateKey(key) => write!(formatter, "duplicate UI component key {key}"),
        }
    }
}

impl std::error::Error for ComposeError {}

pub struct ComposedFrame {
    pub scene: Scene,
    pub animating: bool,
    hits: Vec<Hit>,
    widgets: Vec<Widget>,
}

struct Hit {
    bounds: Rect,
    action: u64,
    widget: Option<usize>,
}

impl ComposedFrame {
    /// Resolves the foremost click target in composition order.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<u64> {
        self.hit(x, y).map(|hit| hit.action)
    }

    fn hit(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits.iter().rev().find(|hit| hit.bounds.contains(x, y))
    }
}

#[derive(Default)]
pub struct Composer {
    transitions: HashMap<u64, Track>,
    dirty: Rc<Cell<bool>>,
    animating: bool,
    interaction: Interaction,
}

impl Composer {
    pub fn signal<T>(&self, value: T) -> Signal<T> {
        Signal {
            value: Rc::new(RefCell::new(value)),
            dirty: Rc::clone(&self.dirty),
        }
    }

    /// Returns true after a signal changes or while a keyed transition is active.
    pub fn needs_frame(&self) -> bool {
        self.dirty.get() || self.animating
    }

    /// Handles input for a composed frame. Apply returned values to application
    /// state before rebuilding the tree. The frame also tracks successive edits
    /// so multiple input messages can be handled between redraws.
    pub fn handle_input(
        &mut self,
        frame: &mut ComposedFrame,
        input: Input<'_>,
    ) -> Option<ControlEvent> {
        let (changed, event) = self.interaction.dispatch(frame, input);
        if changed || event.is_some() {
            self.dirty.set(true);
        }
        event
    }

    /// Lays out the tree in client pixels and samples its transitions at `now`.
    ///
    /// Rebuild the node tree from current state after a signal changes. Pass the
    /// resulting scene to the renderer and use `hit_test` to route mouse clicks.
    pub fn compose(
        &mut self,
        root: &Node,
        stylesheet: &StyleSheet,
        bounds: Rect,
        background: Color,
        now: Instant,
    ) -> Result<ComposedFrame, ComposeError> {
        let mut keys = HashSet::new();
        root.validate_keys(&mut keys)?;
        self.transitions.retain(|key, _| keys.contains(key));

        let mut frame = ComposedFrame {
            scene: Scene::new(background),
            animating: false,
            hits: Vec::new(),
            widgets: Vec::new(),
        };
        let style = Computed::resolve(root, stylesheet, &Computed::default());
        let bounds = Rect::new(
            bounds.x,
            bounds.y,
            constrained(bounds.width, style.width),
            constrained(bounds.height, style.height),
        );
        let mut layout = Layout {
            transitions: &mut self.transitions,
            stylesheet,
            frame: &mut frame,
            now,
            interaction: &self.interaction,
        };
        layout.place(root, &style, bounds, 1.0);
        self.interaction.retain(&frame);
        self.animating = frame.animating;
        self.dirty.set(false);
        Ok(frame)
    }
}

#[derive(Clone)]
struct Computed {
    width: Option<f32>,
    height: Option<f32>,
    grow: Option<f32>,
    padding: f32,
    gap: f32,
    visual: Visual,
    font_family: Rc<str>,
    font_size: f32,
}

impl Default for Computed {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            grow: None,
            padding: 0.0,
            gap: 0.0,
            visual: Visual {
                background: Color::TRANSPARENT,
                color: Color::WHITE,
                radius: 0.0,
                opacity: 1.0,
                x: 0.0,
                y: 0.0,
            },
            font_family: Rc::from("Segoe UI"),
            font_size: 16.0,
        }
    }
}

impl Computed {
    fn resolve(node: &Node, sheet: &StyleSheet, parent: &Self) -> Self {
        let mut result = Self::default();
        result.visual.color = parent.visual.color;
        result.font_size = parent.font_size;
        result.font_family = Rc::clone(&parent.font_family);
        if let Kind::Control(control) = &node.kind {
            result.apply(&control.default_style());
        }
        for style in node
            .classes
            .iter()
            .filter_map(|class| sheet.0.get(class))
            .chain([&node.style])
        {
            result.apply(style);
        }
        result
    }

    fn apply(&mut self, style: &Style) {
        self.width = valid(style.width).or(self.width);
        self.height = valid(style.height).or(self.height);
        self.grow = valid(style.grow).or(self.grow);
        self.padding = valid(style.padding).unwrap_or(self.padding);
        self.gap = valid(style.gap).unwrap_or(self.gap);
        self.visual.background = style.background.unwrap_or(self.visual.background);
        self.visual.color = style.color.unwrap_or(self.visual.color);
        self.visual.radius = valid(style.corner_radius).unwrap_or(self.visual.radius);
        self.visual.opacity = valid(style.opacity)
            .map(|value| value.min(1.0))
            .unwrap_or(self.visual.opacity);
        self.visual.x = style
            .offset_x
            .filter(|value| value.is_finite())
            .unwrap_or(self.visual.x);
        self.visual.y = style
            .offset_y
            .filter(|value| value.is_finite())
            .unwrap_or(self.visual.y);
        self.font_size = valid(style.font_size).unwrap_or(self.font_size);
        if let Some(font) = &style.font_family {
            self.font_family = Rc::from(font.as_str());
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Visual {
    background: Color,
    color: Color,
    radius: f32,
    opacity: f32,
    x: f32,
    y: f32,
}

impl Visual {
    fn interpolate(self, to: Self, amount: f32) -> Self {
        let interpolate = |from: f32, to: f32| from * (1.0 - amount) + to * amount;
        let color = |from: Color, to: Color| {
            let component = |from, to| interpolate(f32::from(from), f32::from(to)).round() as u8;
            Color {
                red: component(from.red, to.red),
                green: component(from.green, to.green),
                blue: component(from.blue, to.blue),
                alpha: component(from.alpha, to.alpha),
            }
        };
        Self {
            background: color(self.background, to.background),
            color: color(self.color, to.color),
            radius: interpolate(self.radius, to.radius),
            opacity: interpolate(self.opacity, to.opacity),
            x: interpolate(self.x, to.x),
            y: interpolate(self.y, to.y),
        }
    }
}

struct Track {
    from: Visual,
    to: Visual,
    start: Instant,
    transition: Option<Transition>,
}

impl Track {
    fn sample(&self, now: Instant) -> (Visual, bool) {
        let Some(transition) = self.transition else {
            return (self.to, false);
        };
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= transition.duration || self.from == self.to {
            return (self.to, false);
        }
        let amount = elapsed.as_secs_f32() / transition.duration.as_secs_f32();
        let amount = match transition.easing {
            Easing::Linear => amount,
            Easing::EaseInOut => amount * amount * (3.0 - 2.0 * amount),
        };
        (self.from.interpolate(self.to, amount), true)
    }
}

struct Layout<'a> {
    transitions: &'a mut HashMap<u64, Track>,
    stylesheet: &'a StyleSheet,
    frame: &'a mut ComposedFrame,
    now: Instant,
    interaction: &'a Interaction,
}

impl Layout<'_> {
    fn place(&mut self, node: &Node, style: &Computed, bounds: Rect, parent_opacity: f32) {
        let mut visual = style.visual;
        if let Some(key) = node.key {
            let track = self.transitions.entry(key).or_insert(Track {
                from: visual,
                to: visual,
                start: self.now,
                transition: None,
            });
            if track.to != visual {
                *track = Track {
                    from: track.sample(self.now).0,
                    to: visual,
                    start: self.now,
                    transition: node.transition,
                };
            } else if node.transition.is_none() {
                track.transition = None;
            }
            let (current, active) = track.sample(self.now);
            visual = current;
            self.frame.animating |= active;
        }
        let disabled_opacity = if node.disabled && matches!(node.kind, Kind::Control(_)) {
            0.55
        } else {
            1.0
        };
        let opacity = parent_opacity * visual.opacity * disabled_opacity;
        let bounds = Rect::new(
            bounds.x + visual.x,
            bounds.y + visual.y,
            bounds.width,
            bounds.height,
        );
        let enabled = !node.disabled && opacity > 0.0 && bounds.is_visible();
        if let Some(action) = node.action
            && !matches!(node.kind, Kind::Control(_))
            && enabled
        {
            self.frame.hits.push(Hit {
                bounds,
                action,
                widget: None,
            });
        }
        if visual.background.alpha != 0 && opacity > 0.0 {
            self.frame.scene.rect(
                bounds,
                visual.radius,
                visual.background.with_opacity(opacity),
            );
        }

        let inset = Rect::new(
            bounds.x + style.padding.min(bounds.width * 0.5),
            bounds.y + style.padding.min(bounds.height * 0.5),
            (bounds.width - style.padding * 2.0).max(0.0),
            (bounds.height - style.padding * 2.0).max(0.0),
        );
        match &node.kind {
            Kind::Container(direction, children) => {
                self.children(*direction, children, style, inset, opacity)
            }
            Kind::Label(content) if opacity > 0.0 => self.frame.scene.text(
                inset,
                Text {
                    content: content.clone(),
                    color: visual.color.with_opacity(opacity),
                    size: style.font_size,
                    family: style.font_family.to_string(),
                },
            ),
            Kind::Label(_) => {}
            Kind::Control(control) => {
                let interactive =
                    enabled && control.interactive() && node.action.is_some() && node.key.is_some();
                let state = self.interaction.visual(node.key, interactive);
                control.paint(
                    &mut self.frame.scene,
                    Paint {
                        bounds,
                        inset,
                        style,
                        color: visual.color.with_opacity(opacity),
                        opacity,
                        state,
                    },
                );
                if interactive {
                    let index = self.frame.widgets.len();
                    let key = node.key.expect("interactive control has a key");
                    let action = node.action.expect("interactive control has an action");
                    self.frame.widgets.push(Widget {
                        key,
                        action,
                        inset,
                        control: control.clone(),
                    });
                    self.frame.hits.push(Hit {
                        bounds,
                        action,
                        widget: Some(index),
                    });
                }
            }
        }
    }

    fn children(
        &mut self,
        direction: Direction,
        children: &[Node],
        parent: &Computed,
        area: Rect,
        opacity: f32,
    ) {
        let horizontal = direction == Direction::Row;
        let span = if horizontal { area.width } else { area.height };
        let total_gap = parent.gap * children.len().saturating_sub(1) as f32;
        let available = (span - total_gap).max(0.0);
        let sizes: Vec<_> = children
            .iter()
            .map(|child| {
                let style = Computed::resolve(child, self.stylesheet, parent);
                let explicit = if horizontal {
                    style.width
                } else {
                    style.height
                };
                let natural = if horizontal {
                    None
                } else {
                    match &child.kind {
                        Kind::Label(_) => Some(style.font_size + 2.0 * style.padding + 4.0),
                        Kind::Control(control) => Some(control.preferred_height(&style)),
                        Kind::Container(_, _) => None,
                    }
                };
                let base = explicit.or(natural).unwrap_or(0.0).min(available);
                let growth = style
                    .grow
                    .unwrap_or(if explicit.is_none() && natural.is_none() {
                        1.0
                    } else {
                        0.0
                    });
                (style, base, growth.min(1_000_000.0))
            })
            .collect();
        let total_base: f32 = sizes.iter().map(|(_, base, _)| base).sum();
        let total_growth: f32 = sizes.iter().map(|(_, _, growth)| growth).sum();
        let shrink = if total_base > available {
            available / total_base
        } else {
            1.0
        };
        let growth_unit = if total_growth > 0.0 {
            (available - total_base).max(0.0) / total_growth
        } else {
            0.0
        };
        let mut offset = 0.0;
        for (child, (style, base, growth)) in children.iter().zip(sizes) {
            let main = base * shrink + growth_unit * growth;
            let bounds = if horizontal {
                Rect::new(
                    area.x + offset,
                    area.y,
                    main,
                    constrained(area.height, style.height),
                )
            } else {
                Rect::new(
                    area.x,
                    area.y + offset,
                    constrained(area.width, style.width),
                    main,
                )
            };
            self.place(child, &style, bounds, opacity);
            offset += main + parent.gap;
        }
    }
}

fn valid(value: Option<f32>) -> Option<f32> {
    value.filter(|value| value.is_finite() && *value >= 0.0)
}

fn constrained(available: f32, desired: Option<f32>) -> f32 {
    let available = valid(Some(available)).unwrap_or(0.0);
    desired.unwrap_or(available).min(available)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_changes_restyle_and_move_the_click_target() -> Result<(), ComposeError> {
        let mut composer = Composer::default();
        let offset = composer.signal(0.0);
        let mut styles = StyleSheet::default();
        styles.insert(
            "candidate",
            Style {
                width: Some(24.0),
                height: Some(20.0),
                ..Style::default()
            },
        );
        let view = || {
            let label = Node::label("拼音")
                .key(2)
                .on_click(42)
                .class("candidate")
                .style(Style {
                    offset_x: Some(offset.get()),
                    ..Style::default()
                })
                .transition(Transition::new(Duration::from_secs(1)));
            Node::container(Direction::Column, vec![label]).style(Style {
                padding: Some(4.0),
                ..Style::default()
            })
        };
        let bounds = Rect::new(0.0, 0.0, 100.0, 40.0);
        let start = Instant::now();
        let first = composer.compose(&view(), &styles, bounds, Color::BLACK, start)?;
        assert_eq!(first.hit_test(8.0, 8.0), Some(42));
        assert!(!composer.needs_frame());

        offset.set(40.0);
        assert!(composer.needs_frame());
        composer.compose(&view(), &styles, bounds, Color::BLACK, start)?;
        let halfway = composer.compose(
            &view(),
            &styles,
            bounds,
            Color::BLACK,
            start + Duration::from_millis(500),
        )?;
        assert!(halfway.animating);
        assert_eq!(halfway.hit_test(8.0, 8.0), None);
        assert_eq!(halfway.hit_test(28.0, 8.0), Some(42));

        let end = composer.compose(
            &view(),
            &styles,
            bounds,
            Color::BLACK,
            start + Duration::from_secs(1),
        )?;
        assert!(!end.animating);
        assert_eq!(end.hit_test(48.0, 8.0), Some(42));
        assert!(!composer.needs_frame());
        Ok(())
    }
}
