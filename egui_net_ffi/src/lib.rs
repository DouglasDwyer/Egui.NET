//! Allows for efficiently communicating with a C#-side `egui` Context from [Egui.NET](https://github.com/DouglasDwyer/Egui.NET).

use std::fmt::Debug;
use std::ops::Deref;

use egui::epaint::*;
use egui::output::{IMEOutput, OutputEvent};
use egui::*;
use serde::*;

/// Allows for passing `egui` data back and forth with C#.
#[derive(Debug)]
#[repr(C)]
pub struct EguiFfi {
    /// The meshes and clears from the most recent call to [`Context::tessellate`].
    clipped_primitives: FfiVec<FfiClippedPrimitive>,
    /// The most recent [`FullOutput::pixels_per_point`].
    pixels_per_point: f32,
    /// The serialized bytes of the most recent [`FullOutput::platform_output`].
    platform_output: FfiVec<u8>,
    /// The most recent raw input.
    raw_input: FfiVec<u8>,
    /// The serialized bytes of the most recent [`FullOutput::textures_delta`].
    textures_delta: FfiVec<u8>,
}

impl EguiFfi {
    /// Gets the most recent output of [`Context::tessellate`].
    pub fn clipped_primitives(&self) -> Vec<ClippedPrimitive> {
        self.clipped_primitives
            .iter()
            .map(|primitive| match primitive.kind {
                FfiClippedPrimitiveType::Mesh => ClippedPrimitive {
                    clip_rect: primitive.clip_rect,
                    primitive: Primitive::Mesh(Mesh {
                        indices: primitive.indices.to_vec(),
                        texture_id: primitive.texture_id.into(),
                        vertices: primitive.vertices.to_vec(),
                    }),
                },
                FfiClippedPrimitiveType::Clear => ClippedPrimitive {
                    clip_rect: primitive.clip_rect,
                    primitive: Primitive::Clear(primitive.rect),
                },
            })
            .collect()
    }

    /// Gets the most recent [`FullOutput::pixels_per_point`].
    pub fn pixels_per_point(&self) -> f32 {
        self.pixels_per_point
    }

    /// Gets the most recent [`FullOutput::platform_output`].
    pub fn platform_output(&self) -> PlatformOutput {
        bincode::serde::decode_from_slice::<PlatformOutput2, _>(
            &self.platform_output,
            bincode::config::legacy(),
        )
        .expect("Failed to deserialize PlatformOutput")
        .0
        .into()
    }

    /// Gets the most recent [`RawInput`].
    pub fn raw_input(&self) -> RawInput {
        bincode::serde::decode_from_slice(&self.raw_input, bincode::config::legacy())
            .expect("Failed to deserialize RawInput")
            .0
    }

    /// Sets the most recent [`FullOutput`], by dispatching to
    /// [`Self::set_platform_output`], [`Self::set_textures_delta`], and
    /// [`Self::set_pixels_per_point`]. [`FullOutput::shapes`] and
    /// [`FullOutput::viewport_output`] are not stored.
    pub fn set_full_output(&mut self, full_output: FullOutput) {
        self.set_platform_output(full_output.platform_output);
        self.set_textures_delta(&full_output.textures_delta);
        self.set_pixels_per_point(full_output.pixels_per_point);
    }

    /// Sets the most recent output of [`Context::tessellate`].
    ///
    /// [`Primitive::Callback`]s cannot be passed across the FFI boundary,
    /// and so they are not stored: only [`Primitive::Mesh`] and [`Primitive::Clear`] primitives are kept.
    pub fn set_clipped_primitives(
        &mut self,
        clipped_primitives: impl IntoIterator<Item = ClippedPrimitive>,
    ) {
        self.clipped_primitives = clipped_primitives
            .into_iter()
            .filter_map(
                |ClippedPrimitive {
                     clip_rect,
                     primitive,
                 }| match primitive {
                    Primitive::Mesh(mesh) => Some(FfiClippedPrimitive {
                        clip_rect,
                        indices: mesh.indices.into(),
                        kind: FfiClippedPrimitiveType::Mesh,
                        rect: Rect::NOTHING,
                        texture_id: mesh.texture_id.into(),
                        vertices: mesh.vertices.into(),
                    }),
                    Primitive::Clear(rect) => Some(FfiClippedPrimitive {
                        clip_rect,
                        indices: Vec::new().into(),
                        kind: FfiClippedPrimitiveType::Clear,
                        rect,
                        texture_id: FfiTextureId {
                            kind: TextureIdKind::Managed,
                            id: 0,
                        },
                        vertices: Vec::new().into(),
                    }),
                    Primitive::Callback(_) => None,
                },
            )
            .collect::<Vec<_>>()
            .into()
    }

    /// Sets the most recent [`FullOutput::pixels_per_point`].
    pub fn set_pixels_per_point(&mut self, pixels_per_point: f32) {
        self.pixels_per_point = pixels_per_point;
    }

    /// Sets the most recent [`FullOutput::platform_output`].
    pub fn set_platform_output(&mut self, platform_output: PlatformOutput) {
        self.platform_output = bincode::serde::encode_to_vec(
            &PlatformOutput2::from(platform_output),
            bincode::config::legacy(),
        )
        .expect("Failed to serialize PlatformOutput")
        .into();
    }

    /// Sets the most recent [`RawInput`].
    pub fn set_raw_input(&mut self, raw_input: RawInput) {
        self.raw_input = bincode::serde::encode_to_vec(&raw_input, bincode::config::legacy())
            .expect("Failed to serialize RawInput")
            .into();
    }

    /// Sets the most recent [`FullOutput::textures_delta`].
    pub fn set_textures_delta(&mut self, textures_delta: &TexturesDelta) {
        self.textures_delta =
            bincode::serde::encode_to_vec(textures_delta, bincode::config::legacy())
                .expect("Failed to serialize TexturesDelta")
                .into();
    }

    /// Gets the most recent [`FullOutput::textures_delta`].
    pub fn textures_delta(&self) -> TexturesDelta {
        bincode::serde::decode_from_slice(&self.textures_delta, bincode::config::legacy())
            .expect("Failed to deserialize TexturesDelta")
            .0
    }
}

impl Default for EguiFfi {
    fn default() -> Self {
        let mut result = Self {
            clipped_primitives: Vec::new().into(),
            pixels_per_point: 1.0,
            platform_output: Vec::new().into(),
            raw_input: Vec::new().into(),
            textures_delta: Vec::new().into(),
        };

        result.set_full_output(FullOutput::default());
        result.set_raw_input(RawInput::default());

        result
    }
}

/// Holds the serializable members of [`PlatformOutput`], including `accesskit_update`
/// (which is `#[serde(skip)]` on [`PlatformOutput`] itself; see its doc comment).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlatformOutput2 {
    /// The [`PlatformOutput::commands`] field.
    pub commands: Vec<OutputCommand>,
    /// The [`PlatformOutput::cursor_icon`] field.
    pub cursor_icon: CursorIcon,
    /// The [`PlatformOutput::events`] field.
    pub events: Vec<OutputEvent>,
    /// The [`PlatformOutput::mutable_text_under_cursor`] field.
    pub mutable_text_under_cursor: bool,
    /// The [`PlatformOutput::ime`] field.
    pub ime: Option<IMEOutput>,
    /// The [`PlatformOutput::accesskit_update`] field.
    pub accesskit_update: Option<accesskit::TreeUpdate>,
    /// The [`PlatformOutput::num_completed_passes`] field.
    pub num_completed_passes: usize,
    /// The [`PlatformOutput::embedded_views`] field.
    pub embedded_views: Vec<EmbeddedViewOutput>,
}

impl From<PlatformOutput2> for PlatformOutput {
    fn from(value: PlatformOutput2) -> Self {
        Self {
            commands: value.commands,
            cursor_icon: value.cursor_icon,
            events: value.events,
            mutable_text_under_cursor: value.mutable_text_under_cursor,
            ime: value.ime,
            accesskit_update: value.accesskit_update,
            num_completed_passes: value.num_completed_passes,
            embedded_views: value.embedded_views,
            ..Default::default()
        }
    }
}

impl From<PlatformOutput> for PlatformOutput2 {
    fn from(value: PlatformOutput) -> Self {
        Self {
            commands: value.commands,
            cursor_icon: value.cursor_icon,
            events: value.events,
            mutable_text_under_cursor: value.mutable_text_under_cursor,
            ime: value.ime,
            accesskit_update: value.accesskit_update,
            num_completed_passes: value.num_completed_passes,
            embedded_views: value.embedded_views,
        }
    }
}

/// An FFI-compatible version of [`ClippedPrimitive`].
#[derive(Debug)]
#[repr(C)]
struct FfiClippedPrimitive {
    /// The [`ClippedPrimitive::clip_rect`] of the primitive.
    pub clip_rect: Rect,
    /// The indices of a mesh. Empty for clears.
    pub indices: FfiVec<u32>,
    /// Which kind of primitive this is.
    pub kind: FfiClippedPrimitiveType,
    /// The area of a [`Primitive::Clear`]. Unused by meshes.
    pub rect: Rect,
    /// The texture of a mesh. Unused by clears.
    pub texture_id: FfiTextureId,
    /// The vertices of a mesh. Empty for clears.
    pub vertices: FfiVec<Vertex>,
}

/// Identifies a variant of [`Primitive`].
#[derive(Copy, Clone, Debug)]
#[repr(C)]
enum FfiClippedPrimitiveType {
    /// The [`Primitive::Mesh`] variant.
    Mesh,
    /// The [`Primitive::Clear`] variant.
    Clear,
}

/// An FFI-compatible version of [`TextureId`].
#[derive(Copy, Clone, Debug)]
#[repr(C)]
struct FfiTextureId {
    /// The type of ID.
    pub kind: TextureIdKind,
    /// The integer identifier.
    pub id: u64,
}

impl From<TextureId> for FfiTextureId {
    fn from(value: TextureId) -> Self {
        match value {
            TextureId::Managed(id) => Self {
                kind: TextureIdKind::Managed,
                id,
            },
            TextureId::User(id) => Self {
                kind: TextureIdKind::User,
                id,
            },
        }
    }
}

impl From<FfiTextureId> for TextureId {
    fn from(value: FfiTextureId) -> Self {
        match value.kind {
            TextureIdKind::Managed => TextureId::Managed(value.id),
            TextureIdKind::User => TextureId::User(value.id),
        }
    }
}

/// Identifies a variant of [`TextureId`].
#[derive(Copy, Clone, Debug)]
#[repr(C)]
enum TextureIdKind {
    /// [`TextureId::Managed`]
    Managed,
    /// [`TextureId::User`]
    User,
}

/// A [`Vec`] that can be passed across FFI boundaries.
#[repr(C)]
struct FfiVec<T> {
    /// Pointer to the allocation.
    ptr: *mut T,
    /// The length of the vector.
    len: usize,
    /// The capacity of the vector.
    capacity: usize,
    /// The function to call in order to free the vector.
    on_free: unsafe extern "C" fn(&mut Self),
}

impl<T> FfiVec<T> {
    /// Frees the vector using its original allocator.
    ///
    /// # Safety
    ///
    /// This function should be called a single time on each valid [`FfiVec`].
    unsafe extern "C" fn on_free(&mut self) {
        // Safety: this s
        unsafe {
            Vec::from_raw_parts(self.ptr, self.len, self.capacity);
        }
    }
}

impl<T> From<Vec<T>> for FfiVec<T> {
    fn from(mut value: Vec<T>) -> Self {
        let ptr = value.as_mut_ptr();
        let len = value.len();
        let capacity = value.capacity();
        std::mem::forget(value);
        Self {
            ptr,
            len,
            capacity,
            on_free: Self::on_free,
        }
    }
}

impl<T: Debug> Debug for FfiVec<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<T> Deref for FfiVec<T> {
    type Target = [T];

    fn deref(&self) -> &Self::Target {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl<T> Drop for FfiVec<T> {
    fn drop(&mut self) {
        unsafe { (self.on_free)(self) }
    }
}

unsafe impl<T: Send> Send for FfiVec<T> {}
unsafe impl<T: Send> Sync for FfiVec<T> {}
