//! HDR10 output (experimental).
//!
//! The desktop is drawn as usual (sRGB) into a picture off screen. A shader then rewrites
//! that picture for an HDR screen: BT.2020 colours with the PQ (SMPTE ST 2084) curve, with
//! ordinary white at a chosen brightness. The screen is told so through the connector's
//! `Colorspace` and `HDR_OUTPUT_METADATA` properties.
//!
//! Programs cannot send HDR pictures of their own to Odin, so games and videos look as they
//! do in SDR, only through the screen's HDR mode.

use smithay::{
    backend::{
        allocator::Fourcc,
        drm::DrmDevice,
        renderer::{
            damage::OutputDamageTracker,
            element::{Element, Id, RenderElement},
            gles::{GlesError, GlesFrame, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName, UniformType},
            utils::CommitCounter,
            Bind, Offscreen, Unbind,
        },
    },
    reexports::drm::control::{connector, property, Device as ControlDevice},
    utils::{Buffer, Physical, Point, Rectangle, Scale, Size, Transform},
};

use crate::anim::OdinElement;

/// Brightness of ordinary white, in nits, unless the user picks another.
pub const WHITE: u32 = 203;

const SHADER: &str = r#"#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
uniform float white;
varying vec2 v_coords;

// sRGB as stored, to light.
vec3 to_light(vec3 c) {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c));
}

// SMPTE ST 2084: light as a share of 10000 nits, to the signal sent to the screen.
vec3 to_pq(vec3 n) {
    vec3 p = pow(n, vec3(0.1593017578125));
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), vec3(78.84375));
}

void main() {
    // BT.709 primaries to BT.2020 (written a column at a time).
    mat3 wider = mat3(0.627404, 0.069097, 0.016391,
                      0.329283, 0.919540, 0.088013,
                      0.043313, 0.011362, 0.895595);
    vec3 light = wider * to_light(texture2D(tex, v_coords).rgb);
    gl_FragColor = vec4(to_pq(light * white / 10000.0), 1.0) * alpha;
}
"#;

/// What a screen says it can do, from its EDID.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Support {
    /// It understands the PQ curve and BT.2020 colours.
    pub pq: bool,
    /// Brightest it claims to reach, in nits.
    pub peak: Option<u32>,
}

/// Read the CTA-861 extension blocks of an EDID.
pub fn parse_edid(edid: &[u8]) -> Support {
    let (mut pq, mut bt2020, mut peak) = (false, false, None);
    for block in edid.chunks_exact(128).skip(1).filter(|b| b[0] == 0x02) {
        // Byte 2 says where the timing descriptions start; data blocks lie before it.
        let end = usize::from(block[2]).min(127);
        let mut at = 4;
        while at < end {
            let (tag, length) = (block[at] >> 5, usize::from(block[at] & 0x1f));
            let Some(data) = block.get(at + 1..at + 1 + length) else { break };
            // Tag 7 means the real tag is in the next byte.
            match (tag, data) {
                (7, [0x05, colours, ..]) => bt2020 |= colours & 0x80 != 0,
                (7, [0x06, curves, rest @ ..]) => {
                    pq |= curves & 0x04 != 0;
                    // Luminance code values: 50 * 2^(code / 32) nits.
                    if let Some(&code) = rest.get(1).filter(|c| **c > 0) {
                        peak = Some((50.0 * 2f64.powf(f64::from(code) / 32.0)).round() as u32);
                    }
                }
                _ => {}
            }
            at += 1 + length;
        }
    }
    Support { pq: pq && bt2020, peak }
}

/// The kernel's `struct hdr_output_metadata`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Metadata {
    kind: u32,
    eotf: u8,
    descriptor: u8,
    /// x and y of red, green and blue, in units of 0.00002.
    primaries: [[u16; 2]; 3],
    white_point: [u16; 2],
    max_mastering: u16,
    /// In units of 0.0001 nits.
    min_mastering: u16,
    max_content: u16,
    max_frame_average: u16,
}

fn metadata(peak: Option<u32>, white: u32) -> Metadata {
    let nits = |v: u32| v.min(10_000) as u16;
    Metadata {
        kind: 0,
        eotf: 2,
        descriptor: 0,
        primaries: [[35400, 14600], [8500, 39850], [6550, 2300]],
        white_point: [15635, 16450],
        max_mastering: nits(peak.unwrap_or(1000)),
        min_mastering: 50,
        max_content: nits(white),
        max_frame_average: nits(white),
    }
}

/// The connector properties that switch a screen into HDR.
#[derive(Clone, Copy, Debug, Default)]
pub struct Link {
    connector: Option<connector::Handle>,
    metadata: Option<property::Handle>,
    /// The property, its "Default" value and its "BT2020_RGB" value.
    colorspace: Option<(property::Handle, u64, u64)>,
    /// The property, and what it was before anything changed it.
    depth: Option<(property::Handle, u64, u64)>,
    pub peak: Option<u32>,
}

impl Link {
    /// What is needed to drive `connector` in HDR, or `None` if the screen, cable or driver
    /// cannot. The second value is a link that can still switch HDR off.
    pub fn find(drm: &DrmDevice, handle: connector::Handle) -> (Option<Link>, Link) {
        let mut link = Link { connector: Some(handle), ..Link::default() };
        let mut support = Support::default();
        let properties = drm.get_properties(handle).ok();
        for (property, value) in properties.iter().flat_map(|p| p.iter()) {
            let Ok(info) = drm.get_property(*property) else { continue };
            match info.name().to_bytes() {
                b"EDID" if *value != 0 => {
                    if let Ok(edid) = drm.get_property_blob(*value) {
                        support = parse_edid(&edid);
                    }
                }
                b"HDR_OUTPUT_METADATA" => link.metadata = Some(*property),
                b"Colorspace" => {
                    if let property::ValueType::Enum(values) = info.value_type() {
                        let (_, all) = values.values();
                        let named = |name: &[u8]| {
                            all.iter().find(|v| v.name().to_bytes() == name).map(|v| v.value())
                        };
                        if let (Some(plain), Some(wide)) = (named(b"Default"), named(b"BT2020_RGB")) {
                            link.colorspace = Some((*property, plain, wide));
                        }
                    }
                }
                b"max bpc" => {
                    if let property::ValueType::UnsignedRange(_, most) = info.value_type() {
                        link.depth = Some((*property, *value, most.min(10)));
                    }
                }
                _ => {}
            }
        }
        link.peak = support.peak;
        let able = support.pq && link.metadata.is_some() && link.colorspace.is_some();
        // For developers: draw the HDR signal on any screen to check the drawing itself.
        let forced = std::env::var_os("ODIN_HDR_TEST").is_some();
        ((able || forced).then_some(link), link)
    }

    /// Tell the screen what is coming: HDR with white at `Some` nits, or SDR.
    pub fn set(&self, drm: &DrmDevice, hdr: Option<u32>) -> std::io::Result<()> {
        let Some(connector) = self.connector else { return Ok(()) };
        if let Some((property, before, deep)) = self.depth {
            drm.set_property(connector, property, if hdr.is_some() { deep.max(before) } else { before })?;
        }
        if let Some((property, plain, wide)) = self.colorspace {
            drm.set_property(connector, property, if hdr.is_some() { wide } else { plain })?;
        }
        if let Some(property) = self.metadata {
            let blob = match hdr {
                Some(white) => drm.create_property_blob(&metadata(self.peak, white))?.into(),
                None => 0,
            };
            let result = drm.set_property(connector, property, blob);
            // The connector keeps its own hold on the blob.
            if blob != 0 {
                let _ = drm.destroy_property_blob(blob);
            }
            result?;
        }
        Ok(())
    }
}

/// The off screen picture and the shader that turns it into the HDR signal.
pub struct Picture {
    program: GlesTexProgram,
    target: Option<(Size<i32, Physical>, f64, GlesTexture, OutputDamageTracker)>,
    id: Id,
    commit: CommitCounter,
    pub white: u32,
}

impl Picture {
    pub fn new(renderer: &mut GlesRenderer, white: u32) -> Result<Picture, GlesError> {
        let program = renderer.compile_custom_texture_shader(SHADER, &[UniformName::new("white", UniformType::_1f)])?;
        Ok(Picture { program, target: None, id: Id::new(), commit: CommitCounter::default(), white })
    }

    pub fn set_white(&mut self, white: u32) {
        if self.white != white {
            self.white = white;
            self.commit.increment();
        }
    }

    /// Draw `elements` off screen and hand back the one element to show instead of them.
    pub fn draw(
        &mut self,
        renderer: &mut GlesRenderer,
        elements: &[OdinElement],
        size: Size<i32, Physical>,
        scale: f64,
        background: [f32; 4],
    ) -> Result<Signal, String> {
        let stale = self.target.as_ref().is_none_or(|t| t.0 != size || t.1 != scale);
        if stale {
            let texture: GlesTexture = renderer
                .create_buffer(Fourcc::Abgr8888, Size::<i32, Buffer>::from((size.w, size.h)))
                .map_err(|e| e.to_string())?;
            let tracker = OutputDamageTracker::new(size, scale, Transform::Normal);
            self.target = Some((size, scale, texture, tracker));
        }
        let Some((_, _, texture, tracker)) = &mut self.target else { return Err("no picture".into()) };
        renderer.bind(texture.clone()).map_err(|e| e.to_string())?;
        // The same texture every time, so only what changed needs drawing again.
        let result = tracker
            .render_output(renderer, usize::from(!stale), elements, background)
            .map(|result| result.damage.is_some())
            .map_err(|e| format!("{e:?}"));
        renderer.unbind().map_err(|e| e.to_string())?;
        if result? {
            self.commit.increment();
        }
        Ok(Signal {
            id: self.id.clone(),
            commit: self.commit,
            texture: texture.clone(),
            program: self.program.clone(),
            white: self.white as f32,
            size,
        })
    }
}

/// The whole screen as the HDR signal.
pub struct Signal {
    id: Id,
    commit: CommitCounter,
    texture: GlesTexture,
    program: GlesTexProgram,
    white: f32,
    size: Size<i32, Physical>,
}

impl Element for Signal {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.commit
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size((f64::from(self.size.w), f64::from(self.size.h)).into())
    }

    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        Rectangle::new(Point::from((0, 0)), self.size)
    }
}

impl RenderElement<GlesRenderer> for Signal {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), GlesError> {
        frame.render_texture_from_to(
            &self.texture,
            src,
            dst,
            damage,
            opaque_regions,
            Transform::Normal,
            1.0,
            Some(&self.program),
            &[Uniform::new("white", self.white)],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A base block and one CTA block holding the given data blocks.
    fn edid(blocks: &[&[u8]]) -> Vec<u8> {
        let mut data = vec![0u8; 256];
        data[128] = 0x02;
        data[129] = 3;
        let mut at = 128 + 4;
        for block in blocks {
            data[at..at + block.len()].copy_from_slice(block);
            at += block.len();
        }
        data[130] = (at - 128) as u8;
        data
    }

    #[test]
    fn knows_an_hdr_screen_by_its_edid() {
        // Extended blocks: header (tag 7, length), extended tag, data.
        let colours: &[u8] = &[0xe3, 0x05, 0xc0, 0x00];
        let curves: &[u8] = &[0xe6, 0x06, 0x05, 0x01, 0x8b, 0x60, 0x10];
        let video: &[u8] = &[0x42, 0x10, 0x1f];
        let found = parse_edid(&edid(&[video, colours, curves]));
        assert!(found.pq);
        // 50 * 2^(0x8b / 32) is about 1015 nits.
        assert!((1000..1030).contains(&found.peak.unwrap()), "{found:?}");
        // The curve without the colours, or the colours without the curve, is not enough.
        assert!(!parse_edid(&edid(&[curves])).pq);
        assert!(!parse_edid(&edid(&[colours])).pq);
        assert_eq!(parse_edid(&[0; 128]), Support::default());
        // A block that claims to be longer than what is left must not run off the end.
        parse_edid(&edid(&[&[0xff, 0x06]]));
        parse_edid(&[2u8; 100]);
    }

    #[test]
    fn metadata_is_laid_out_as_the_kernel_expects() {
        assert_eq!(std::mem::size_of::<Metadata>(), 32);
        let m = metadata(Some(600), 203);
        assert_eq!((m.eotf, m.max_mastering, m.max_content), (2, 600, 203));
    }
}
