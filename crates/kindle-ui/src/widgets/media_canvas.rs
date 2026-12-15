//! Toile média : affiche une photo ou une image vidéo dans une texture wgpu
//! persistante, et gère les gestes (molette, glisser, pincement, double-clic,
//! poignées de recadrage).
//!
//! Le placement est calculé ici (et non dans l'app) car il dépend des
//! limites du widget ; chaque événement remonte un [`ViewInfo`] pour que
//! l'app puisse afficher le zoom réel et borner le panoramique.

use iced::advanced::Shell;
use iced::event;
use iced::mouse;
use iced::touch;
use iced::widget::shader::{self, wgpu, Storage, Viewport};
use iced::{Color, Point, Rectangle, Size, Vector};
use kindle_core::edit::{CropRect, EditState};
use kindle_core::video::SharedFrame;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Identifiant unique d'une toile (une texture GPU par toile).
pub fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Contenu à afficher.
#[derive(Debug, Clone, Default)]
pub enum Source {
    #[default]
    None,
    Image {
        /// Change dès que les pixels changent (nouveau fichier, image d'animation).
        key: u64,
        width: u32,
        height: u32,
        pixels: Arc<Vec<u8>>,
    },
    Video(SharedFrame),
}

impl Source {
    fn size(&self) -> Option<(u32, u32)> {
        match self {
            Source::None => None,
            Source::Image { width, height, .. } => Some((*width, *height)),
            Source::Video(f) => Some((f.width, f.height)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zoom {
    /// Ajuster : l'image entière est visible (sans agrandir au-delà de 100 %
    /// pour les photos).
    Fit,
    /// Remplir : la zone est couverte, l'image est rognée.
    Fill,
    /// Échelle absolue : 1.0 = un pixel image pour un pixel écran physique.
    Scale(f32),
}

/// Géométrie courante, remontée à l'app avec chaque geste.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ViewInfo {
    /// Taille logique du widget.
    pub bounds: Size,
    /// Taille de l'image affichée, en pixels image (après rotation et recadrage).
    pub image: Size,
    /// Échelles physiques correspondant à « ajuster » et « remplir ».
    pub fit_scale: f32,
    pub fill_scale: f32,
    /// Échelle physique effectivement appliquée.
    pub scale: f32,
    pub scale_factor: f32,
}

impl ViewInfo {
    /// Panoramique maximal (px logiques) pour garder l'image dans le cadre.
    pub fn max_pan(&self, scale: f32) -> Vector {
        let w = self.image.width * scale / self.scale_factor.max(0.01);
        let h = self.image.height * scale / self.scale_factor.max(0.01);
        Vector::new(((w - self.bounds.width) / 2.0).max(0.0), ((h - self.bounds.height) / 2.0).max(0.0))
    }

    pub fn clamp_pan(&self, pan: Vector, scale: f32) -> Vector {
        let m = self.max_pan(scale);
        Vector::new(pan.x.clamp(-m.x, m.x), pan.y.clamp(-m.y, m.y))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CanvasEvent {
    /// Molette (crans, positif = zoom avant) ; `anchor` relatif au centre.
    Wheel { steps: f32, anchor: Vector, view: ViewInfo },
    /// Pincement tactile : facteur multiplicatif.
    Pinch { factor: f32, anchor: Vector, view: ViewInfo },
    Drag { delta: Vector, view: ViewInfo },
    /// Fin du glisser, avec la vitesse (px logiques / s) pour l'inertie.
    DragEnd { velocity: Vector, view: ViewInfo },
    Click,
    DoubleClick,
    RightClick,
    /// La souris bouge au-dessus de la toile (réaffiche les contrôles vidéo).
    Moved,
    /// Nouveau rectangle de recadrage pendant l'édition.
    Crop(CropRect),
    /// Taille ou zoom effectif modifié.
    View(ViewInfo),
}

/// Paramètres d'affichage.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub zoom: Zoom,
    pub pan: Vector,
    pub edit: EditState,
    /// Mode édition du recadrage (affiche l'image entière et les poignées).
    pub crop_edit: Option<CropRect>,
    /// Rayons par coin (haut-gauche, haut-droit, bas-droit, bas-gauche), px logiques.
    pub radii: [f32; 4],
    pub background: Color,
    pub accent: Color,
    pub opacity: f32,
    /// Les vidéos remplissent la zone en mode « ajuster ».
    pub allow_upscale: bool,
    /// Rapport largeur/hauteur réel (vidéo : la frame est arrondie à 16 px).
    pub aspect_hint: Option<f32>,
    pub checkerboard: bool,
    pub scale_factor: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: Zoom::Fit,
            pan: Vector::ZERO,
            edit: EditState::default(),
            crop_edit: None,
            radii: [12.0; 4],
            background: Color::BLACK,
            accent: Color::from_rgb8(0xF2, 0x5F, 0x5C),
            opacity: 1.0,
            allow_upscale: false,
            aspect_hint: None,
            checkerboard: true,
            scale_factor: 1.0,
        }
    }
}

/// Calcul du placement (partagé par l'interaction et le rendu).
fn layout(view: &View, source: Option<(u32, u32)>, bounds: Rectangle, sf: f32) -> Option<(Rectangle, ViewInfo)> {
    let (w, h) = source?;
    let (mut w, mut h) = (w as f32, h as f32);
    if let Some(aspect) = view.aspect_hint.filter(|a| a.is_finite() && *a > 0.0) {
        h = w / aspect;
    }
    if view.edit.rotation.swaps_axes() {
        std::mem::swap(&mut w, &mut h);
    }
    let crop = if view.crop_edit.is_some() { CropRect::FULL } else { view.edit.crop };
    let (dw, dh) = (w * crop.w, h * crop.h);
    let (bw, bh) = (bounds.width * sf, bounds.height * sf);
    let fit = (bw / dw).min(bh / dh);
    let fill = (bw / dw).max(bh / dh);
    let scale = match view.zoom {
        Zoom::Fit if view.allow_upscale || view.crop_edit.is_some() => fit,
        Zoom::Fit => fit.min(1.0),
        Zoom::Fill => fill,
        Zoom::Scale(s) => s,
    };
    let info = ViewInfo {
        bounds: bounds.size(),
        image: Size::new(dw, dh),
        fit_scale: fit,
        fill_scale: fill,
        scale,
        scale_factor: sf,
    };
    let pan = if view.crop_edit.is_some() { Vector::ZERO } else { view.pan };
    let (iw, ih) = (dw * scale, dh * scale);
    let cx = bounds.x * sf + bw / 2.0 + pan.x * sf;
    let cy = bounds.y * sf + bh / 2.0 + pan.y * sf;
    Some((Rectangle { x: cx - iw / 2.0, y: cy - ih / 2.0, width: iw, height: ih }, info))
}

pub struct MediaCanvas<'a, Message> {
    pub id: u64,
    pub source: Source,
    pub view: View,
    on_event: Option<Box<dyn Fn(CanvasEvent) -> Message + 'a>>,
    on_render_size: Option<Arc<dyn Fn(u32, u32) + Send + Sync>>,
}

impl<'a, Message> MediaCanvas<'a, Message> {
    pub fn new(id: u64, source: Source, view: View) -> Self {
        Self { id, source, view, on_event: None, on_render_size: None }
    }

    pub fn on_event(mut self, f: impl Fn(CanvasEvent) -> Message + 'a) -> Self {
        self.on_event = Some(Box::new(f));
        self
    }

    /// Appelé au rendu avec la taille physique de la zone (pour que mpv
    /// rende directement à la bonne résolution).
    pub fn on_render_size(mut self, f: Arc<dyn Fn(u32, u32) + Send + Sync>) -> Self {
        self.on_render_size = Some(f);
        self
    }
}

#[derive(Default)]
pub struct State {
    drag: Option<Drag>,
    last_click: Option<(Instant, Point)>,
    fingers: HashMap<touch::Finger, Point>,
    pinch_distance: Option<f32>,
    last_info: Option<ViewInfo>,
    velocity: Vector,
}

enum Drag {
    Pan { last: Point, last_time: Instant, moved: f32 },
    Crop { handle: Handle, start: Point, rect: CropRect, image: Rectangle },
}

#[derive(Debug, Clone, Copy)]
enum Handle {
    Move,
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

fn crop_handle(rect: CropRect, image: Rectangle, p: Point) -> Option<Handle> {
    let x0 = image.x + rect.x * image.width;
    let x1 = image.x + (rect.x + rect.w) * image.width;
    let y0 = image.y + rect.y * image.height;
    let y1 = image.y + (rect.y + rect.h) * image.height;
    let tol = 12.0;
    let near = |a: f32, b: f32| (a - b).abs() <= tol;
    let in_x = p.x >= x0 - tol && p.x <= x1 + tol;
    let in_y = p.y >= y0 - tol && p.y <= y1 + tol;
    match (near(p.x, x0), near(p.x, x1), near(p.y, y0), near(p.y, y1)) {
        (true, _, true, _) => Some(Handle::NW),
        (_, true, true, _) => Some(Handle::NE),
        (true, _, _, true) => Some(Handle::SW),
        (_, true, _, true) => Some(Handle::SE),
        (true, _, _, _) if in_y => Some(Handle::W),
        (_, true, _, _) if in_y => Some(Handle::E),
        (_, _, true, _) if in_x => Some(Handle::N),
        (_, _, _, true) if in_x => Some(Handle::S),
        _ if p.x > x0 && p.x < x1 && p.y > y0 && p.y < y1 => Some(Handle::Move),
        _ => None,
    }
}

impl<'a, Message> MediaCanvas<'a, Message> {
    fn emit(&self, e: CanvasEvent) -> Option<Message> {
        self.on_event.as_ref().map(|f| f(e))
    }

    /// Rectangle de l'image en coordonnées logiques.
    fn image_rect_logical(&self, bounds: Rectangle) -> Option<(Rectangle, ViewInfo)> {
        let sf = self.view.scale_factor.max(0.1);
        layout(&self.view, self.source.size(), bounds, sf).map(|(r, info)| {
            (Rectangle { x: r.x / sf, y: r.y / sf, width: r.width / sf, height: r.height / sf }, info)
        })
    }
}

impl<'a, Message> shader::Program<Message> for MediaCanvas<'a, Message> {
    type State = State;
    type Primitive = Primitive;

    fn update(
        &self,
        state: &mut State,
        event: shader::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
        _shell: &mut Shell<'_, Message>,
    ) -> (event::Status, Option<Message>) {
        let placed = self.image_rect_logical(bounds);
        let info = placed.map(|(_, i)| i).unwrap_or_default();

        // Remonte la géométrie quand elle change (redimensionnement, nouveau média).
        if let shader::Event::RedrawRequested(_) = event {
            if placed.is_some() && state.last_info != Some(info) {
                state.last_info = Some(info);
                return (event::Status::Ignored, self.emit(CanvasEvent::View(info)));
            }
            return (event::Status::Ignored, None);
        }

        let center = bounds.center();
        match event {
            shader::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(pos) = cursor.position_in(bounds).map(|p| Point::new(p.x + bounds.x, p.y + bounds.y)) else {
                    return (event::Status::Ignored, None);
                };
                if self.view.crop_edit.is_some() {
                    return (event::Status::Captured, None);
                }
                let steps = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
                };
                let anchor = pos - center;
                return (event::Status::Captured, self.emit(CanvasEvent::Wheel { steps, anchor, view: info }));
            }
            shader::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(pos) = cursor.position_over(bounds) else { return (event::Status::Ignored, None) };
                let now = Instant::now();
                if let Some((t, p)) = state.last_click {
                    if now.duration_since(t) < Duration::from_millis(400) && p.distance(pos) < 6.0 {
                        state.last_click = None;
                        state.drag = None;
                        return (event::Status::Captured, self.emit(CanvasEvent::DoubleClick));
                    }
                }
                state.last_click = Some((now, pos));
                if let (Some(rect), Some((image, _))) = (self.view.crop_edit, placed) {
                    if let Some(handle) = crop_handle(rect, image, pos) {
                        state.drag = Some(Drag::Crop { handle, start: pos, rect, image });
                    }
                    return (event::Status::Captured, None);
                }
                state.drag = Some(Drag::Pan { last: pos, last_time: now, moved: 0.0 });
                state.velocity = Vector::ZERO;
                return (event::Status::Captured, None);
            }
            shader::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) if cursor.is_over(bounds) => {
                return (event::Status::Captured, self.emit(CanvasEvent::RightClick));
            }
            shader::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                match &mut state.drag {
                    Some(Drag::Pan { last, last_time, moved }) => {
                        let now = Instant::now();
                        let delta = position - *last;
                        let dt = now.duration_since(*last_time).as_secs_f32().max(0.001);
                        // Lissage de la vitesse pour une inertie naturelle.
                        let v = Vector::new(delta.x / dt, delta.y / dt);
                        state.velocity = Vector::new(state.velocity.x * 0.6 + v.x * 0.4, state.velocity.y * 0.6 + v.y * 0.4);
                        *moved += delta.x.abs() + delta.y.abs();
                        *last = position;
                        *last_time = now;
                        return (event::Status::Captured, self.emit(CanvasEvent::Drag { delta, view: info }));
                    }
                    Some(Drag::Crop { handle, start, rect, image }) => {
                        let dx = (position.x - start.x) / image.width.max(1.0);
                        let dy = (position.y - start.y) / image.height.max(1.0);
                        let r = *rect;
                        let (mut x0, mut y0, mut x1, mut y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
                        match handle {
                            Handle::Move => {
                                let nx = (r.x + dx).clamp(0.0, 1.0 - r.w);
                                let ny = (r.y + dy).clamp(0.0, 1.0 - r.h);
                                x0 = nx;
                                y0 = ny;
                                x1 = nx + r.w;
                                y1 = ny + r.h;
                            }
                            _ => {
                                let h = *handle;
                                if matches!(h, Handle::W | Handle::NW | Handle::SW) {
                                    x0 = (r.x + dx).clamp(0.0, x1 - 0.02);
                                }
                                if matches!(h, Handle::E | Handle::NE | Handle::SE) {
                                    x1 = (r.x + r.w + dx).clamp(x0 + 0.02, 1.0);
                                }
                                if matches!(h, Handle::N | Handle::NW | Handle::NE) {
                                    y0 = (r.y + dy).clamp(0.0, y1 - 0.02);
                                }
                                if matches!(h, Handle::S | Handle::SW | Handle::SE) {
                                    y1 = (r.y + r.h + dy).clamp(y0 + 0.02, 1.0);
                                }
                            }
                        }
                        let crop = CropRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
                        return (event::Status::Captured, self.emit(CanvasEvent::Crop(crop)));
                    }
                    None => {
                        if cursor.is_over(bounds) {
                            return (event::Status::Ignored, self.emit(CanvasEvent::Moved));
                        }
                    }
                }
            }
            shader::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                match state.drag.take() {
                    Some(Drag::Pan { moved, last_time, .. }) => {
                        if moved < 4.0 {
                            return (event::Status::Captured, self.emit(CanvasEvent::Click));
                        }
                        // Relâché après une pause : pas d'élan.
                        let velocity = if last_time.elapsed() > Duration::from_millis(80) { Vector::ZERO } else { state.velocity };
                        return (event::Status::Captured, self.emit(CanvasEvent::DragEnd { velocity, view: info }));
                    }
                    Some(Drag::Crop { .. }) => return (event::Status::Captured, None),
                    None => {}
                }
            }
            shader::Event::Touch(touch::Event::FingerPressed { id, position }) if bounds.contains(position) => {
                state.fingers.insert(id, position);
                if state.fingers.len() == 2 {
                    let pts: Vec<Point> = state.fingers.values().copied().collect();
                    state.pinch_distance = Some(pts[0].distance(pts[1]));
                    state.drag = None;
                } else if state.fingers.len() == 1 {
                    state.drag = Some(Drag::Pan { last: position, last_time: Instant::now(), moved: 0.0 });
                }
                return (event::Status::Captured, None);
            }
            shader::Event::Touch(touch::Event::FingerMoved { id, position }) => {
                if !state.fingers.contains_key(&id) {
                    return (event::Status::Ignored, None);
                }
                state.fingers.insert(id, position);
                if state.fingers.len() >= 2 {
                    let pts: Vec<Point> = state.fingers.values().copied().collect();
                    let d = pts[0].distance(pts[1]);
                    if let Some(prev) = state.pinch_distance.filter(|p| *p > 1.0) {
                        state.pinch_distance = Some(d);
                        let mid = Point::new((pts[0].x + pts[1].x) / 2.0, (pts[0].y + pts[1].y) / 2.0);
                        return (
                            event::Status::Captured,
                            self.emit(CanvasEvent::Pinch { factor: d / prev, anchor: mid - center, view: info }),
                        );
                    }
                    state.pinch_distance = Some(d);
                } else if let Some(Drag::Pan { last, last_time, moved }) = &mut state.drag {
                    let delta = position - *last;
                    *moved += delta.x.abs() + delta.y.abs();
                    let dt = last_time.elapsed().as_secs_f32().max(0.001);
                    state.velocity = Vector::new(delta.x / dt, delta.y / dt);
                    *last = position;
                    *last_time = Instant::now();
                    return (event::Status::Captured, self.emit(CanvasEvent::Drag { delta, view: info }));
                }
                return (event::Status::Captured, None);
            }
            shader::Event::Touch(touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. }) => {
                if state.fingers.remove(&id).is_some() {
                    state.pinch_distance = None;
                    if state.fingers.is_empty() {
                        if let Some(Drag::Pan { moved, .. }) = state.drag.take() {
                            if moved < 4.0 {
                                return (event::Status::Captured, self.emit(CanvasEvent::Click));
                            }
                            return (
                                event::Status::Captured,
                                self.emit(CanvasEvent::DragEnd { velocity: state.velocity, view: info }),
                            );
                        }
                    }
                    return (event::Status::Captured, None);
                }
            }
            _ => {}
        }
        (event::Status::Ignored, None)
    }

    fn mouse_interaction(&self, state: &State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        let Some(pos) = cursor.position_over(bounds) else { return mouse::Interaction::default() };
        if let (Some(rect), Some((image, _))) = (self.view.crop_edit, self.image_rect_logical(bounds)) {
            return match crop_handle(rect, image, pos) {
                Some(Handle::Move) => mouse::Interaction::Grab,
                Some(Handle::N | Handle::S) => mouse::Interaction::ResizingVertically,
                Some(Handle::E | Handle::W) => mouse::Interaction::ResizingHorizontally,
                Some(_) => mouse::Interaction::Crosshair,
                None => mouse::Interaction::default(),
            };
        }
        match state.drag {
            Some(Drag::Pan { .. }) => mouse::Interaction::Grabbing,
            _ => {
                let pannable = self
                    .image_rect_logical(bounds)
                    .map(|(r, _)| r.width > bounds.width + 1.0 || r.height > bounds.height + 1.0)
                    .unwrap_or(false);
                if pannable {
                    mouse::Interaction::Grab
                } else {
                    mouse::Interaction::default()
                }
            }
        }
    }

    fn draw(&self, _state: &State, _cursor: mouse::Cursor, _bounds: Rectangle) -> Primitive {
        Primitive {
            id: self.id,
            source: self.source.clone(),
            view: self.view,
            on_render_size: self.on_render_size.clone(),
        }
    }
}

// ---- Rendu wgpu -----------------------------------------------------------------

pub struct Primitive {
    id: u64,
    source: Source,
    view: View,
    on_render_size: Option<Arc<dyn Fn(u32, u32) + Send + Sync>>,
}

impl std::fmt::Debug for Primitive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaPrimitive").field("id", &self.id).finish()
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    bounds: [f32; 4],
    image_rect: [f32; 4],
    crop: [f32; 4],
    background: [f32; 4],
    adjust: [f32; 4],
    params: [f32; 4],
    flags: [f32; 4],
    lod: [f32; 4],
    overlay: [f32; 4],
    accent: [f32; 4],
    radii: [f32; 4],
}

/// Identité du contenu de la texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContentKey {
    Image(u64),
    Video(u64),
}

struct Instance {
    texture: wgpu::Texture,
    size: (u32, u32),
    mips: u32,
    content: Option<ContentKey>,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    last_used: Instant,
    visible: bool,
}

struct Pipeline {
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
    blit_pipeline: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    blit_sampler: wgpu::Sampler,
    instances: HashMap<u64, Instance>,
}

impl Pipeline {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kindle media canvas"),
            source: wgpu::ShaderSource::Wgsl(include_str!("media_canvas.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kindle media canvas layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kindle media canvas pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("kindle media canvas pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: "vs_main", buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let sampler = |filter: wgpu::FilterMode, mip: wgpu::FilterMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("kindle media sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: filter,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: mip,
                ..Default::default()
            })
        };
        let linear = sampler(wgpu::FilterMode::Linear, wgpu::FilterMode::Linear);
        let nearest = sampler(wgpu::FilterMode::Nearest, wgpu::FilterMode::Nearest);

        // Génération des mipmaps.
        let blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kindle mipmap"),
            source: wgpu::ShaderSource::Wgsl(include_str!("mipmap.wgsl").into()),
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kindle mipmap layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let blit_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kindle mipmap pipeline layout"),
            bind_group_layouts: &[&blit_layout],
            push_constant_ranges: &[],
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("kindle mipmap pipeline"),
            layout: Some(&blit_pl),
            vertex: wgpu::VertexState { module: &blit_shader, entry_point: "blit_vs", buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &blit_shader,
                entry_point: "blit_fs",
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kindle mipmap sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            format,
            pipeline,
            layout,
            linear,
            nearest,
            blit_pipeline,
            blit_layout,
            blit_sampler,
            instances: HashMap::new(),
        }
    }

    fn create_texture(device: &wgpu::Device, w: u32, h: u32, mips: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kindle media texture"),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
    }

    fn bind_group(&self, device: &wgpu::Device, texture: &wgpu::Texture, uniforms: &wgpu::Buffer) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kindle media bind group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.linear) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.nearest) },
            ],
        })
    }

    fn generate_mips(
        blit_pipeline: &wgpu::RenderPipeline,
        blit_layout: &wgpu::BindGroupLayout,
        blit_sampler: &wgpu::Sampler,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        mips: u32,
    ) {
        if mips <= 1 {
            return;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("kindle mips") });
        for level in 1..mips {
            let src = texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level - 1,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let dst = texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("kindle mip bind group"),
                layout: blit_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(blit_sampler) },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kindle mip pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dst,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(blit_pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(encoder.finish()));
    }

    /// Téléverse le contenu si nécessaire ; renvoie la taille de la texture.
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, id: u64, source: &Source) {
        let (key, w, h, mips) = match source {
            Source::None => return,
            Source::Image { key, width, height, .. } => {
                let levels = 32 - (*width.max(height)).max(1).leading_zeros();
                (ContentKey::Image(*key), *width, *height, levels.clamp(1, 14))
            }
            Source::Video(frame) => (ContentKey::Video(frame.generation), frame.width, frame.height, 1),
        };
        let needs_texture = self
            .instances
            .get(&id)
            .map(|i| i.size != (w, h) || i.mips != mips)
            .unwrap_or(true);
        if needs_texture {
            let texture = Self::create_texture(device, w, h, mips);
            let uniforms = match self.instances.remove(&id) {
                Some(old) => old.uniforms,
                None => device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("kindle media uniforms"),
                    size: std::mem::size_of::<Uniforms>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
            };
            let bind_group = self.bind_group(device, &texture, &uniforms);
            self.instances.insert(
                id,
                Instance {
                    texture,
                    size: (w, h),
                    mips,
                    content: None,
                    uniforms,
                    bind_group,
                    last_used: Instant::now(),
                    visible: false,
                },
            );
        }
        let instance = self.instances.get_mut(&id).expect("instance créée");
        if instance.content == Some(key) {
            return;
        }
        let (data, stride): (&[u8], u32) = match source {
            Source::Image { pixels, .. } => (pixels.as_slice(), w * 4),
            Source::Video(frame) => (&frame.data[..], frame.stride as u32),
            Source::None => return,
        };
        if data.len() < (stride * h) as usize {
            return;
        }
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &instance.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        instance.content = Some(key);
        Self::generate_mips(
            &self.blit_pipeline,
            &self.blit_layout,
            &self.blit_sampler,
            device,
            queue,
            &instance.texture,
            mips,
        );
    }
}

fn srgb_color(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

impl shader::Primitive for Primitive {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        storage: &mut Storage,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        if storage.get::<Pipeline>().map(|p| p.format != format).unwrap_or(true) {
            storage.store(Pipeline::new(device, format));
        }
        let pipeline = storage.get_mut::<Pipeline>().expect("pipeline");

        // Libère les textures des toiles disparues depuis 15 s.
        let now = Instant::now();
        pipeline.instances.retain(|id, i| *id == self.id || now.duration_since(i.last_used) < Duration::from_secs(15));

        let sf = viewport.scale_factor() as f32;
        if let Some(cb) = &self.on_render_size {
            cb((bounds.width * sf).round() as u32, (bounds.height * sf).round() as u32);
        }

        pipeline.upload(device, queue, self.id, &self.source);
        let Some(instance) = pipeline.instances.get_mut(&self.id) else { return };
        instance.last_used = now;

        let Some((rect, info)) = layout(&self.view, self.source.size(), *bounds, sf) else {
            instance.visible = false;
            return;
        };

        // Niveau de mip : texels de la source par pixel écran.
        let (tex_w, tex_h) = instance.size;
        let shown_w = if self.view.edit.rotation.swaps_axes() { tex_h } else { tex_w } as f32;
        let crop = if self.view.crop_edit.is_some() { CropRect::FULL } else { self.view.edit.crop };
        let texels_per_px = (shown_w * crop.w) / rect.width.max(1.0);
        let lod = if instance.mips > 1 { texels_per_px.max(1.0).log2() } else { 0.0 };
        let pixelated = matches!(self.source, Source::Image { .. }) && info.scale >= 3.0;
        let target_srgb = format.is_srgb();
        let overlay = self.view.crop_edit.unwrap_or(CropRect::FULL);

        let u = Uniforms {
            bounds: [bounds.x * sf, bounds.y * sf, bounds.width * sf, bounds.height * sf],
            image_rect: [rect.x, rect.y, rect.width, rect.height],
            crop: [crop.x, crop.y, crop.w, crop.h],
            background: srgb_color(self.view.background),
            adjust: [
                self.view.edit.adjust.brightness,
                self.view.edit.adjust.contrast,
                self.view.edit.adjust.saturation,
                self.view.opacity,
            ],
            params: [
                0.0,
                self.view.edit.rotation.quarter_turns() as f32,
                self.view.edit.flip_h as u32 as f32,
                self.view.edit.flip_v as u32 as f32,
            ],
            flags: [
                target_srgb as u32 as f32,
                matches!(self.source, Source::Video(_)) as u32 as f32,
                pixelated as u32 as f32,
                self.view.checkerboard as u32 as f32,
            ],
            lod: [lod, self.view.crop_edit.is_some() as u32 as f32, sf, 0.0],
            overlay: [overlay.x, overlay.y, overlay.w, overlay.h],
            accent: srgb_color(self.view.accent),
            radii: self.view.radii.map(|r| r * sf),
        };
        queue.write_buffer(&instance.uniforms, 0, bytemuck::bytes_of(&u));
        instance.visible = true;

    }

    fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        storage: &Storage,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let Some(pipeline) = storage.get::<Pipeline>() else { return };
        let Some(instance) = pipeline.instances.get(&self.id) else { return };
        if !instance.visible || clip_bounds.width == 0 || clip_bounds.height == 0 {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("kindle media canvas pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });

        pass.set_scissor_rect(clip_bounds.x, clip_bounds.y, clip_bounds.width, clip_bounds.height);
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &instance.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
