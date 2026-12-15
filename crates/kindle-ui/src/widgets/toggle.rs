//! Interrupteur « pilule » corail 40 × 22 (maquette Paramètres), pastille
//! de 16 px glissant en 160 ms.

use crate::anim::Animated;
use crate::theme::palette;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::event::{self, Event};
use iced::mouse;
use iced::window;
use iced::{Border, Element, Length, Rectangle, Size};
use std::time::Instant;

pub struct Toggle<'a, Message> {
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
}

pub fn toggle<'a, Message>(on: bool) -> Toggle<'a, Message> {
    Toggle { on, on_toggle: None }
}

impl<'a, Message> Toggle<'a, Message> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
}

const W: f32 = 40.0;
const H: f32 = 22.0;
const KNOB: f32 = 16.0;

struct State {
    pos: Animated,
    last: bool,
    hovered: bool,
}

impl<'a, Message, Theme, R> Widget<Message, Theme, R> for Toggle<'a, Message>
where
    R: renderer::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let v = if self.on { 1.0 } else { 0.0 };
        tree::State::new(State { pos: Animated::new(v), last: self.on, hovered: false })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(W), Length::Fixed(H))
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &R, _limits: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(W, H))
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
        let now = Instant::now();
        if state.last != self.on {
            state.last = self.on;
            state.pos.go_to(if self.on { 1.0 } else { 0.0 }, 160, now);
            shell.request_redraw(window::RedrawRequest::NextFrame);
        }
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                if state.pos.is_running(now) {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let hovered = cursor.is_over(layout.bounds());
                if hovered != state.hovered {
                    state.hovered = hovered;
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if cursor.is_over(layout.bounds()) => {
                if let Some(f) = &self.on_toggle {
                    shell.publish(f(!self.on));
                    return event::Status::Captured;
                }
            }
            _ => {}
        }
        event::Status::Ignored
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &R,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) && self.on_toggle.is_some() {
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
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let t = state.pos.value(Instant::now());
        let p = palette();
        let b = layout.bounds();
        let off = if state.hovered { crate::style::mix(p.border, p.text, 0.08) } else { p.border };
        let on = if state.hovered { p.hover } else { p.accent };
        let track = crate::style::mix(off, on, t);
        renderer.fill_quad(
            renderer::Quad { bounds: b, border: Border { radius: (H / 2.0).into(), ..Default::default() }, ..Default::default() },
            track,
        );
        let inset = (H - KNOB) / 2.0;
        let x = b.x + inset + (W - KNOB - 2.0 * inset) * t;
        let knob_color = crate::style::mix(p.text, p.background, t);
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle { x, y: b.y + inset, width: KNOB, height: KNOB },
                border: Border { radius: (KNOB / 2.0).into(), ..Default::default() },
                ..Default::default()
            },
            knob_color,
        );
    }
}

impl<'a, Message: 'a, Theme, R> From<Toggle<'a, Message>> for Element<'a, Message, Theme, R>
where
    R: renderer::Renderer + 'a,
{
    fn from(t: Toggle<'a, Message>) -> Self {
        Element::new(t)
    }
}
