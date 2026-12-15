//! Barre de lecture : rail 4 px, progression corail, pastille 10 px,
//! repères de chapitres (2 × 10 px), zone de boucle A-B, et position de
//! survol remontée à l'app pour l'aperçu en miniature.

use crate::theme::palette;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::event::{self, Event};
use iced::mouse;
use iced::{Border, Color, Element, Length, Rectangle, Size};

/// Survol de la barre : fraction (0..1) et abscisse relative à la barre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hover {
    pub fraction: f32,
    pub x: f32,
    pub width: f32,
}

pub struct SeekBar<'a, Message> {
    value: f32,
    chapters: Vec<f32>,
    ab: (Option<f32>, Option<f32>),
    on_hover: Option<Box<dyn Fn(Option<Hover>) -> Message + 'a>>,
    on_seek: Option<Box<dyn Fn(f32) -> Message + 'a>>,
    on_release: Option<Box<dyn Fn(f32) -> Message + 'a>>,
    height: f32,
}

pub fn seek_bar<'a, Message>(value: f32) -> SeekBar<'a, Message> {
    SeekBar {
        value: value.clamp(0.0, 1.0),
        chapters: Vec::new(),
        ab: (None, None),
        on_hover: None,
        on_seek: None,
        on_release: None,
        height: 16.0,
    }
}

impl<'a, Message> SeekBar<'a, Message> {
    pub fn chapters(mut self, chapters: Vec<f32>) -> Self {
        self.chapters = chapters;
        self
    }
    pub fn ab_loop(mut self, a: Option<f32>, b: Option<f32>) -> Self {
        self.ab = (a, b);
        self
    }
    pub fn on_hover(mut self, f: impl Fn(Option<Hover>) -> Message + 'a) -> Self {
        self.on_hover = Some(Box::new(f));
        self
    }
    pub fn on_seek(mut self, f: impl Fn(f32) -> Message + 'a) -> Self {
        self.on_seek = Some(Box::new(f));
        self
    }
    pub fn on_release(mut self, f: impl Fn(f32) -> Message + 'a) -> Self {
        self.on_release = Some(Box::new(f));
        self
    }
}

#[derive(Default)]
struct State {
    dragging: bool,
    drag_value: f32,
    hovered: bool,
}

fn fraction_at(bounds: Rectangle, x: f32) -> f32 {
    ((x - bounds.x) / bounds.width.max(1.0)).clamp(0.0, 1.0)
}

impl<'a, Message, Theme, R> Widget<Message, Theme, R> for SeekBar<'a, Message>
where
    R: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &R, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(self.height), Size::ZERO))
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &R,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_over(bounds) {
                    state.dragging = true;
                    state.drag_value = fraction_at(bounds, pos.x);
                    if let Some(f) = &self.on_seek {
                        shell.publish(f(state.drag_value));
                    }
                    return event::Status::Captured;
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let over = cursor.is_over(bounds);
                if state.dragging {
                    state.drag_value = fraction_at(bounds, position.x);
                    if let Some(f) = &self.on_seek {
                        shell.publish(f(state.drag_value));
                    }
                }
                if over || state.dragging {
                    state.hovered = true;
                    if let Some(f) = &self.on_hover {
                        shell.publish(f(Some(Hover {
                            fraction: fraction_at(bounds, position.x),
                            x: position.x - bounds.x,
                            width: bounds.width,
                        })));
                    }
                    if state.dragging {
                        return event::Status::Captured;
                    }
                } else if state.hovered {
                    state.hovered = false;
                    if let Some(f) = &self.on_hover {
                        shell.publish(f(None));
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.dragging => {
                state.dragging = false;
                if let Some(f) = &self.on_release {
                    shell.publish(f(state.drag_value));
                }
                if !cursor.is_over(bounds) {
                    state.hovered = false;
                    if let Some(f) = &self.on_hover {
                        shell.publish(f(None));
                    }
                }
                return event::Status::Captured;
            }
            Event::Mouse(mouse::Event::CursorLeft) if state.hovered && !state.dragging => {
                state.hovered = false;
                if let Some(f) = &self.on_hover {
                    shell.publish(f(None));
                }
            }
            _ => {}
        }
        event::Status::Ignored
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &R,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        if state.dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut R,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let p = palette();
        let b = layout.bounds();
        let value = if state.dragging { state.drag_value } else { self.value };
        let active = state.dragging || cursor.is_over(b);
        let rail_h = if active { 6.0 } else { 4.0 };
        let cy = b.y + b.height / 2.0;
        let rail = Rectangle { x: b.x, y: cy - rail_h / 2.0, width: b.width, height: rail_h };
        let quad = |bounds: Rectangle, r: f32| renderer::Quad {
            bounds,
            border: Border { radius: r.into(), ..Default::default() },
            ..Default::default()
        };

        renderer.fill_quad(quad(rail, rail_h / 2.0), p.border);

        // Zone de boucle A-B.
        if let (Some(a), bb) = self.ab {
            let end = bb.unwrap_or(value.max(a));
            let x0 = b.x + b.width * a.min(end);
            let x1 = b.x + b.width * a.max(end);
            renderer.fill_quad(
                quad(Rectangle { x: x0, y: rail.y, width: (x1 - x0).max(2.0), height: rail_h }, rail_h / 2.0),
                crate::style::alpha(p.warning, 0.45),
            );
        }

        renderer.fill_quad(quad(Rectangle { width: b.width * value, ..rail }, rail_h / 2.0), p.accent);

        // Survol : prévisualisation de la position visée.
        if let Some(pos) = cursor.position_over(b) {
            if !state.dragging {
                let f = fraction_at(b, pos.x);
                if f > value {
                    renderer.fill_quad(
                        quad(
                            Rectangle { x: b.x + b.width * value, width: b.width * (f - value), ..rail },
                            rail_h / 2.0,
                        ),
                        crate::style::alpha(p.text, 0.18),
                    );
                }
            }
        }

        for &c in &self.chapters {
            if c <= 0.001 || c >= 0.999 {
                continue;
            }
            let x = b.x + b.width * c;
            renderer.fill_quad(quad(Rectangle { x: x - 1.0, y: cy - 5.0, width: 2.0, height: 10.0 }, 0.0), Color::WHITE);
        }
        for marker in [self.ab.0, self.ab.1].into_iter().flatten() {
            let x = b.x + b.width * marker;
            renderer.fill_quad(quad(Rectangle { x: x - 1.0, y: cy - 6.0, width: 2.0, height: 12.0 }, 1.0), p.warning);
        }

        let knob = if active { 12.0 } else { 10.0 };
        let kx = b.x + b.width * value - knob / 2.0;
        renderer.fill_quad(quad(Rectangle { x: kx, y: cy - knob / 2.0, width: knob, height: knob }, knob / 2.0), p.hover);
    }
}

impl<'a, Message: 'a, Theme, R> From<SeekBar<'a, Message>> for Element<'a, Message, Theme, R>
where
    R: renderer::Renderer + 'a,
{
    fn from(s: SeekBar<'a, Message>) -> Self {
        Element::new(s)
    }
}
