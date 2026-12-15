//! Odin's own pointer image, plus support for cursors supplied by applications.

use std::sync::Mutex;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
                utils::RescaleRenderElement,
                Kind,
            },
            gles::GlesRenderer,
        },
    },
    input::pointer::{CursorImageAttributes, CursorImageStatus},
    render_elements,
    utils::{Logical, Point, Scale, Transform},
    wayland::compositor::with_states,
};

// X = dark outline, o = frost-blue fill, space = transparent
const ARROW: [&str; 19] = [
    "X           ",
    "XX          ",
    "XoX         ",
    "XooX        ",
    "XoooX       ",
    "XooooX      ",
    "XoooooX     ",
    "XooooooX    ",
    "XoooooooX   ",
    "XooooooooX  ",
    "XoooooooooX ",
    "XooooooXXXXX",
    "XoooXooX    ",
    "XooXXooX    ",
    "XoX  XooX   ",
    "XX   XooX   ",
    "X     XooX  ",
    "      XooX  ",
    "       XX   ",
];

render_elements! {
    pub CursorElement<=GlesRenderer>;
    Default=MemoryRenderBufferRenderElement<GlesRenderer>,
    Client=WaylandSurfaceRenderElement<GlesRenderer>,
    Enlarged=RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,
}

/// The picture a program gave for what is being dragged (`wl_data_device.start_drag`'s icon),
/// with its top left corner `offset` from the pointer.
pub fn drag_icon_elements(
    renderer: &mut GlesRenderer,
    icon: &crate::state::DragIcon,
    location: Point<f64, Logical>,
    scale: f64,
) -> Vec<CursorElement> {
    use smithay::reexports::wayland_server::Resource;
    if !icon.surface.is_alive() {
        return Vec::new();
    }
    let position = (location + icon.offset.to_f64()).to_physical(scale).to_i32_round();
    render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<GlesRenderer>>(
        renderer,
        &icon.surface,
        position,
        Scale::from(scale),
        1.0,
        Kind::Unspecified,
    )
    .into_iter()
    .map(CursorElement::Client)
    .collect()
}

/// The arrow, `size` times its normal width and height.
pub fn default_cursor(size: u32) -> MemoryRenderBuffer {
    let size = size.clamp(1, 3) as usize;
    let (w, h) = (ARROW[0].len() * size, ARROW.len() * size);
    let mut pixels = Vec::with_capacity(w * h * 4);
    for row in ARROW {
        for _ in 0..size {
            for c in row.chars() {
                // Argb8888 is stored as B, G, R, A in memory
                let pixel: &[u8; 4] = match c {
                    'X' => &[0x20, 0x17, 0x12, 0xff],
                    'o' => &[0xf4, 0xef, 0xec, 0xff],
                    _ => &[0, 0, 0, 0],
                };
                for _ in 0..size {
                    pixels.extend_from_slice(pixel);
                }
            }
        }
    }
    MemoryRenderBuffer::from_slice(&pixels, Fourcc::Argb8888, (w as i32, h as i32), 1, Transform::Normal, None)
}

/// Elements to draw for the pointer at `location` (output coordinates). `size` is the
/// pointer size the user chose; Odin's own arrow in `default` is already that big, while
/// the pictures programs supply are enlarged here.
pub fn cursor_elements(
    renderer: &mut GlesRenderer,
    status: &CursorImageStatus,
    default: &MemoryRenderBuffer,
    location: Point<f64, Logical>,
    scale: f64,
    size: u32,
) -> Vec<CursorElement> {
    match status {
        CursorImageStatus::Hidden => Vec::new(),
        CursorImageStatus::Surface(surface) => {
            let hotspot = with_states(surface, |states| {
                states
                    .data_map
                    .get::<Mutex<CursorImageAttributes>>()
                    .map(|a| a.lock().unwrap().hotspot)
                    .unwrap_or_default()
            });
            let position = (location - hotspot.to_f64()).to_physical(scale).to_i32_round();
            let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = render_elements_from_surface_tree(
                renderer,
                surface,
                position,
                Scale::from(scale),
                1.0,
                Kind::Cursor,
            );
            if size <= 1 {
                return elements.into_iter().map(CursorElement::Client).collect();
            }
            // Grown around the point that clicks, so that it stays where it was.
            let tip = location.to_physical(scale).to_i32_round();
            let grow = f64::from(size.min(3));
            elements
                .into_iter()
                .map(|e| CursorElement::Enlarged(RescaleRenderElement::from_element(e, tip, grow)))
                .collect()
        }
        CursorImageStatus::Named(_) => MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            location.to_physical(scale),
            default,
            None,
            None,
            None,
            Kind::Cursor,
        )
        .map(|e| vec![CursorElement::Default(e)])
        .unwrap_or_default(),
    }
}
