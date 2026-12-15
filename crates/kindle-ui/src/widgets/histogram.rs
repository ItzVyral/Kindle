//! Histogramme RVB + luminance du panneau d'informations (canvas iced).

use crate::theme::palette;
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path};
use iced::{Color, Point, Rectangle, Renderer, Theme};
use kindle_core::histogram::Histogram;
use std::sync::Arc;

pub struct HistogramView {
    pub data: Arc<Histogram>,
}

impl<Message> canvas::Program<Message> for HistogramView {
    type State = ();

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let p = palette();
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), crate::style::alpha(p.background, 0.6));
        let h = &self.data;
        let curves = [
            (h.normalized(&h.luma), Color { a: 0.35, ..p.text }),
            (h.normalized(&h.red), Color::from_rgba(0.95, 0.33, 0.33, 0.45)),
            (h.normalized(&h.green), Color::from_rgba(0.29, 0.87, 0.5, 0.40)),
            (h.normalized(&h.blue), Color::from_rgba(0.38, 0.6, 0.98, 0.45)),
        ];
        let (w, ht) = (bounds.width, bounds.height);
        for (values, color) in curves {
            let path = Path::new(|b| {
                b.move_to(Point::new(0.0, ht));
                for (i, v) in values.iter().enumerate() {
                    let x = i as f32 / 255.0 * w;
                    b.line_to(Point::new(x, ht - v * (ht - 2.0)));
                }
                b.line_to(Point::new(w, ht));
                b.close();
            });
            frame.fill(&path, color);
        }
        vec![frame.into_geometry()]
    }
}

pub fn histogram<'a, Message: 'a>(data: Arc<Histogram>) -> iced::widget::Canvas<HistogramView, Message> {
    iced::widget::canvas(HistogramView { data })
}
