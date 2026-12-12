use crate::exports::utf8;
use crate::ui_compose::{ComposedFrame, Composer, Direction, Node, Style, StyleSheet, Transition};
use crate::ui_renderer::{Color, FrameStatus, Rect, RenderError, Renderer, RendererOptions};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use std::{ptr, slice};

const INVALID_ARGUMENT: i32 = -2;
const UI_UNAVAILABLE: i32 = -4;
const UI_RENDER_ERROR: i32 = -5;
const MAX_NODES: usize = 4096;
const MAX_DEPTH: u8 = 64;

pub struct UiSession {
    renderer: Renderer,
    composer: Composer,
    frame: Option<ComposedFrame>,
    event_text: String,
}

#[repr(C)]
pub struct UiElement {
    parent: usize,
    text: *const u8,
    text_length: usize,
    key: u64,
    action: u64,
    kind: u32,
    transition_ms: u32,
    width: f32,
    height: f32,
    grow: f32,
    padding: f32,
    gap: f32,
    radius: f32,
    font_size: f32,
    opacity: f32,
    offset_x: f32,
    offset_y: f32,
    foreground: Color,
    background: Color,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_ui_open(
    window: *mut c_void,
    output: *mut *mut UiSession,
) -> i32 {
    if output.is_null() {
        return INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null_mut()) };
    if window.is_null() {
        return INVALID_ARGUMENT;
    }
    match unsafe { Renderer::new(window, RendererOptions::default()) } {
        Ok(renderer) => {
            let session = Box::new(UiSession {
                renderer,
                composer: Composer::default(),
                frame: None,
                event_text: String::new(),
            });
            unsafe { output.write(Box::into_raw(session)) };
            0
        }
        Err(error) => status(error),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_ui_close(session: *mut UiSession) {
    if !session.is_null() {
        drop(unsafe { Box::from_raw(session) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_ui_render(
    session: *mut UiSession,
    elements: *const UiElement,
    count: usize,
    background: Color,
) -> i32 {
    let Some(session) = (unsafe { session.as_mut() }) else {
        return INVALID_ARGUMENT;
    };
    if elements.is_null() || !(1..=MAX_NODES).contains(&count) {
        return INVALID_ARGUMENT;
    }
    let elements = unsafe { slice::from_raw_parts(elements, count) };
    render_elements(session, elements, &[], background)
}

fn render_elements(
    session: &mut UiSession,
    elements: &[UiElement],
    controls: &[Option<&UiControl>],
    background: Color,
) -> i32 {
    let Some(root) = build_tree(elements, controls) else {
        return INVALID_ARGUMENT;
    };
    let (width, height) = match session.renderer.client_size() {
        Ok(size) => size,
        Err(error) => return status(error),
    };
    let bounds = Rect::new(0.0, 0.0, width as f32, height as f32);
    let Ok(frame) = session.composer.compose(
        &root,
        &StyleSheet::default(),
        bounds,
        background,
        Instant::now(),
    ) else {
        return INVALID_ARGUMENT;
    };

    match session.renderer.render(&frame.scene) {
        Ok(FrameStatus::Presented) => {
            let flags = 1 | (i32::from(frame.animating) << 1);
            session.frame = Some(frame);
            flags
        }
        Ok(FrameStatus::Skipped) => {
            session.frame = None;
            i32::from(frame.animating) << 1
        }
        Err(error) => status(error),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_ui_hit_test(
    session: *const UiSession,
    x: f32,
    y: f32,
) -> u64 {
    unsafe { session.as_ref() }
        .and_then(|session| session.frame.as_ref())
        .and_then(|frame| frame.hit_test(x, y))
        .unwrap_or(0)
}

fn status(error: RenderError) -> i32 {
    match error {
        RenderError::Loader(_)
        | RenderError::NoDevice
        | RenderError::UnsupportedSurface
        | RenderError::MissingFunction(_)
        | RenderError::Vulkan { code: -7 | -9, .. } => UI_UNAVAILABLE,
        _ => UI_RENDER_ERROR,
    }
}

struct Branch<'a> {
    element: &'a UiElement,
    control: Option<&'a UiControl>,
    children: Vec<Node>,
    depth: u8,
}

impl Branch<'_> {
    fn finish(mut self) -> Option<Node> {
        let element = self.element;
        let is_control = self.control.is_some();
        self.children.reverse();
        let mut node = match element.kind {
            0 => Node::container(Direction::Column, self.children),
            1 => Node::container(Direction::Row, self.children),
            2 => Node::label(unsafe { utf8(element.text, element.text_length) }?),
            3 => {
                let info = self.control?;
                let disabled = info.disabled();
                let control = info.decode(element)?;
                if control.interactive() && !disabled && (element.key == 0 || element.action == 0) {
                    return None;
                }
                Node::from_control(control).disabled(disabled)
            }
            _ => return None,
        }
        .style(Style {
            width: (element.width > 0.0).then_some(element.width),
            height: (element.height > 0.0).then_some(element.height),
            grow: (element.grow > 0.0).then_some(element.grow),
            padding: (!is_control || element.padding != 0.0).then_some(element.padding),
            gap: Some(element.gap),
            background: (!is_control || element.background.alpha != 0)
                .then_some(element.background),
            color: (!is_control || element.foreground.alpha != 0).then_some(element.foreground),
            corner_radius: (!is_control || element.radius != 0.0).then_some(element.radius),
            opacity: Some(element.opacity),
            font_size: (element.font_size > 0.0).then_some(element.font_size),
            offset_x: Some(element.offset_x),
            offset_y: Some(element.offset_y),
            ..Style::default()
        });
        if element.key != 0 {
            node = node.key(element.key);
        }
        if element.action != 0 {
            node = node.on_click(element.action);
        }
        if element.transition_ms != 0 {
            node = node.transition(Transition::new(Duration::from_millis(
                element.transition_ms.into(),
            )));
        }
        Some(node)
    }
}

fn build_tree(elements: &[UiElement], controls: &[Option<&UiControl>]) -> Option<Node> {
    let mut branches = Vec::<Branch<'_>>::with_capacity(elements.len());
    for (index, element) in elements.iter().enumerate() {
        let control = controls.get(index).copied().flatten();
        if (element.kind == 3) != control.is_some() {
            return None;
        }
        let depth = if index == 0 {
            0
        } else {
            let parent = branches.get(element.parent)?;
            if parent.element.kind > 1 || parent.depth >= MAX_DEPTH {
                return None;
            }
            parent.depth + 1
        };
        branches.push(Branch {
            element,
            control,
            children: Vec::new(),
            depth,
        });
    }
    while branches.len() > 1 {
        let leaf = branches.pop()?;
        let parent = leaf.element.parent;
        branches[parent].children.push(leaf.finish()?);
    }
    branches.pop()?.finish()
}
mod controls;

use controls::UiControl;
