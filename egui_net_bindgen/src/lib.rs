#![feature(formatting_options)]

use convert_case::*;
use egui::Id;
use egui::class::*;
use egui::collapsing_header::*;
use egui::color_picker::*;
use egui::containers::menu::*;
use egui::containers::*;
use egui::ecolor::*;
use egui::emath::easing::*;
use egui::emath::*;
use egui::epaint::Primitive;
use egui::epaint::text::cursor::*;
use egui::epaint::text::*;
use egui::epaint::*;
use egui::layers::*;
use egui::load::*;
use egui::os::*;
use egui::output::*;
use egui::scroll_area::*;
use egui::style::*;
use egui::text::*;
use egui::text_edit::*;
use egui::text_selection::visuals::*;
use egui::text_selection::*;
use egui::util::undoer::*;
use egui::widget_style::*;
use egui::widgets::*;
use egui::*;
use egui::{Rect, Vec2};
use egui_extras::syntax_highlighting::*;
use egui_extras::*;
use egui_plot::Span;
use egui_plot::*;
use rustdoc_types::Id as RdId;
use rustdoc_types::Path as RdPath;
use rustdoc_types::*;
use serde_generate::csharp::*;
use serde_generate::*;
use serde_reflection::*;
use std::borrow::*;
use std::collections::*;
use std::path::*;

/// Types with a lifetime parameter that only ever holds skipped callbacks, so FFI signatures use `'static`.
const STATIC_LIFETIME_TYS: &[&str] = &["ValueFormat", "DragValueSettings"];

/// Functions to exclude when automatically generating bindings.
const BINDING_EXCLUDE_FNS: &[&str] = &[
    // These functions return references which need to be converted to values
    "egui_text_selection_text_cursor_state_slice_char_range",
    "egui_ui_Ui_spacing",
    "egui_ui_Ui_spacing_mut",
    "egui_layers_GraphicLayers_entry",
    "egui_ui_Ui_style_mut",
    "egui_ui_Ui_style",
    "egui_ui_Ui_layout",
    "egui_ui_Ui_visuals",
    //"egui_ui_Ui_visuals_mut",
    "egui_ui_Ui_stack",
    // These functions have weird parameter types or generics
    // Takes a destructuring array pattern (`[from, to]: [Color32; 2]`) as a parameter, which the
    // autobinder can't turn into a valid wrapper closure parameter name.
    "epaint_shapes_shape_Shape_gradient_rect",
    "epaint_image_ColorImage_region_by_pixels",
    "epaint_shapes_bezier_shape_CubicBezierShape_split_range",
    "egui_data_output_WidgetInfo_text_selection_changed",
    "ecolor_hsva_Hsva_from_additive_srgb",
    "ecolor_hsva_Hsva_from_srgba_unmultiplied",
    "ecolor_hsva_Hsva_from_srgba_premultiplied",
    "ecolor_hsva_Hsva_from_srgb",
    "ecolor_hsva_rgb_from_hsv",
    "ecolor_hsva_hsv_from_rgb",
    "emath_format_with_decimals_in_range",
    "egui_drag_and_drop_DragAndDrop_has_payload_of_type",
    // These functions generate as properties, but should be methods
    "egui_ui_Ui_next_auto_id",
    "egui_ui_Ui_separator",
    "egui_ui_Ui_spinner",
    // Plot: bound manually
    "egui_plot_plot_Plot_show",
    "egui_plot_plot_Plot_allow_zoom",
    "egui_plot_plot_Plot_allow_drag",
    "egui_plot_plot_Plot_allow_scroll",
    "egui_plot_plot_Plot_allow_axis_zoom_drag",
    // ValueFormat: the callbacks are not serialized, so a format built by these would silently lose them
    "egui_widgets_value_format_ValueFormat_binary",
    "egui_widgets_value_format_ValueFormat_octal",
    "egui_widgets_value_format_ValueFormat_hexadecimal",
    // Popup: bound manually
    "egui_containers_popup_Popup_open_id",
    // Moved or new in egui 0.37: cannot be bound
    "egui_text_selection_accesskit_text_update_accesskit_for_text_widget",
    "egui_id_salt_IdSalt_new",
    // Rect: bound manually
    "emath_rect_Rect_center",
    "emath_rect_Rect_set_center",
];

/// Types to exclude from generation.
const BINDING_EXCLUDE_TYPES: &[&str] = &[
    "History",
    "",
    "Fonts",
    // Private types
    "Tessellator",
    // Accessibility/accesskit support is not exposed to C# (see README). These are only
    // traced so that `Event`'s `AccessKitActionRequest` variant (removed from the registry
    // in `trace_serde_types`) can be fully enumerated; they have no other reachable use.
    "Action",
    "ActionData",
    "ActionRequest",
    "TreeId",
    "NodeId",
    "ScrollHint",
    "ScrollUnit",
    "Point",
    "TextPosition",
    "TextSelection",
];

/// Types for which fields/serialization logic should not be generated.
const BINDING_EXCLUDE_TYPE_DEFINITIONS: &[&str] = &[
    "Color32",
    "DragPanButtons",
    "Duration",
    "Galley",
    "Id",
    "Response",
    "Sense",
    "UiStack",
];

/// Types that should be converted to `class`es in C# backed by opaque handles.
const HANDLE_TYPES: &[&str] = &["Context", "Painter", "TextureHandle", "Galley"];

/// [`HANDLE_TYPES`] whose instance methods should *not* be marked
/// `[MethodImpl(MethodImplOptions.Synchronized)]`: `Context` does its own fine-grained locking
/// internally, and `Galley` is immutable read-only data once constructed, so per-call locking
/// would only add overhead without protecting anything.
const IMMUTABLE_HANDLE_TYPES: &[&str] = &["Context", "Galley"];

/// Maps a [`HANDLE_TYPES`] entry to the Rust type that is actually heap-allocated for it.
/// Most handle types box themselves directly, but `Galley` is normally passed around
/// behind an `Arc` (so that repeated identical layouts can be returned cheaply via
/// [`std::sync::Arc::clone`]), so the boxed/pointee type for it is `Arc<Galley>` instead.
fn handle_storage_ty_name(name: &str) -> String {
    match name {
        "Galley" => "Arc<Galley>".to_string(),
        _ => name.to_string(),
    }
}

/// Types that should be converted to `ref struct`s in C# backed by pointers.
const POINTER_TYPES: &[&str] = &["FontsView", "Memory", "PlotUi", "Strip", "TableRow", "Ui"];

/// Types that are hand-written in C# as `ref struct`s (e.g. because they hold `ref` fields)
/// and therefore cannot be declared as `record struct`s alongside the rest of the
/// reflection-generated types.
const REF_STRUCT_TYPES: &[&str] = &["Popup", "TextEdit", "Tooltip"];

/// Changes the names of autogenerated namespaces.
const NAMESPACE_RENAMES: &[(&str, &str)] = &[
    ("Egui.Containers.ScrollArea", "Egui.Containers"),
    ("Egui.Containers.CollapsingHeader", "Egui.Containers"),
    ("Egui.Containers.Panel", "Egui.Containers"),
    ("Egui.Class", "Egui"),
    ("Egui.EguiExtras", "Egui.Extras"),
    (
        "Egui.EguiExtras.SyntaxHighlighting",
        "Egui.Extras.SyntaxHighlighting",
    ),
    ("Egui.EguiPlot", "Egui.Plot"),
    ("Egui.Os", "Egui"),
    ("Egui.Response", "Egui"),
    ("Egui.Style", "Egui"),
    ("Egui.TextSelection.TextCursorState", "Egui.TextSelection"),
    ("Egui.TextSelection.Visuals", "Egui.TextSelection"),
    ("Egui.Widgets.ColorPicker", "Egui.Widgets"),
    ("Egui.Widgets.TextEdit", "Egui.Widgets"),
    ("Egui.WidgetStyle", "Egui"),
];

/// Changes the names of autogenerated types.
const TYPE_RENAMES: &[(&str, &str)] = &[
    ("Pos2", "EPos2"),
    ("Vec2", "EVec2"),
    ("Vec2b", "EVec2b"),
    ("Widgets", "WidgetsStyle"),
    ("RangeInclusive", "RangeInclusiveF64"),
    ("WidgetAtom", "AtomLayout"),
    ("SizedWidgetAtom", "SizedAtomLayout"),
    ("AllocatedWidgetAtom", "AllocatedAtomLayout"),
    ("WidgetAtomResponse", "AtomLayoutResponse"),
];

/// Customizes the assigned namespace of types.
const NAMESPACE_OVERRIDES: &[(&str, &str)] = &[];

/// Custom function names to define.
const CUSTOM_FNS: &[&str] = &[
    "egui_EguiFfi_new",
    "egui_context_Context_ref_decrement",
    "egui_context_Context_ref_id",
    "egui_context_Context_run_ffi",
    "egui_painter_Painter_add",
    "egui_ui_Ui_set_enabled",
    "egui_memory_Memory_options",
    "egui_memory_Memory_set_options",
    "egui_containers_collapsing_header_EguiCollapsingStateShowToggleButtonParams_unpack",
    "egui_extras_table_TableBuilder_show",
    "egui_widgets_text_edit_builder_TextEdit_set_galley",
    // `index` collides with the globally-ignored `Index` trait method name
    "egui_extras_table_TableRow_index",
    // `Galley`'s fields are plain fields, not methods, so these are hand-written getters.
    "epaint_text_text_layout_types_Galley_job",
    "epaint_text_text_layout_types_Galley_rows",
    "epaint_text_text_layout_types_Galley_elided",
    "epaint_text_text_layout_types_Galley_rect",
    "epaint_text_text_layout_types_Galley_mesh_bounds",
    "epaint_text_text_layout_types_Galley_num_vertices",
    "epaint_text_text_layout_types_Galley_num_indices",
    "epaint_text_text_layout_types_Galley_pixels_per_point",
];

/// A list of fully-qualified function IDs to ignore during generation.
const IGNORE_FNS: &[&str] = &[
    // Random extra stuff which we don't want that got lumped into documentation
    "alloc_borrow_Cow_as_str",
    "alloc_borrow_Cow_clear",
    "alloc_borrow_Cow_delete_char_range",
    "alloc_borrow_Cow_insert_text",
    "alloc_borrow_Cow_is_mutable",
    "alloc_borrow_Cow_replace_with",
    "alloc_borrow_Cow_take",
    "alloc_string_String_as_str",
    "alloc_string_String_clear",
    "alloc_string_String_delete_char_range",
    "alloc_string_String_insert_text",
    "alloc_string_String_is_mutable",
    "alloc_string_String_replace_with",
    "alloc_string_String_take",
    "alloc_borrow_Cow_type_id",
    "alloc_string_String_type_id",
    "ab_glyph_outlined_Outline",
    "ab_glyph_outlined_OutlineCurve",
    "ahash_random_state_RandomState",
    "alloc_collections_btree_map_Keys",
    "alloc_collections_btree_map_ValuesMut",
    "alloc_collections_btree_map_drop_DropGuard",
    "alloc_vec_drain_drop_DropGuard",
    "core_cell_BorrowRefMut",
    "core_char_decode_DecodeUtf16",
    "core_convert_num_FloatToInt",
    "core_core_arch_simd_u32x4",
    "core_core_arch_simd_u64x4",
    "core_core_arch_x86___m128i",
    "core_core_simd_simd_num_int_SimdInt",
    "core_error_Source",
    "core_fmt_UpperExp",
    "core_iter_adapters_map_while_MapWhile",
    "core_num_nonzero_NonZeroU128_from_f64",
    "core_num_nonzero_NonZeroU128_to_f64",
    "core_num_nonzero_NonZeroU16_from_f64",
    "core_num_nonzero_NonZeroU16_to_f64",
    "core_num_nonzero_NonZeroU32_from_f64",
    "core_num_nonzero_NonZeroU32_to_f64",
    "core_num_nonzero_NonZeroU64_from_f64",
    "core_num_nonzero_NonZeroU64_to_f64",
    "core_num_nonzero_NonZeroU8_from_f64",
    "core_num_nonzero_NonZeroU8_to_f64",
    "core_num_nonzero_NonZeroUsize_from_f64",
    "core_num_nonzero_NonZeroUsize_to_f64",
    "core_pat_RangePattern",
    "core_ptr_unique_Unique",
    "core_slice_iter_RSplitMut",
    "core_str_iter_EscapeDefault",
    "core_str_iter_MatchIndicesInternal",
    "core_sync_atomic_AtomicU16",
    "core_task_wake_LocalWaker",
    "core_core_arch_x86_splat_JustOne",
    "core_core_arch_simd_splat_JustOne",
    "ab_glyph_font_arc_FontArc",
    "alloc_alloc_Global",
    "alloc_alloc_alloc",
    "alloc_collections_btree_set_Range",
    "alloc_collections_vec_deque_iter_mut_IterMut",
    "compiler_builtins_int_big_u256",
    "compiler_builtins_math_libm_support_env_Round",
    "core_array_iter_IntoIter",
    "core_clone_uninit_InitializingSlice",
    "core_core_arch_simd_i32x32",
    "core_core_simd_simd_ptr_mut_ptr_SimdMutPtr",
    "core_error_private_Internal",
    "core_future_ready_Ready",
    "core_iter_adapters_map_Map",
    "core_iter_adapters_map_windows_Buffer",
    "core_iter_adapters_skip_Skip",
    "core_marker_ConstParamTy_",
    "core_marker_PhantomData",
    "core_num_fmt_Formatted",
    "core_ops_arith_Neg",
    "core_ops_async_function_AsyncFnOnce",
    "core_ops_try_trait_Try",
    "core_ptr_with_exposed_provenance",
    "core_slice_iter_ChunksExactMut",
    "core_slice_iter_RSplit",
    "core_sync_atomic_AtomicU32",
    "core_sync_exclusive_Exclusive",
    "hashbrown_raw_RawTable",
    "lock_api_rwlock_RawRwLockRecursive",
    "once_cell",
    "rustc_demangle_TryDemangleError",
    "serde___private_de_StrDeserializer",
    "serde___private_ser_FlatMapSerializeTupleVariantAsMapValue",
    "serde_de_impls_deserialize_BoundVisitor",
    "serde_de_impls_deserialize_SocketAddrKind",
    "std_backtrace_rs_dbghelp_Init",
    "std_backtrace_rs_windows_sys_CONTEXT_0_0",
    "std_backtrace_rs_windows_sys_KNONVOLATILE_CONTEXT_POINTERS_1",
    "std_backtrace_rs_windows_sys_STACKFRAME64",
    "std_backtrace_rs_windows_sys_STACKFRAME_EX",
    "std_backtrace_rs_windows_sys_SYMBOL_INFOW",
    "std_collections_hash_map_OccupiedEntry",
    "std_collections_hash_map_VacantEntry",
    "std_collections_hash_set_Intersection",
    "std_f16",
    "std_io_stdio_StdinRaw",
    "std_panic_PanicHookInfo",
    "std_process_ChildStdin",
    "std_sys_net_connection_socket_TcpListener",
    "std_sys_pal_windows_c_windows_sys_CONSOLE_READCONSOLE_CONTROL",
    "std_sys_pal_windows_c_windows_sys_SYSTEM_INFO_0_0",
    "std_thread_local_AccessError",
    "ttf_parser_NormalizedCoordinate",
    "ttf_parser_ggg_feature_variations_FeatureVariations",
    "ttf_parser_parser_LazyArrayIter16",
    "ttf_parser_parser_Stream",
    "ttf_parser_tables_cff_encoding_Supplement",
    "ttf_parser_tables_feat_FeatureNames",
    "ttf_parser_tables_kerx_Subtable1",
    "ttf_parser_tables_morx_Chain",
    "ttf_parser_tables_morx_Coverage",
    "ttf_parser_tables_svg_SvgDocumentsList",
    "ttf_parser_tables_trak_TrackTableRecord",
    "zerocopy_AsBytes",
    "ab_glyph_font_Font",
    "alloc_collections_btree_append_MergeIter",
    "alloc_collections_btree_map_RangeMut",
    "alloc_collections_btree_set_Iter",
    "alloc_collections_btree_set_val_SetValZST",
    "alloc_ffi_c_str_NulError",
    "alloc_vec",
    "alloc_vec_drain_Drain",
    "bitflags_parser_ParseErrorKind",
    "compiler_builtins_math_libm_fma_Norm",
    "core_core_arch_simd_i8x32",
    "core_core_arch_simd_m16x16",
    "core_core_arch_simd_u32x2",
    "core_fmt_Arguments",
    "core_marker_UnsizedConstParamTy",
    "core_net_ip_addr_Ipv6MulticastScope",
    "core_ops_bit_Shl",
    "core_ops_range_Bound",
    "core_ops_range_RangeBounds",
    "core_ptr_without_provenance",
    "core_slice_iter_SplitInclusiveMut",
    "core_str_BytesIsNotEmpty",
    "core_str_pattern_MultiCharEqSearcher",
    "core_str_pattern_SearchStep",
    "epaint_texture_handle_TextureHandle_drop",
    // `Drop::drop` cannot be called manually; `TextureManager`'s heap allocation (like any
    // `EguiHandle`-backed object) is freed via `egui_drop` once the C# wrapper is collected,
    // which runs this `Drop` impl automatically.
    "epaint_textures_TextureManager_drop",
    "epaint_shapes_paint_callback_PaintCallbackInfo_clip_rect_in_pixels",
    "epaint_shapes_paint_callback_PaintCallbackInfo_viewport_in_pixels",
    "egui_containers_frame_Frame_show_dyn",
    "epaint_text_fonts_GalleyCache",
    // Galley serde helpers added for the FFI layer; `pub` only because other crates call them
    "epaint_text_text_layout_types_Galley_ffi_serialize_arc_handle",
    "epaint_text_text_layout_types_Galley_ffi_deserialize_arc_handle",
    // AllocatedAtomLayout: bound manually
    "egui_atomics_atom_layout_AllocatedAtomLayout_iter_kinds",
    "egui_atomics_atom_layout_AllocatedAtomLayout_iter_kinds_mut",
    "egui_atomics_atom_layout_AllocatedAtomLayout_map_kind",
    "egui_atomics_atom_layout_AllocatedAtomLayout_iter_images",
    "egui_atomics_atom_layout_AllocatedAtomLayout_iter_images_mut",
    "egui_atomics_atom_layout_AllocatedAtomLayout_iter_texts",
    "egui_atomics_atom_layout_AllocatedAtomLayout_iter_texts_mut",
    "egui_atomics_atom_layout_AllocatedAtomLayout_map_images",
    // SizedAtomLayout: manually bound (client-side, mirroring Atoms.cs - no FFI call needed)
    "egui_atomics_atom_layout_SizedAtomLayout_iter_kinds",
    "egui_atomics_atom_layout_SizedAtomLayout_iter_kinds_mut",
    "egui_atomics_atom_layout_SizedAtomLayout_map_kind",
    "egui_atomics_atom_layout_SizedAtomLayout_iter_images",
    "egui_atomics_atom_layout_SizedAtomLayout_iter_images_mut",
    "egui_atomics_atom_layout_SizedAtomLayout_iter_texts",
    "egui_atomics_atom_layout_SizedAtomLayout_iter_texts_mut",
    "egui_atomics_atom_layout_SizedAtomLayout_map_images",
    // SizedContainerAtom: manually bound (client-side, over the sized atoms)
    "egui_atomics_container_atom_SizedContainerAtom_iter_kinds",
    "egui_atomics_container_atom_SizedContainerAtom_iter_kinds_mut",
    "egui_atomics_container_atom_SizedContainerAtom_map_kind",
    "egui_atomics_container_atom_SizedContainerAtom_iter_images",
    "egui_atomics_container_atom_SizedContainerAtom_iter_images_mut",
    "egui_atomics_container_atom_SizedContainerAtom_iter_texts",
    "egui_atomics_container_atom_SizedContainerAtom_iter_texts_mut",
    "egui_atomics_container_atom_SizedContainerAtom_map_images",
    // AtomExt: only sets fields, which are public on the C# `Atom`
    "egui_atomics_atom_ext_AtomExt_atom_id",
    "egui_atomics_atom_ext_AtomExt_atom_size",
    "egui_atomics_atom_ext_AtomExt_atom_grow",
    "egui_atomics_atom_ext_AtomExt_atom_shrink",
    "egui_atomics_atom_ext_AtomExt_atom_max_size",
    "egui_atomics_atom_ext_AtomExt_atom_max_width",
    "egui_atomics_atom_ext_AtomExt_atom_max_height",
    "egui_atomics_atom_ext_AtomExt_atom_align",
    // Align2::new: bound manually as a client-side constructor
    "emath_align_Align2_new",
    // Id::with: bound manually as `With(IdSalt)` over `with_salt`; the generated call would hash the salt twice
    "egui_id_Id_with",
    // FontData::from_blob, from_owned and from_static: bound manually by setting the font field client-side
    "epaint_text_font_data_FontData_from_blob",
    "epaint_text_font_data_FontData_from_owned",
    "epaint_text_font_data_FontData_from_static",
    // ClassName and Classes: bound manually as client-side string and collection logic
    "egui_class_class_name_ClassName_as_str",
    "egui_class_class_name_ClassName_from_static",
    "egui_class_class_name_ClassName_new",
    "egui_class_classes_Classes_as_slice",
    "egui_class_classes_Classes_classes_mut",
    "egui_class_classes_Classes_into_iter",
    "egui_class_classes_Classes_iter",
    "egui_class_has_classes_HasClasses_has_class",
    "egui_class_has_classes_HasClasses_set_class",
    // AtomKind::closure: takes an `impl FnOnce(&Ui, IntoSizedArgs) -> IntoSizedResult`. Rust
    // closures cannot cross the C# FFI boundary as a stored/later-invoked value (unlike the
    // synchronous, scope-bound `EguiCallback` pattern used elsewhere), so this will never be
    // bindable - intentionally left out rather than tracked as still-missing.
    "egui_atomics_atom_kind_AtomKind_closure",
    // Atoms: manually bound
    "egui_atomics_atoms_Atoms_from_iter",
    "egui_atomics_atoms_Atoms_into_iter",
    "egui_atomics_atoms_Atoms_iter_kinds",
    "egui_atomics_atoms_Atoms_iter_kinds_mut",
    "egui_atomics_atoms_Atoms_map_kind",
    "egui_atomics_atoms_Atoms_map_atoms",
    "egui_atomics_atoms_Atoms_iter_images",
    "egui_atomics_atoms_Atoms_iter_images_mut",
    "egui_atomics_atoms_Atoms_iter_texts",
    "egui_atomics_atoms_Atoms_iter_texts_mut",
    "egui_atomics_atoms_Atoms_map_images",
    "egui_atomics_atoms_Atoms_map_texts",
    // Checkbox: manually bound
    "egui_widgets_checkbox_Checkbox_atoms",
    "egui_widgets_checkbox_Checkbox_indeterminate",
    "egui_widgets_checkbox_Checkbox_new",
    "egui_widgets_checkbox_Checkbox_without_text",
    "egui_widgets_checkbox_Checkbox_classes_mut",
    // classes_mut: a live &mut Classes can't cross the C# FFI boundary, so instead each type's
    // C# wrapper gets a `SetClasses(Classes)` method that replaces the whole value at once
    // (mirroring the `Context.SetXxx`-style setters).
    "egui_ui_builder_UiBuilder_classes_mut",
    "egui_widgets_button_Button_classes_mut",
    "egui_widgets_separator_Separator_classes_mut",
    // ClosableTag: private type
    "egui_containers_close_tag_ClosableTag_default",
    "egui_containers_close_tag_ClosableTag_set_close",
    "egui_containers_close_tag_ClosableTag_should_close",
    // ComboBox: bound manually
    "egui_containers_combo_box_ComboBox_icon",
    "egui_containers_combo_box_ComboBox_show_index",
    // ComboBox: not yet implemented:
    "egui_containers_combo_box_ComboBox_popup_style",
    // DatePickerButton: bound manually
    "egui_extras_datepicker_button_DatePickerButton_arrows",
    "egui_extras_datepicker_button_DatePickerButton_calendar",
    "egui_extras_datepicker_button_DatePickerButton_calendar_week",
    "egui_extras_datepicker_button_DatePickerButton_combo_boxes",
    "egui_extras_datepicker_button_DatePickerButton_format",
    "egui_extras_datepicker_button_DatePickerButton_highlight_weekends",
    "egui_extras_datepicker_button_DatePickerButton_id_salt",
    "egui_extras_datepicker_button_DatePickerButton_new",
    "egui_extras_datepicker_button_DatePickerButton_reverse_years",
    "egui_extras_datepicker_button_DatePickerButton_show_icon",
    "egui_extras_datepicker_button_DatePickerButton_start_end_years",
    "egui_extras_datepicker_button_DatePickerButton_year_scroll_to",
    // DragValue: bound manually
    "egui_widgets_drag_value_DragValue_binary",
    "egui_widgets_drag_value_DragValue_classes_mut",
    "egui_widgets_drag_value_DragValue_clip_text",
    "egui_widgets_drag_value_DragValue_format",
    "egui_widgets_drag_value_DragValue_min_size",
    "egui_widgets_drag_value_DragValue_clamp_existing_to_range",
    "egui_widgets_drag_value_DragValue_custom_formatter",
    "egui_widgets_drag_value_DragValue_custom_parser",
    "egui_widgets_drag_value_DragValue_fixed_decimals",
    "egui_widgets_drag_value_DragValue_from_get_set",
    "egui_widgets_drag_value_DragValue_hexadecimal",
    "egui_widgets_drag_value_DragValue_max_decimals",
    "egui_widgets_drag_value_DragValue_max_decimals_opt",
    "egui_widgets_drag_value_DragValue_min_decimals",
    "egui_widgets_drag_value_DragValue_new",
    "egui_widgets_drag_value_DragValue_octal",
    "egui_widgets_drag_value_DragValue_prefix",
    "egui_widgets_drag_value_DragValue_range",
    "egui_widgets_drag_value_DragValue_speed",
    "egui_widgets_drag_value_DragValue_suffix",
    "egui_widgets_drag_value_DragValue_update_while_editing",
    // FontsImpl: private type
    "epaint_text_fonts_FontsImpl_definitions",
    "epaint_text_fonts_FontsImpl_font",
    "epaint_text_fonts_FontsImpl_has_glyph",
    "epaint_text_fonts_FontsImpl_has_glyphs",
    "epaint_text_fonts_FontsImpl_new",
    "epaint_text_fonts_FontsImpl_pixels_per_point",
    // Grid: bound manually
    "egui_grid_Grid_striped",
    "egui_grid_Grid_with_row_color",
    // HeaderResponse: bound manually
    "egui_containers_collapsing_header_HeaderResponse_body",
    "egui_containers_collapsing_header_HeaderResponse_body_unindented",
    "egui_containers_collapsing_header_HeaderResponse_is_open",
    "egui_containers_collapsing_header_HeaderResponse_set_open",
    "egui_containers_collapsing_header_HeaderResponse_toggle",
    // Mutex: private type
    "epaint_mutex_mutex_impl_Mutex_default",
    "epaint_mutex_mutex_impl_Mutex_lock",
    "epaint_mutex_mutex_impl_Mutex_new",
    "epaint_mutex_rw_lock_impl_RwLock_default",
    "epaint_mutex_rw_lock_impl_RwLock_new",
    "epaint_mutex_rw_lock_impl_RwLock_read",
    "epaint_mutex_rw_lock_impl_RwLock_write",
    // CacheStorage: not possible to bind to C# due to generics
    "egui_cache_cache_storage_CacheStorage_cache",
    "egui_cache_cache_storage_CacheStorage_default",
    "egui_cache_cache_storage_CacheStorage_update",
    // CollapsingHeader: not yet implemented
    "egui_containers_collapsing_header_CollapsingHeader_icon",
    // CollapsingResponse: bound manually
    "egui_containers_collapsing_header_CollapsingResponse_fully_closed",
    "egui_containers_collapsing_header_CollapsingResponse_fully_open",
    // ColorImage: bound manually
    "epaint_image_ColorImage_from_gray_iter",
    // Context: manually-defined functions
    "egui_context_Context_style_mut",
    "egui_context_Context_style_mut_of",
    "egui_context_Context_all_styles_mut",
    "egui_context_Context_animate_bool_with_easing",
    "egui_context_Context_animate_bool_with_time_and_easing",
    "egui_context_Context_options",
    "egui_context_Context_options_mut",
    "egui_context_Context_data",
    "egui_context_Context_data_mut",
    "egui_context_Context_fonts",
    // Context: not yet implemented
    "egui_context_Context_set_immediate_viewport_renderer",
    "egui_context_Context_set_request_repaint_callback",
    "egui_context_Context_show_viewport_deferred",
    "egui_context_Context_show_viewport_immediate",
    "egui_context_Context_loaders",
    "egui_context_Context_on_begin_pass",
    "egui_context_Context_on_end_pass",
    "egui_context_Context_add_bytes_loader",
    "egui_context_Context_add_image_loader",
    "egui_context_Context_add_texture_loader",
    // Frame: redudant function (same as NONE)
    "egui_containers_frame_Frame_new",
    // DragAndDrop: not possible to bind to C# due to generics
    "egui_drag_and_drop_DragAndDrop_default",
    "egui_drag_and_drop_DragAndDrop_has_payload_of_type",
    "egui_drag_and_drop_DragAndDrop_payload",
    "egui_drag_and_drop_DragAndDrop_set_payload",
    "egui_drag_and_drop_DragAndDrop_take_payload",
    // DragPanButtons: bindings are written manually
    "egui_containers_scene_DragPanButtons_all",
    "egui_containers_scene_DragPanButtons_bitand",
    "egui_containers_scene_DragPanButtons_bitand_assign",
    "egui_containers_scene_DragPanButtons_bitor",
    "egui_containers_scene_DragPanButtons_bitor_assign",
    "egui_containers_scene_DragPanButtons_bitxor",
    "egui_containers_scene_DragPanButtons_bitxor_assign",
    "egui_containers_scene_DragPanButtons_complement",
    "egui_containers_scene_DragPanButtons_contains",
    "egui_containers_scene_DragPanButtons_default",
    "egui_containers_scene_DragPanButtons_difference",
    "egui_containers_scene_DragPanButtons_empty",
    "egui_containers_scene_DragPanButtons_extend",
    "egui_containers_scene_DragPanButtons_from_bits_truncate",
    "egui_containers_scene_DragPanButtons_from_iter",
    "egui_containers_scene_DragPanButtons_from_name",
    "egui_containers_scene_DragPanButtons_insert",
    "egui_containers_scene_DragPanButtons_intersection",
    "egui_containers_scene_DragPanButtons_intersects",
    "egui_containers_scene_DragPanButtons_into_iter",
    "egui_containers_scene_DragPanButtons_is_all",
    "egui_containers_scene_DragPanButtons_is_empty",
    "egui_containers_scene_DragPanButtons_iter",
    "egui_containers_scene_DragPanButtons_iter_names",
    "egui_containers_scene_DragPanButtons_not",
    "egui_containers_scene_DragPanButtons_remove",
    "egui_containers_scene_DragPanButtons_set",
    "egui_containers_scene_DragPanButtons_symmetric_difference",
    "egui_containers_scene_DragPanButtons_toggle",
    "egui_containers_scene_DragPanButtons_union",
    // FontData: redundant function
    "epaint_text_fonts_FontData_from_static",
    // Image: bound manually
    "egui_widgets_image_Image_uri",
    // Loaders: implementation detail type
    "egui_load_Loaders_default",
    "egui_load_Loaders_end_pass",
    "egui_load_bytes_loader_DefaultBytesLoader_byte_size",
    "egui_load_bytes_loader_DefaultBytesLoader_default",
    "egui_load_bytes_loader_DefaultBytesLoader_forget",
    "egui_load_bytes_loader_DefaultBytesLoader_forget_all",
    "egui_load_bytes_loader_DefaultBytesLoader_id",
    "egui_load_bytes_loader_DefaultBytesLoader_insert",
    "egui_load_bytes_loader_DefaultBytesLoader_load",
    "egui_load_texture_loader_DefaultTextureLoader_byte_size",
    "egui_load_texture_loader_DefaultTextureLoader_default",
    "egui_load_texture_loader_DefaultTextureLoader_end_pass",
    "egui_load_texture_loader_DefaultTextureLoader_forget",
    "egui_load_texture_loader_DefaultTextureLoader_forget_all",
    "egui_load_texture_loader_DefaultTextureLoader_id",
    "egui_load_texture_loader_DefaultTextureLoader_load",
    // Fonts: pointer-only class
    "epaint_text_fonts_Fonts_new",
    "epaint_text_fonts_Fonts_begin_pass",
    "epaint_text_fonts_Fonts_definitions",
    "epaint_text_fonts_Fonts_font_atlas_fill_ratio",
    "epaint_text_fonts_Fonts_font_image_delta",
    "epaint_text_fonts_Fonts_font_image_resolution",
    "epaint_text_fonts_Fonts_has_glyph",
    "epaint_text_fonts_Fonts_has_glyphs",
    "epaint_text_fonts_Fonts_image",
    "epaint_text_fonts_Fonts_max_texture_side",
    "epaint_text_fonts_Fonts_num_galleys_in_cache",
    "epaint_text_fonts_Fonts_with_pixels_per_point",
    // Fonts: newly added in egui 0.37, and likewise never reachable from a bound function
    "epaint_text_fonts_Fonts_add_glyph_rasterizer",
    "epaint_text_fonts_Fonts_discovered_fonts",
    "epaint_text_fonts_Fonts_layout_uncached",
    "epaint_text_fonts_Fonts_layout_uncached_for_viewport",
    "epaint_text_fonts_Fonts_missing_glyph_policy",
    "epaint_text_fonts_Fonts_retain_galley_caches",
    "epaint_text_fonts_Fonts_set_glyph_rasterizers",
    "epaint_text_fonts_Fonts_set_missing_glyph_policy",
    "epaint_text_fonts_Fonts_used_since_begin_pass",
    "epaint_text_fonts_Fonts_with_font_providers",
    "epaint_text_fonts_Fonts_with_glyph_rasterizer",
    "epaint_text_fonts_Fonts_with_missing_glyph_policy",
    "epaint_text_fonts_Fonts_with_pixels_per_point_for_viewport",
    // ViewportKey: only a layout-cache key for the unreachable `Fonts` methods
    "epaint_text_fonts_ViewportKey_default",
    "epaint_text_fonts_ViewportKey_new",
    // `Fonts::options` forwards to the same `TextureAtlas::options` call already reachable
    // through `FontsView` (see `epaint_texture_atlas_TextureAtlas_options` below) - `Fonts`
    // itself is never reachable from any bound function (`Context::fonts`/`fonts_mut` only ever
    // hand out a `FontsView`), so it's excluded here for the same reason as the rest of `Fonts`.
    "epaint_text_fonts_Fonts_options",
    // History: not possible to bind to C# due to generics
    "emath_history_History_average",
    "emath_history_History_bandwidth",
    "emath_history_History_clear",
    "emath_history_History_duration",
    "emath_history_History_flush",
    "emath_history_History_is_empty",
    "emath_history_History_iter",
    "emath_history_History_latest",
    "emath_history_History_latest_mut",
    "emath_history_History_len",
    "emath_history_History_max_age",
    "emath_history_History_max_len",
    "emath_history_History_mean_time_interval",
    "emath_history_History_new",
    "emath_history_History_rate",
    "emath_history_History_sum",
    "emath_history_History_total_count",
    "emath_history_History_values",
    "emath_history_History_velocity",
    // IdTypeMap: not possible to bind to C# due to generics. Rather than round-trip through
    // Rust's IdTypeMap (which would still need a `dyn Any`/generic-erasing workaround on the C#
    // side), `Egui.Util.IdTypeMap` is a separate, purely C#-side store keyed by `System.Type`.
    "egui_util_id_type_map_IdTypeMap_clear",
    "egui_util_id_type_map_IdTypeMap_count",
    "egui_util_id_type_map_IdTypeMap_count_serialized",
    "egui_util_id_type_map_IdTypeMap_default",
    "egui_util_id_type_map_IdTypeMap_get_persisted",
    "egui_util_id_type_map_IdTypeMap_get_persisted_mut_or",
    "egui_util_id_type_map_IdTypeMap_get_persisted_mut_or_default",
    "egui_util_id_type_map_IdTypeMap_get_persisted_mut_or_insert_with",
    "egui_util_id_type_map_IdTypeMap_get_temp",
    "egui_util_id_type_map_IdTypeMap_get_temp_mut_or",
    "egui_util_id_type_map_IdTypeMap_get_temp_mut_or_default",
    "egui_util_id_type_map_IdTypeMap_get_temp_mut_or_insert_with",
    "egui_util_id_type_map_IdTypeMap_get_temp_raw",
    "egui_util_id_type_map_IdTypeMap_get_temp_raw_mut",
    "egui_util_id_type_map_IdTypeMap_insert_persisted",
    "egui_util_id_type_map_IdTypeMap_insert_temp",
    "egui_util_id_type_map_IdTypeMap_is_empty",
    "egui_util_id_type_map_IdTypeMap_len",
    "egui_util_id_type_map_IdTypeMap_max_bytes_per_type",
    "egui_util_id_type_map_IdTypeMap_remove",
    "egui_util_id_type_map_IdTypeMap_remove_by_type",
    "egui_util_id_type_map_IdTypeMap_remove_temp",
    "egui_util_id_type_map_IdTypeMap_remove_temp_raw",
    "egui_util_id_type_map_IdTypeMap_set_max_bytes_per_type",
    "egui_util_id_type_map_IdTypeMap_temp_keys",
    "egui_util_id_type_map_RawKey_new",
    "egui_util_id_type_map_TypeId_of",
    // Scene: redundant function (same as default)
    "egui_containers_scene_Scene_new",
    // Sides: redundant function (same as default)
    "egui_containers_sides_Sides_new",
    // SubMenu: redundant function (same as default)
    "egui_containers_menu_SubMenu_new",
    // MenuBar: redundant function (same as default)
    "egui_containers_menu_MenuBar_new",
    // MenuConfig: redundant function (same as default)
    "egui_containers_menu_MenuConfig_new",
    // MenuState: bound manually
    "egui_containers_menu_MenuState_from_ui",
    // Mutex: implementation detail
    "epaint_mutex_Mutex_default",
    "epaint_mutex_Mutex_lock",
    "epaint_mutex_Mutex_new",
    "epaint_mutex_RwLock_default",
    "epaint_mutex_RwLock_new",
    "epaint_mutex_RwLock_read",
    "epaint_mutex_RwLock_write",
    // old_popup: deprecated
    "egui_containers_old_popup_popup_above_or_below_widget",
    "egui_containers_old_popup_popup_below_widget",
    "egui_containers_old_popup_show_tooltip",
    "egui_containers_old_popup_show_tooltip_at",
    "egui_containers_old_popup_show_tooltip_at_pointer",
    "egui_containers_old_popup_show_tooltip_for",
    "egui_containers_old_popup_show_tooltip_text",
    "egui_containers_old_popup_was_tooltip_open_last_frame",
    // Layout: method definitions are just gettings for public fields
    "egui_layout_Layout_cross_align",
    "egui_layout_Layout_cross_justify",
    "egui_layout_Layout_main_align",
    "egui_layout_Layout_main_dir",
    "egui_layout_Layout_main_justify",
    "egui_layout_Layout_main_wrap",
    // MenuState: deprecated functions (old type definition)
    "egui_menu_MenuState_area_contains",
    "egui_menu_MenuState_new",
    // Mesh: bound manually
    "epaint_mesh_Mesh_triangles",
    // Painter: bound manually
    "egui_painter_Painter_ctx",
    "egui_painter_Painter_fonts",
    "egui_painter_Painter_fonts_mut",
    "egui_painter_Painter_extend",
    // Rect: bound manually
    "emath_rect_Rect_bottom",
    "emath_rect_Rect_bottom_mut",
    "emath_rect_Rect_set_bottom",
    "emath_rect_Rect_top",
    "emath_rect_Rect_top_mut",
    "emath_rect_Rect_set_top",
    "emath_rect_Rect_left",
    "emath_rect_Rect_left_mut",
    "emath_rect_Rect_set_left",
    "emath_rect_Rect_right",
    "emath_rect_Rect_right_mut",
    "emath_rect_Rect_set_right",
    "emath_rect_Rect_height",
    "emath_rect_Rect_set_height",
    "emath_rect_Rect_width",
    "emath_rect_Rect_set_width",
    // Response: bound manually
    "egui_response_Response_context_menu",
    "egui_response_Response_on_disabled_hover_ui",
    "egui_response_Response_on_hover_ui",
    "egui_response_Response_on_hover_ui_at_pointer",
    "egui_response_Response_show_tooltip_ui",
    "egui_response_Response_dnd_hover_payload",
    "egui_response_Response_dnd_release_payload",
    "egui_response_Response_dnd_set_drag_payload",
    // Sense: bound manually
    "egui_sense_Sense_all",
    "egui_sense_Sense_bitand",
    "egui_sense_Sense_bitand_assign",
    "egui_sense_Sense_bitor",
    "egui_sense_Sense_bitor_assign",
    "egui_sense_Sense_bitxor",
    "egui_sense_Sense_bitxor_assign",
    "egui_sense_Sense_click",
    "egui_sense_Sense_click_and_drag",
    "egui_sense_Sense_clone",
    "egui_sense_Sense_complement",
    "egui_sense_Sense_contains",
    "egui_sense_Sense_difference",
    "egui_sense_Sense_drag",
    "egui_sense_Sense_empty",
    "egui_sense_Sense_extend",
    "egui_sense_Sense_focusable_noninteractive",
    "egui_sense_Sense_from_bits_truncate",
    "egui_sense_Sense_from_iter",
    "egui_sense_Sense_from_name",
    "egui_sense_Sense_hover",
    "egui_sense_Sense_insert",
    "egui_sense_Sense_intersection",
    "egui_sense_Sense_intersects",
    "egui_sense_Sense_into_iter",
    "egui_sense_Sense_is_all",
    "egui_sense_Sense_is_empty",
    "egui_sense_Sense_iter",
    "egui_sense_Sense_iter_names",
    "egui_sense_Sense_not",
    "egui_sense_Sense_remove",
    "egui_sense_Sense_set",
    "egui_sense_Sense_sub",
    "egui_sense_Sense_sub_assign",
    "egui_sense_Sense_symmetric_difference",
    "egui_sense_Sense_toggle",
    "egui_sense_Sense_union",
    // RangeSlider: bound manually
    "egui_widgets_range_slider_RangeSlider_binary",
    "egui_widgets_range_slider_RangeSlider_clamping",
    "egui_widgets_range_slider_RangeSlider_custom_formatter",
    "egui_widgets_range_slider_RangeSlider_custom_parser",
    "egui_widgets_range_slider_RangeSlider_drag_value",
    "egui_widgets_range_slider_RangeSlider_drag_value_speed",
    "egui_widgets_range_slider_RangeSlider_fixed_decimals",
    "egui_widgets_range_slider_RangeSlider_format",
    "egui_widgets_range_slider_RangeSlider_from_get_set",
    "egui_widgets_range_slider_RangeSlider_handle_shape",
    "egui_widgets_range_slider_RangeSlider_hexadecimal",
    "egui_widgets_range_slider_RangeSlider_integer",
    "egui_widgets_range_slider_RangeSlider_largest_finite",
    "egui_widgets_range_slider_RangeSlider_logarithmic",
    "egui_widgets_range_slider_RangeSlider_max_decimals",
    "egui_widgets_range_slider_RangeSlider_max_decimals_opt",
    "egui_widgets_range_slider_RangeSlider_min_decimals",
    "egui_widgets_range_slider_RangeSlider_min_separation",
    "egui_widgets_range_slider_RangeSlider_new",
    "egui_widgets_range_slider_RangeSlider_octal",
    "egui_widgets_range_slider_RangeSlider_orientation",
    "egui_widgets_range_slider_RangeSlider_prefix",
    "egui_widgets_range_slider_RangeSlider_show_value",
    "egui_widgets_range_slider_RangeSlider_smallest_positive",
    "egui_widgets_range_slider_RangeSlider_smart_aim",
    "egui_widgets_range_slider_RangeSlider_spec",
    "egui_widgets_range_slider_RangeSlider_step_by",
    "egui_widgets_range_slider_RangeSlider_suffix",
    "egui_widgets_range_slider_RangeSlider_text",
    "egui_widgets_range_slider_RangeSlider_text_color",
    "egui_widgets_range_slider_RangeSlider_update_while_editing",
    "egui_widgets_range_slider_RangeSlider_vertical",
    // Legend::hidden_items: bound manually by setting the field client-side
    "egui_plot_overlays_legend_Legend_hidden_items",
    // Slider: bound manually
    "egui_widgets_slider_Slider_binary",
    "egui_widgets_slider_Slider_drag_value",
    "egui_widgets_slider_Slider_format",
    "egui_widgets_slider_Slider_spec",
    "egui_widgets_slider_Slider_clamping",
    "egui_widgets_slider_Slider_custom_formatter",
    "egui_widgets_slider_Slider_custom_parser",
    "egui_widgets_slider_Slider_drag_value_speed",
    "egui_widgets_slider_Slider_fixed_decimals",
    "egui_widgets_slider_Slider_from_get_set",
    "egui_widgets_slider_Slider_handle_shape",
    "egui_widgets_slider_Slider_hexadecimal",
    "egui_widgets_slider_Slider_integer",
    "egui_widgets_slider_Slider_largest_finite",
    "egui_widgets_slider_Slider_logarithmic",
    "egui_widgets_slider_Slider_max_decimals",
    "egui_widgets_slider_Slider_max_decimals_opt",
    "egui_widgets_slider_Slider_min_decimals",
    "egui_widgets_slider_Slider_new",
    "egui_widgets_slider_Slider_octal",
    "egui_widgets_slider_Slider_orientation",
    "egui_widgets_slider_Slider_prefix",
    "egui_widgets_slider_Slider_show_value",
    "egui_widgets_slider_Slider_smallest_positive",
    "egui_widgets_slider_Slider_smart_aim",
    "egui_widgets_slider_Slider_step_by",
    "egui_widgets_slider_Slider_suffix",
    "egui_widgets_slider_Slider_text",
    "egui_widgets_slider_Slider_text_color",
    "egui_widgets_slider_Slider_trailing_fill",
    "egui_widgets_slider_Slider_update_while_editing",
    "egui_widgets_slider_Slider_vertical",
    // Strip: bound manually
    "egui_extras_strip_Strip_drop",
    // `Strip::strip` is reimplemented client-side by composing `Strip::cell` with a fresh
    // `StripBuilder`, since it takes a `StripBuilder` by value as its callback argument.
    "egui_extras_strip_Strip_strip",
    "egui_extras_strip_StripBuilder_cell_layout",
    "egui_extras_strip_StripBuilder_clip",
    "egui_extras_strip_StripBuilder_new",
    "egui_extras_strip_StripBuilder_sense",
    "egui_extras_strip_StripBuilder_size",
    "egui_extras_strip_StripBuilder_sizes",
    // Table: bound manually
    "egui_extras_table_TableBody_drop",
    "egui_extras_table_TableBuilder_animate_scrolling",
    "egui_extras_table_TableBuilder_auto_shrink",
    "egui_extras_table_TableBuilder_body",
    "egui_extras_table_TableBuilder_cell_layout",
    "egui_extras_table_TableBuilder_column",
    "egui_extras_table_TableBuilder_columns",
    "egui_extras_table_TableBuilder_drag_to_scroll",
    "egui_extras_table_TableBuilder_header",
    "egui_extras_table_TableBuilder_id_salt",
    "egui_extras_table_TableBuilder_max_scroll_height",
    "egui_extras_table_TableBuilder_min_scrolled_height",
    "egui_extras_table_TableBuilder_new",
    "egui_extras_table_TableBuilder_reset",
    "egui_extras_table_TableBuilder_resizable",
    "egui_extras_table_TableBuilder_scroll_bar_visibility",
    "egui_extras_table_TableBuilder_scroll_to_row",
    "egui_extras_table_TableBuilder_sense",
    "egui_extras_table_TableBuilder_stick_to_bottom",
    "egui_extras_table_TableBuilder_striped",
    "egui_extras_table_TableBuilder_vertical_scroll_offset",
    "egui_extras_table_TableBuilder_vscroll",
    "egui_extras_table_TableRow_drop",
    "egui_extras_table_Table_body",
    "egui_extras_table_Table_ui_mut",
    // Tooltip: bound manually
    "egui_containers_tooltip_Tooltip_accessible_name",
    "egui_containers_tooltip_Tooltip_always_open",
    "egui_containers_tooltip_Tooltip_at_pointer",
    "egui_containers_tooltip_Tooltip_for_disabled",
    "egui_containers_tooltip_Tooltip_for_enabled",
    "egui_containers_tooltip_Tooltip_for_widget",
    "egui_containers_tooltip_Tooltip_gap",
    "egui_containers_tooltip_Tooltip_layout",
    "egui_containers_tooltip_Tooltip_width",
    // AllocInfo: private type
    "epaint_stats_AllocInfo_default",
    "epaint_stats_AllocInfo_format",
    "epaint_stats_AllocInfo_from_galley",
    "epaint_stats_AllocInfo_from_mesh",
    "epaint_stats_AllocInfo_from_slice",
    "epaint_stats_AllocInfo_megabytes",
    "epaint_stats_AllocInfo_num_allocs",
    "epaint_stats_AllocInfo_num_bytes",
    "epaint_stats_AllocInfo_num_elements",
    "epaint_stats_AllocInfo_sum",
    // InnerResponse: not possible to bind to C# due to generics
    "egui_response_InnerResponse_new",
    // Memory: pointer-only type
    "egui_memory_Memory_default",
    // NumberFormatter: not possible to bind to C# due to generics
    "egui_style_number_formatter_NumberFormatter_format",
    "egui_style_number_formatter_NumberFormatter_new",
    // Path: private type
    "epaint_tessellator_Path_add_circle",
    "epaint_tessellator_Path_add_line_loop",
    "epaint_tessellator_Path_add_line_segment",
    "epaint_tessellator_Path_add_open_points",
    "epaint_tessellator_Path_add_point",
    "epaint_tessellator_Path_clear",
    "epaint_tessellator_Path_default",
    "epaint_tessellator_Path_fill",
    "epaint_tessellator_Path_fill_and_stroke",
    "epaint_tessellator_Path_fill_with_uv",
    "epaint_tessellator_Path_reserve",
    "epaint_tessellator_Path_stroke",
    "epaint_tessellator_Path_stroke_closed",
    "epaint_tessellator_Path_stroke_open",
    "epaint_tessellator_path_add_circle_quadrant",
    "epaint_tessellator_path_rounded_rectangle",
    // PaintStats: private type
    "epaint_stats_PaintStats_default",
    "epaint_stats_PaintStats_from_shapes",
    "epaint_stats_PaintStats_with_clipped_primitives",
    // Popup: manually bound
    "egui_containers_popup_PopupCloseBehavior_default",
    "egui_containers_popup_Popup_align",
    "egui_containers_popup_Popup_align_alternatives",
    "egui_containers_popup_Popup_anchor",
    "egui_containers_popup_Popup_at_pointer",
    "egui_containers_popup_Popup_at_pointer_fixed",
    "egui_containers_popup_Popup_at_position",
    "egui_containers_popup_Popup_close_behavior",
    "egui_containers_popup_Popup_ctx",
    "egui_containers_popup_Popup_gap",
    "egui_containers_popup_Popup_id",
    "egui_containers_popup_Popup_info",
    "egui_containers_popup_Popup_interactable",
    "egui_containers_popup_Popup_open",
    "egui_containers_popup_Popup_open_bool",
    "egui_containers_popup_Popup_id",
    "egui_containers_popup_Popup_kind",
    "egui_containers_popup_Popup_sense",
    "egui_containers_popup_Popup_style",
    "egui_containers_popup_Popup_width",
    "egui_containers_popup_Popup_open_memory",
    "egui_containers_popup_Popup_anchor_widget",
    "egui_containers_popup_Popup_accessible_name",
    "egui_containers_popup_Popup_sizing_pass",
    "egui_containers_popup_Popup_new",
    "egui_containers_popup_Popup_menu",
    "egui_containers_popup_Popup_layout",
    "egui_containers_popup_Popup_is_open",
    "egui_containers_popup_Popup_frame",
    "egui_containers_popup_Popup_context_menu",
    "egui_containers_popup_Popup_default_response_id",
    "egui_containers_popup_Popup_from_response",
    "egui_containers_popup_Popup_from_toggle_button_response",
    "egui_containers_popup_PopupAnchor_rect",
    "egui_containers_popup_Popup_get_id",
    "egui_containers_popup_Popup_get_anchor_rect",
    "egui_containers_popup_Popup_get_popup_rect",
    "egui_containers_popup_Popup_get_anchor",
    "egui_containers_popup_Popup_get_best_align",
    "egui_containers_popup_Popup_get_expected_size",
    // Spinner: redundant function (same as default)
    "egui_widgets_spinner_Spinner_new",
    // Tessellator: private type
    "epaint_tessellator_Tessellator_new",
    "epaint_tessellator_Tessellator_set_clip_rect",
    "epaint_tessellator_Tessellator_tessellate_circle",
    "epaint_tessellator_Tessellator_tessellate_clipped_shape",
    "epaint_tessellator_Tessellator_tessellate_cubic_bezier",
    "epaint_tessellator_Tessellator_tessellate_ellipse",
    "epaint_tessellator_Tessellator_tessellate_line",
    "epaint_tessellator_Tessellator_tessellate_line_segment",
    "epaint_tessellator_Tessellator_tessellate_mesh",
    "epaint_tessellator_Tessellator_tessellate_band",
    "epaint_tessellator_Tessellator_tessellate_path",
    "epaint_tessellator_Tessellator_tessellate_quadratic_bezier",
    "epaint_tessellator_Tessellator_tessellate_rect",
    "epaint_tessellator_Tessellator_tessellate_shape",
    "epaint_tessellator_Tessellator_tessellate_shapes",
    "epaint_tessellator_Tessellator_tessellate_text",
    "epaint_shapes_path_shape_PathShape",
    "epaint_tessellator_Tessellator",
    "egui_load_Result_Ok",
    "emath_rect_transform_RectTransform",
    "egui_widget_text_RichText_collect",
    // Prepared: omitted due to safety conflicts (Ui cannot be owned in the current C# API)
    "egui_containers_frame_Frame_begin",
    "egui_containers_frame_Prepared_allocate_space",
    "egui_containers_frame_Prepared_end",
    "egui_containers_frame_Prepared_paint",
    // UiBuilder: redundant function (same as default)
    "egui_ui_builder_UiBuilder_new",
    // Ui
    "egui_ui_Ui_ctx",
    "egui_ui_Ui_drop",
    // PlotUi: mirrors `Ui::ctx` - `PlotUi.Ctx` is a plain C# field set when the wrapper is
    // constructed, no FFI call needed
    "egui_plot_plot_PlotUi_ctx",
    // ViewportInPixels: private type
    "epaint_viewport_ViewportInPixels_from_points",
    // Undoer: not possible to bind to C# due to generics
    "egui_util_undoer_Undoer_add_undo",
    "egui_util_undoer_Undoer_default",
    "egui_util_undoer_Undoer_feed_state",
    "egui_util_undoer_Undoer_has_redo",
    "egui_util_undoer_Undoer_has_undo",
    "egui_util_undoer_Undoer_is_in_flux",
    "egui_util_undoer_Undoer_redo",
    "egui_util_undoer_Undoer_undo",
    "egui_util_undoer_Undoer_with_settings",
    // Window: manually bound
    "egui_containers_window_Window_anchor",
    "egui_containers_window_Window_auto_sized",
    "egui_containers_window_Window_collapsible",
    "egui_containers_window_Window_constrain",
    "egui_containers_window_Window_constrain_to",
    "egui_containers_window_Window_current_pos",
    "egui_containers_window_Window_default_height",
    "egui_containers_window_Window_default_open",
    "egui_containers_window_Window_default_pos",
    "egui_containers_window_Window_default_rect",
    "egui_containers_window_Window_default_size",
    "egui_containers_window_Window_default_width",
    "egui_containers_window_Window_drag_to_scroll",
    "egui_containers_window_Window_enabled",
    "egui_containers_window_Window_fade_in",
    "egui_containers_window_Window_fade_out",
    "egui_containers_window_Window_fixed_pos",
    "egui_containers_window_Window_fixed_rect",
    "egui_containers_window_Window_fixed_size",
    "egui_containers_window_Window_frame",
    "egui_containers_window_Window_hscroll",
    "egui_containers_window_Window_id",
    "egui_containers_window_Window_interactable",
    "egui_containers_window_Window_max_height",
    "egui_containers_window_Window_max_size",
    "egui_containers_window_Window_max_width",
    "egui_containers_window_Window_min_height",
    "egui_containers_window_Window_min_size",
    "egui_containers_window_Window_min_width",
    "egui_containers_window_Window_movable",
    "egui_containers_window_Window_new",
    "egui_containers_window_Window_open",
    "egui_containers_window_Window_order",
    "egui_containers_window_Window_pivot",
    "egui_containers_window_Window_resizable",
    "egui_containers_window_Window_resize",
    "egui_containers_window_Window_scroll",
    "egui_containers_window_Window_scroll_bar_visibility",
    "egui_containers_window_Window_title_bar",
    "egui_containers_window_Window_title_frame",
    "egui_containers_window_Window_vscroll",
    "egui_containers_window_Window_mutate",
    // FramePublisher: not possible to bind to C# due to generics
    "egui_cache_frame_publisher_FramePublisher_as_any_mut",
    "egui_cache_frame_publisher_FramePublisher_default",
    "egui_cache_frame_publisher_FramePublisher_evict_cache",
    "egui_cache_frame_publisher_FramePublisher_get",
    "egui_cache_frame_publisher_FramePublisher_len",
    "egui_cache_frame_publisher_FramePublisher_new",
    "egui_cache_frame_publisher_FramePublisher_set",
    "egui_cache_frame_publisher_FramePublisher_update",
    // FrameCache: not possible to bind to C# due to generics
    "egui_cache_frame_cache_FrameCache_as_any_mut",
    "egui_cache_frame_cache_FrameCache_default",
    "egui_cache_frame_cache_FrameCache_evict_cache",
    "egui_cache_frame_cache_FrameCache_get",
    "egui_cache_frame_cache_FrameCache_len",
    "egui_cache_frame_cache_FrameCache_new",
    "egui_cache_frame_cache_FrameCache_update",
    // StyleModifier: not possible to bind to C# due to callbacks
    "egui_style_StyleModifier_apply",
    "egui_style_StyleModifier_default",
    "egui_style_StyleModifier_new",
    // TextEdit: manually bound
    "egui_widgets_text_edit_builder_TextEdit_background_color",
    "egui_widgets_text_edit_builder_TextEdit_char_limit",
    "egui_widgets_text_edit_builder_TextEdit_clip_text",
    "egui_widgets_text_edit_builder_TextEdit_code_editor",
    "egui_widgets_text_edit_builder_TextEdit_cursor_at_end",
    "egui_widgets_text_edit_builder_TextEdit_desired_rows",
    "egui_widgets_text_edit_builder_TextEdit_desired_width",
    "egui_widgets_text_edit_builder_TextEdit_font",
    "egui_widgets_text_edit_builder_TextEdit_frame",
    "egui_widgets_text_edit_builder_TextEdit_hint_text",
    "egui_widgets_text_edit_builder_TextEdit_hint_text_font",
    "egui_widgets_text_edit_builder_TextEdit_horizontal_align",
    "egui_widgets_text_edit_builder_TextEdit_id",
    "egui_widgets_text_edit_builder_TextEdit_id_salt",
    "egui_widgets_text_edit_builder_TextEdit_id_source",
    "egui_widgets_text_edit_builder_TextEdit_interactive",
    "egui_widgets_text_edit_builder_TextEdit_layouter",
    "egui_widgets_text_edit_builder_TextEdit_lock_focus",
    "egui_widgets_text_edit_builder_TextEdit_margin",
    "egui_widgets_text_edit_builder_TextEdit_min_size",
    "egui_widgets_text_edit_builder_TextEdit_multiline",
    "egui_widgets_text_edit_builder_TextEdit_password",
    "egui_widgets_text_edit_builder_TextEdit_return_key",
    "egui_widgets_text_edit_builder_TextEdit_show",
    "egui_widgets_text_edit_builder_TextEdit_singleline",
    "egui_widgets_text_edit_builder_TextEdit_store_state",
    "egui_widgets_text_edit_builder_TextEdit_text_color",
    "egui_widgets_text_edit_builder_TextEdit_text_color_opt",
    "egui_widgets_text_edit_builder_TextEdit_vertical_align",
    // TextEditState: not bindable to C# due to generics
    "egui_widgets_text_edit_state_TextEditState_set_undoer",
    "egui_widgets_text_edit_state_TextEditState_undoer",
    // Ui: manually bound
    "egui_ui_Ui_allocate_ui",
    "egui_ui_Ui_columns_const",
    "egui_ui_Ui_add_sized",
    "egui_ui_Ui_put",
    "egui_ui_Ui_add_enabled",
    "egui_ui_Ui_add_enabled_ui",
    "egui_ui_Ui_scope_dyn",
    "egui_ui_Ui_scope",
    "egui_ui_Ui_add_visible",
    "egui_ui_Ui_collapsing",
    "egui_ui_Ui_radio_value",
    "egui_ui_Ui_selectable_value",
    "egui_ui_Ui_new",
    "egui_ui_Ui_new_child",
    "egui_ui_Ui_code_editor",
    "egui_ui_Ui_text_edit_multiline",
    "egui_ui_Ui_text_edit_singleline",
    "egui_ui_Ui_fonts",
    "egui_ui_Ui_fonts_mut",
    "egui_ui_Ui_input",
    "egui_ui_Ui_input_mut",
    "egui_ui_Ui_output",
    "egui_ui_Ui_output_mut",
    "egui_ui_Ui_push_id",
    "egui_ui_Ui_memory",
    "egui_ui_Ui_memory_mut",
    "egui_ui_Ui_with_layout",
    "egui_ui_Ui_dnd_drag_source",
    "egui_ui_Ui_dnd_drop_zone",
    "egui_ui_Ui_data",
    "egui_ui_Ui_data_mut",
    "egui_ui_Ui_menu_button",
    "egui_ui_Ui_menu_image_button",
    "egui_ui_Ui_menu_image_text_button",
    // UiStack: impossible to bind to C# due to generics
    "egui_ui_stack_UiStackIterator_next",
    "egui_ui_stack_UiStack_iter",
    "egui_ui_stack_UiStack_tags",
    // UiStackInfo: impossible to bind to C# due to generics
    "egui_ui_stack_UiStackInfo_with_tag_value",
    // UiTags: impossible to bind to C# due to generics
    "egui_ui_stack_UiTags_contains",
    "egui_ui_stack_UiTags_default",
    "egui_ui_stack_UiTags_get_any",
    "egui_ui_stack_UiTags_get_downcast",
    "egui_ui_stack_UiTags_insert",
    // UserData: impossible to bind to C# due to generics
    "egui_data_user_data_UserData_default",
    "egui_data_user_data_UserData_new",
    // Textures: not yet implemented (but function already exposed through Context)
    "epaint_text_fonts_Fonts_texture_atlas",
    "egui_context_Context_tex_manager",
    "epaint_texture_atlas_TextureAtlas_allocate",
    "epaint_texture_atlas_TextureAtlas_fill_ratio",
    "epaint_texture_atlas_TextureAtlas_image",
    "epaint_texture_atlas_TextureAtlas_new",
    "epaint_texture_atlas_TextureAtlas_prepared_discs",
    "epaint_texture_atlas_TextureAtlas_resolution",
    "epaint_texture_atlas_TextureAtlas_take_delta",
    "epaint_texture_handle_TextureHandle_new",
    "epaint_textures_TextureManager_alloc",
    "epaint_textures_TextureManager_allocated",
    "epaint_textures_TextureManager_default",
    "epaint_textures_TextureManager_free",
    "epaint_textures_TextureManager_meta",
    "epaint_textures_TextureManager_num_allocated",
    "epaint_textures_TextureManager_retain",
    "epaint_textures_TextureManager_set",
    "epaint_textures_TextureManager_take_delta",
    "epaint_textures_TextureMeta_bytes_used",
    // Other functions that cannot be bound to C#
    "epaint_stroke_PathStroke_new_uv",
    "epaint_util_hash_with",
    "emath_interpolation_factor",
    "emath_inverse_lerp",
    "emath_lerp",
    "emath_remap",
    "emath_remap_clamp",
    "epaint_text_text_layout_layout",
    "epaint_texture_atlas_TextureAtlas",
    "egui___run_test_ctx",
    "egui___run_test_ui",
    "egui_debug_text_print",
    "egui_widgets_reset_button",
    "egui_widgets_reset_button_with",
    "serde_de_impls_deserialize_NonZeroVisitor",
    "serde_de_impls_deserialize_in_place_TupleInPlaceVisitor",
    "egui_warn_if_debug_build",
    // `FontsImpl` is an internal implementation detail - not meant to be constructed or held
    // onto by consumers - that only happens to be `pub` because it's a public field
    // (`Fonts::fonts`) of `Fonts`, the type users are actually meant to interact with.
    "epaint_text_fonts_FontsImpl_options",
    "epaint_text_fonts_FontsImpl_return_shape_buffer",
    "epaint_text_fonts_FontsImpl_take_shape_buffer",
    // Per-pass bookkeeping that egui exports so its public fields can be named, but that no bound function
    // returns or accepts
    "egui_context_ViewportState_default",
    "egui_hit_test_WidgetHits_default",
    "egui_interaction_InteractionSnapshot_default",
    "egui_interaction_InteractionSnapshot_ui",
    "egui_pass_state_DebugRect_paint",
    "egui_pass_state_PassState_default",
    "egui_pass_state_PerLayerState_default",
    "egui_pass_state_ScrollTarget_new",
    "egui_pass_state_TooltipPassState_clear",
    "egui_pass_state_TooltipPassState_default",
    // Areas: only reachable through `Memory`, which is a pointer-only type
    "egui_memory_Areas_child_layers",
    "egui_memory_Areas_layer_id_at",
    "egui_memory_Areas_visible_layer_ids",
    // ColorImage::pixels_mut: returns a borrowed slice; the C# `ColorImage` owns its pixels
    "epaint_image_ColorImage_pixels_mut",
    // LayoutSection::new: takes a `Range<ByteIndex>`; the public fields are set client-side
    "epaint_text_text_layout_types_LayoutSection_new",
    // HighlightState::new: bound manually as a client-side function
    "egui_highlight_state_HighlightState_new",
    // TableBuilder::cell_margin and edge_margin: bound manually through the serialized builder
    "egui_extras_table_TableBuilder_cell_margin",
    "egui_extras_table_TableBuilder_edge_margin",
];

/// Function names to be ignored during generation.
const IGNORE_FN_NAMES: &[&str] = &[
    "add",
    "add_assign",
    "as_ref",
    "bitand",
    "bitand_assign",
    "bitor",
    "bitor_assign",
    "bits",
    "borrow",
    "clone",
    "cmp",
    "deref",
    "deref_mut",
    "deserialize",
    "div",
    "div_assign",
    "eq",
    "hash",
    "fmt",
    "from",
    "from_bits",
    "from_bits_retain",
    "index",
    "index_mut",
    "into_inner",
    "mul",
    "mul_assign",
    "not",
    "partial_cmp",
    "serialize",
    "sub",
    "sub_assign",
    "value",
];

include!(concat!(env!("OUT_DIR"), "/tracer.rs"));

/// Holds context for use during bindings generation.
pub struct BindingsGenerator {
    /// A mapping from item IDs to their declaring types.
    declaring_tys: HashMap<RdId, RdId>,
    /// Metadata about the crate being generated.
    krate: Crate,
    /// The output path to which data will be written.
    output_path: PathBuf,
    /// A registry of reflected information about `egui` types.
    registry: Registry,
    /// Maps from simple names to C# namespaces.
    namespaces: HashMap<String, String>,
    /// Maps a type name to its ID.
    name_to_id: HashMap<String, RdId>,
    /// A list of public fields on every struct type.
    public_fields: HashSet<(String, String)>,
    /// A set containing all types for which a parameterless constructor was generated.
    parameterless_constructor_types: HashSet<RdId>,
    /// Maps the ID of a getter function to the ID of its paired setter function, for getters
    /// and setters that should be merged into a single C# property.
    getter_setters: HashMap<RdId, RdId>,
}

impl BindingsGenerator {
    /// Creates autogenerated bindings for all `serde` types.
    pub fn generate(path: &std::path::Path) {
        let mut krate =
            serde_json::from_str::<Crate>(include_str!(concat!(env!("OUT_DIR"), "/egui.json")))
                .expect("Failed to parse egui");
        Self::merge_crates(
            &mut krate,
            &serde_json::from_str::<Crate>(include_str!(concat!(env!("OUT_DIR"), "/emath.json")))
                .expect("Failed to parse emath"),
        );
        Self::merge_crates(
            &mut krate,
            &serde_json::from_str::<Crate>(include_str!(concat!(env!("OUT_DIR"), "/epaint.json")))
                .expect("Failed to parse epaint"),
        );
        Self::merge_crates(
            &mut krate,
            &serde_json::from_str::<Crate>(include_str!(concat!(env!("OUT_DIR"), "/ecolor.json")))
                .expect("Failed to parse epaint"),
        );
        Self::merge_crates(
            &mut krate,
            &serde_json::from_str::<Crate>(include_str!(concat!(
                env!("OUT_DIR"),
                "/egui_extras.json"
            )))
            .expect("Failed to parse egui_extras"),
        );
        Self::merge_crates(
            &mut krate,
            &serde_json::from_str::<Crate>(include_str!(concat!(
                env!("OUT_DIR"),
                "/egui_plot.json"
            )))
            .expect("Failed to parse egui_plot"),
        );
        let declaring_tys = Self::declaring_types(&krate);
        let name_to_id = Self::names_to_ids(&krate);
        let public_fields = Self::public_fields(&krate);

        let mut namespaces = Self::find_public_paths(
            &krate,
            &[
                "egui",
                "epaint",
                "emath",
                "ecolor",
                "egui_extras",
                "egui_plot",
            ],
        )
        .into_iter()
        .map(|(name, mut path)| {
            path.pop();
            for segment in &mut path {
                *segment = segment.to_case(Case::Pascal);
            }
            (name, path.join("."))
        })
        .chain(
            NAMESPACE_OVERRIDES
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string())),
        )
        .collect::<HashMap<_, _>>();

        for value in namespaces.values_mut() {
            if let Some((_, new_name)) = NAMESPACE_RENAMES.iter().find(|(key, _)| key == value) {
                *value = new_name.to_string();
            }
        }

        namespaces.insert("Duration".to_string(), "".to_string());
        namespaces.insert("RangeInclusive".to_string(), "Egui".to_string());

        BindingsGenerator {
            declaring_tys,
            krate,
            output_path: path.to_path_buf(),
            registry: Self::trace_serde_types(),
            namespaces,
            name_to_id,
            public_fields,
            parameterless_constructor_types: HashSet::new(),
            getter_setters: HashMap::new(),
        }
        .run()
    }

    /// Executes the bindings generator.
    fn run(mut self) {
        let path_to_clear = self.output_path.join("Egui");
        let _ = std::fs::remove_dir_all(path_to_clear);
        let _ = std::fs::create_dir_all(&self.output_path);

        let comments = self.gather_doc_comments();

        self.gather_getters_setters();
        self.inject_tuple_struct_wrappers();
        self.emit_cs_fn_bindings();
        let enums_with_default = self.enums_with_default();
        self.rename_types();
        self.rename_struct_fields();
        self.remove_excluded_serialized_tys();

        let config = CodeGeneratorConfig::new("Egui".to_string())
            .with_serialization(true)
            .with_c_style_enums(true)
            .with_comments(comments)
            .with_namespaces(self.namespaces.clone())
            .with_enums_with_default(enums_with_default);
        let generator = CodeGenerator::new(&config);

        generator
            .write_source_files(self.output_path, &self.registry)
            .expect("Failed to write source files");
    }

    /// Gets the C# names of serialized enums with a bound parameterless constructor.
    /// Must run after [`Self::emit_cs_fn_bindings`] and before [`Self::rename_types`].
    fn enums_with_default(&self) -> Vec<String> {
        self.registry
            .iter()
            .filter(|(_, format)| matches!(format, ContainerFormat::Enum(_)))
            .filter(|(name, _)| {
                self.get_type_id(name)
                    .is_some_and(|id| self.parameterless_constructor_types.contains(&id))
            })
            .map(|(name, _)| Self::new_name(name).unwrap_or(name.as_str()).to_string())
            .collect()
    }

    /// Renames types in the [`TYPE_RENAMES`] list.
    fn rename_types(&mut self) {
        for (name, mut value) in std::mem::take(&mut self.registry) {
            let new_name = Self::new_name(&name)
                .map(ToString::to_string)
                .unwrap_or(name);

            match &mut value {
                ContainerFormat::Struct(nameds) => {
                    for format in nameds {
                        Self::rename_format(&mut format.value);
                    }
                }
                ContainerFormat::Enum(variants) => {
                    for (_, format) in variants {
                        match &mut format.value {
                            VariantFormat::NewType(format) => Self::rename_format(&mut *format),
                            VariantFormat::Tuple(formats) => {
                                for format in formats {
                                    Self::rename_format(format);
                                }
                            }
                            VariantFormat::Struct(nameds) => {
                                for format in nameds {
                                    Self::rename_format(&mut format.value);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }

            self.registry.insert(new_name, value);
        }
    }

    /// Renames the type inside a [`Format`] according to [`TYPE_RENAMES`] if necessary.
    fn rename_format(x: &mut Format) {
        match x {
            Format::TypeName(_) => {
                if let Format::TypeName(name) = x {
                    if let Some(new) = Self::new_name(&name) {
                        *name = new.to_string();
                    }
                }
            }
            Format::Option(format)
            | Format::TupleArray {
                content: format, ..
            }
            | Format::Seq(format) => Self::rename_format(&mut *format),
            Format::Map { key, value } => {
                Self::rename_format(&mut *key);
                Self::rename_format(&mut *value);
            }
            Format::Tuple(formats) => {
                for format in formats {
                    Self::rename_format(&mut *format);
                }
            }
            _ => {}
        }
    }

    /// Removes types from the registry that should be excluded from the output.
    fn remove_excluded_serialized_tys(&mut self) {
        for ty in BINDING_EXCLUDE_TYPE_DEFINITIONS {
            let _ = self.registry.remove(*ty);
        }
    }

    /// Synthesizes registry entries for tuple structs that `serde_reflection` never sees.
    ///
    /// A type like `ByteIndex(pub usize)` uses `#[serde(transparent)]` so that it round-trips
    /// as a bare `usize` in every *other* format (bincode, JSON, ...) that already depends on
    /// it. But that also makes it indistinguishable, to the tracer, from a plain `usize`: it
    /// never gets its own entry in the registry, so no bound function can use it by name and
    /// the C# generator never emits a dedicated type for it.
    ///
    /// For any tuple struct (`struct Foo(T)` / `struct Foo(T, U, ...)`) not already in the
    /// registry, this reads its field types directly from rustdoc and inserts a synthetic
    /// `NewTypeStruct`/`TupleStruct` entry, as long as every field is a primitive or another
    /// already-registered type. This produces exactly the code the generator already emits for
    /// a non-transparent tuple struct like `IdSalt` (a struct with one `_value` field, or
    /// `Item1`/`Item2`/... for several) - and it's wire-compatible, since serializing a
    /// newtype/tuple struct writes no extra framing beyond its fields either way.
    fn inject_tuple_struct_wrappers(&mut self) {
        let mut additions = Vec::new();

        for (name, id) in &self.name_to_id {
            if self.registry.contains_key(name) {
                continue;
            }

            let ItemEnum::Struct(s) = &self.krate.index[id].inner else {
                continue;
            };
            let StructKind::Tuple(field_ids) = &s.kind else {
                continue;
            };
            if field_ids.is_empty() {
                continue;
            }

            let Some(formats) = field_ids
                .iter()
                .map(|field_id| {
                    let field_id = field_id.as_ref()?;
                    let ItemEnum::StructField(ty) = &self.krate.index[field_id].inner else {
                        return None;
                    };
                    self.simple_format_of(ty)
                })
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };

            let container = if let [format] = formats.as_slice() {
                ContainerFormat::NewTypeStruct(Box::new(format.clone()))
            } else {
                ContainerFormat::TupleStruct(formats)
            };

            additions.push((name.clone(), container));
        }

        for (name, container) in additions {
            self.registry.insert(name, container);
        }
    }

    /// Gets the `serde_reflection` wire [`Format`] of a rustdoc [`Type`], without tracing an
    /// actual value - only primitives and types already present in the registry are supported,
    /// since those are the only ones whose format can be known without doing so.
    fn simple_format_of(&self, ty: &Type) -> Option<Format> {
        Some(match ty {
            Type::Primitive(x) => match x.as_str() {
                "bool" => Format::Bool,
                "char" => Format::Char,
                "str" => Format::Str,
                "u8" => Format::U8,
                "u16" => Format::U16,
                "u32" => Format::U32,
                "u64" | "usize" => Format::U64,
                "u128" => Format::U128,
                "i8" => Format::I8,
                "i16" => Format::I16,
                "i32" => Format::I32,
                "i64" | "isize" => Format::I64,
                "i128" => Format::I128,
                "f32" => Format::F32,
                "f64" => Format::F64,
                _ => return None,
            },
            Type::ResolvedPath(path) => {
                let name = path.path.split("::").last()?;
                if name == "String" {
                    Format::Str
                } else if self.registry.contains_key(name) {
                    Format::TypeName(name.to_string())
                } else {
                    return None;
                }
            }
            _ => return None,
        })
    }

    /// Gets the C# and Rust representations of a type, or returns [`None`] if the type
    /// could not be resolved.
    fn bound_ty(&self, self_ty: Option<&str>, ty: &Type) -> Option<BoundType> {
        Some(match ty {
            Type::BorrowedRef {
                is_mutable, type_, ..
            } => {
                let inner_name = match &**type_ {
                    Type::Generic(x) if x == "Self" => self_ty,
                    Type::ResolvedPath(path) => path.path.split("::").last(),
                    _ => None,
                };

                if let Some(name) = inner_name
                    && (HANDLE_TYPES.contains(&name) || POINTER_TYPES.contains(&name))
                {
                    BoundType {
                        kind: BoundTypeKind::Pointer {
                            mutable: *is_mutable,
                            owned: false,
                        },
                        name: BoundTypeName::cs_rs(name, handle_storage_ty_name(name)),
                    }
                } else {
                    BoundType {
                        kind: BoundTypeKind::Reference {
                            mutable: *is_mutable,
                        },
                        name: self.bound_ty_name(self_ty, type_)?,
                    }
                }
            }
            _ => {
                if let Some(bound) = Self::owned_handle_bound_ty(self_ty, ty) {
                    bound
                } else {
                    BoundType {
                        kind: BoundTypeKind::Value,
                        name: self.bound_ty_name(self_ty, ty)?,
                    }
                }
            }
        })
    }

    /// Recognizes a bare-value occurrence of a [`HANDLE_TYPES`] type: an owned `Arc<T>` (e.g.
    /// `Arc<Galley>` taken by value) or a plain `T`/`Self` return. Both are reported as
    /// [`BoundTypeKind::Pointer`], since an owned `Arc<T>` still crosses as a pointer that C#
    /// keeps ownership of, and a bare `T`/`Self` has no valid representation and must be rejected
    /// the same way a pointer return is.
    fn owned_handle_bound_ty(self_ty: Option<&str>, ty: &Type) -> Option<BoundType> {
        let name = match ty {
            Type::ResolvedPath(path) if path.path == "Arc" => {
                let Some(GenericArgs::AngleBracketed { args, .. }) = path.args.as_deref() else {
                    return None;
                };
                let [GenericArg::Type(Type::ResolvedPath(inner))] = args.as_slice() else {
                    return None;
                };
                inner.path.split("::").last()?
            }
            Type::ResolvedPath(path) => path.path.split("::").last()?,
            Type::Generic(x) if x == "Self" => self_ty?,
            _ => return None,
        };
        if !HANDLE_TYPES.contains(&name) {
            return None;
        }

        Some(BoundType {
            kind: BoundTypeKind::Pointer {
                mutable: false,
                owned: true,
            },
            name: BoundTypeName::cs_rs(name, handle_storage_ty_name(name)),
        })
    }

    /// Gets the C# and Rust names for a by-value type, or returns [`None`] if the type
    /// could not be resolved.
    fn bound_ty_name(&self, self_ty: Option<&str>, ty: &Type) -> Option<BoundTypeName> {
        // A bare (non-`Arc`-wrapped) `HANDLE_TYPES` type, even nested in a `Vec`/`Option`/tuple, has no by-value binding.
        let is_bare_handle_ty = match ty {
            Type::ResolvedPath(path) => {
                HANDLE_TYPES.contains(&path.path.split("::").last().unwrap_or(&path.path))
            }
            Type::Generic(x) if x == "Self" => {
                self_ty.is_some_and(|name| HANDLE_TYPES.contains(&name))
            }
            _ => false,
        };
        if is_bare_handle_ty {
            return None;
        }

        Some(match ty {
            Type::ResolvedPath(path) => match path.path.as_str() {
                "Arc" | "Option" | "Vec" => {
                    let builtin_fn = match path.path.as_str() {
                        "Arc" => |x| x,
                        "Option" => |x| format!("{x}?"),
                        "Vec" => |x| format!("ImmutableArray<{x}>"),
                        _ => unreachable!(),
                    };

                    let Some(GenericArgs::AngleBracketed { args, .. }) = path.args.as_deref()
                    else {
                        return None;
                    };
                    if args.len() == 1 {
                        let GenericArg::Type(arg) = &args[0] else {
                            return None;
                        };
                        let inner = self.bound_ty_name(self_ty, arg)?;
                        BoundTypeName::cs_rs(
                            builtin_fn(inner.cs_name),
                            format!("{}<{}>", path.path, inner.rs_name),
                        )
                    } else {
                        return None;
                    }
                }
                "String" | "str" => BoundTypeName::cs_rs("string", "String"),
                "RangeInclusive" => {
                    let Some(GenericArgs::AngleBracketed { args, .. }) = path.args.as_deref()
                    else {
                        return None;
                    };
                    if args.len() == 1 {
                        let GenericArg::Type(arg) = &args[0] else {
                            return None;
                        };
                        let inner = self.bound_ty_name(self_ty, arg)?;
                        if inner.rs_name == "f64" && self.registry.contains_key("RangeInclusive") {
                            let cs_name = Self::new_name("RangeInclusive")
                                .map(ToString::to_string)
                                .unwrap_or_else(|| "RangeInclusive".to_string());
                            BoundTypeName::cs_rs(
                                cs_name,
                                format!("RangeInclusive<{}>", inner.rs_name),
                            )
                        } else {
                            return None;
                        }
                    } else {
                        return None;
                    }
                }
                _ => {
                    let name = path.path.split("::").last().expect("Type was empty");
                    if self.registry.contains_key(name) {
                        if let Some(new_name) = Self::new_name(name) {
                            BoundTypeName::cs_rs(new_name.to_string(), name)
                        } else {
                            BoundTypeName::cs_rs(name, name)
                        }
                    } else {
                        return None;
                    }
                }
            },
            Type::Generic(x) if x == "Self" => {
                if self.registry.contains_key(self_ty?) {
                    if let Some(new_name) = Self::new_name(self_ty?) {
                        BoundTypeName::cs_rs(new_name.to_string(), self_ty?)
                    } else {
                        BoundTypeName::cs_rs(self_ty?, self_ty?)
                    }
                } else {
                    return None;
                }
            }
            Type::Generic(x) if x == "IdSource" => BoundTypeName::cs_rs("Id", "Id"),
            Type::ImplTrait(x) => {
                if x.len() == 1
                    && let Some(GenericBound::TraitBound {
                        trait_:
                            RdPath {
                                path,
                                args: trait_generics,
                                ..
                            },
                        ..
                    }) = x.first()
                {
                    if path.contains("ToString") || path.contains("Display") {
                        BoundTypeName::cs_rs("string", "String")
                    } else if path == "Into"
                        && let Some(GenericArgs::AngleBracketed { args, .. }) =
                            trait_generics.as_deref()
                        && args.len() == 1
                        && let GenericArg::Type(inner_ty) = &args[0]
                    {
                        if let Type::ResolvedPath(RdPath { path, args, .. }) = inner_ty
                            && path == "Cow"
                            && format!("{args:?}").contains("Primitive(\"str\")")
                        {
                            BoundTypeName::cs_rs("string", "String")
                        } else if format!("{inner_ty:?}").contains("StyleModifier") {
                            BoundTypeName::cs_rs("Style", "Style")
                        } else {
                            self.bound_ty_name(self_ty, inner_ty)?
                        }
                    } else if path.contains("AsIdSalt") {
                        BoundTypeName::cs_rs("IdSalt", "IdSalt")
                    } else if path.contains("Hash") || path.contains("IdSource") {
                        BoundTypeName::cs_rs("Id", "Id")
                    } else if path.contains("IntoAtoms") {
                        BoundTypeName::cs_rs("Atoms", "Atoms")
                    } else if path.contains("IntoTag") {
                        // `font_types::Tag` implements `IntoTag` itself (the identity case), so
                        // the generated wrapper can take a `Tag` directly and pass it straight
                        // through. `Tag` lives in an external crate that egui only re-exports
                        // (`epaint::text::Tag`), so it never gets its own registry entry the way
                        // a local type would - hand-written in `Egui/Tag.cs` instead, with
                        // implicit conversions from the C# types that also implement `IntoTag`.
                        BoundTypeName::cs_rs("Tag", "Tag")
                    } else {
                        return None;
                    }
                } else {
                    return None;
                }
            }
            Type::Primitive(x) => BoundTypeName::cs_rs(
                Self::cs_primitive_name(&x)?,
                Self::rs_primitive_sized_name(&x),
            ),
            Type::Tuple(items) => {
                let inner_tys = items
                    .iter()
                    .map(|x| self.bound_ty_name(self_ty, x))
                    .collect::<Option<Vec<_>>>()?;

                BoundTypeName::cs_rs(
                    format!(
                        "ValueTuple<{}>",
                        inner_tys
                            .iter()
                            .map(|x| x.cs_name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    format!(
                        "({})",
                        inner_tys
                            .iter()
                            .map(|x| x.rs_name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                )
            }
            Type::Slice(type_) => {
                let inner_ty = self.bound_ty_name(self_ty, type_)?;
                BoundTypeName::cs_rs(
                    format!("ImmutableArray<{}>", inner_ty.cs_name),
                    format!("Vec<{}>", inner_ty.rs_name),
                )
            }
            Type::Array { type_, len } => {
                let inner_ty = self.bound_ty_name(self_ty, type_)?;
                BoundTypeName::cs_rs(
                    format!("Array{len}<{}>", inner_ty.cs_name),
                    format!("[{}; {len}]", inner_ty.rs_name),
                )
            }
            Type::DynTrait(_)
            | Type::Generic(_)
            | Type::Pat { .. }
            | Type::Infer
            | Type::RawPointer { .. }
            | Type::QualifiedPath { .. }
            | Type::BorrowedRef { .. }
            | Type::FunctionPointer(_) => return None,
        })
    }

    /// Determines whether the type with the given name has a particular field.
    fn ty_has_field(&self, ty_name: &str, field: &str) -> bool {
        if let Some(ContainerFormat::Struct(fields)) = self.registry.get(ty_name) {
            if fields.iter().find(|x| x.name == field).is_some() {
                return !Self::field_is_private(
                    &self.name_to_id,
                    &self.public_fields,
                    ty_name,
                    field,
                );
            }
        }

        false
    }

    /// Emits a C# file containing bindings for `egui` functions.
    fn emit_cs_fn_bindings(&mut self) {
        let mut result = String::new();

        result += "#pragma warning disable\n";
        result += "using System.Collections.Immutable;\n";
        result += "using System.ComponentModel;\n";
        result += "using System.Runtime.CompilerServices;\n";
        result += "using System.Text;\n";

        for (old, new) in TYPE_RENAMES {
            result += &format!("using {old} = {}.{new};\n", self.namespaces[*old]);
        }

        let mut bound_ids = Vec::new();
        let binding_exclude_fns = BINDING_EXCLUDE_FNS.into_iter().collect::<HashSet<_>>();
        let setter_ids = self
            .getter_setters
            .values()
            .cloned()
            .collect::<HashSet<_>>();

        for id in self.gather_fns() {
            if binding_exclude_fns.contains(&&*self.fn_enum_variant_name(id)) {
                continue;
            }

            // Setters that have been paired with a getter are emitted as part of that
            // getter's property (see `emit_cs_fn_def`), not as standalone functions.
            if setter_ids.contains(&id) {
                continue;
            }

            let result = self.emit_cs_fn_binding(
                &mut std::fmt::Formatter::new(&mut result, Default::default()),
                id,
            );

            if result.is_ok() {
                bound_ids.push(id);

                if let Some(&setter_id) = self.getter_setters.get(&id) {
                    bound_ids.push(setter_id);
                }
            }
        }

        for ty in self.registry.keys() {
            if let Some(id) = self.get_type_id(ty) {
                if !self.parameterless_constructor_types.contains(&id) {
                    self.emit_cs_deleted_constructor(
                        &mut std::fmt::Formatter::new(&mut result, Default::default()),
                        id,
                    );
                }
            }
        }

        self.emit_fn_enum(&bound_ids);

        std::fs::write(self.output_path.join("EguiFn.g.cs"), result)
            .expect("Failed to write C# function bindings");
    }

    fn emit_cs_deleted_constructor(&self, f: &mut std::fmt::Formatter, id: RdId) {
        let impl_ty = &self.krate.index[&id];
        if let Some(ty_name) = impl_ty.name.clone() {
            if !BINDING_EXCLUDE_TYPE_DEFINITIONS.contains(&ty_name.as_str())
                && !HANDLE_TYPES.contains(&ty_name.as_str())
                && !POINTER_TYPES.contains(&ty_name.as_str())
                && !self.is_primitive_enum(id)
            {
                let namespace = self
                    .namespaces
                    .get(&ty_name)
                    .cloned()
                    .unwrap_or_else(|| "Egui".to_string());
                let display_name = Self::new_name(&ty_name).unwrap_or(&ty_name);
                writeln!(f, "namespace {namespace} {{ public partial record struct {display_name} {{\n    [EditorBrowsable(EditorBrowsableState.Never)]\n    [Obsolete(\"'{display_name}' does not contain a constructor that takes 0 arguments\", error: true)]\n    public {display_name}() {{ throw new InvalidOperationException(); }} \n}} }}")
                    .expect("Failed to format deleted constructor");
            }
        }
    }

    /// Writes a single C# method definition (with appropriate type qualifiers) to `f`.
    fn emit_cs_fn_binding(&mut self, f: &mut std::fmt::Formatter, id: RdId) -> std::fmt::Result {
        if let Some(impl_ty) = self
            .declaring_type(id)
            .and_then(|x| self.krate.index.get(&x))
        {
            if matches!(impl_ty.inner, ItemEnum::Struct(_))
                || matches!(impl_ty.inner, ItemEnum::Enum(_))
            {
                if let Some(ty_name) = impl_ty.name.clone() {
                    let namespace = self
                        .namespaces
                        .get(&ty_name)
                        .cloned()
                        .unwrap_or_else(|| "Egui".to_string());

                    let display_name = Self::new_name(&ty_name).unwrap_or(&ty_name);

                    if HANDLE_TYPES.contains(&ty_name.as_str()) {
                        let mut fn_def = String::new();
                        self.emit_cs_fn(
                            &mut std::fmt::Formatter::new(&mut fn_def, Default::default()),
                            Some(&ty_name),
                            id,
                            DeclaringType::Handle,
                        )?;

                        writeln!(
                            f,
                            "namespace {namespace} {{ public sealed partial class {display_name} {{\n{fn_def}\n}} }}"
                        )?;
                    } else if POINTER_TYPES.contains(&ty_name.as_str()) {
                        let mut fn_def = String::new();
                        self.emit_cs_fn(
                            &mut std::fmt::Formatter::new(&mut fn_def, Default::default()),
                            Some(&ty_name),
                            id,
                            DeclaringType::Pointer,
                        )?;

                        writeln!(
                            f,
                            "namespace {namespace} {{ public ref partial struct {display_name} {{\n{fn_def}\n}} }}"
                        )?;
                    } else {
                        let mut fn_def = String::new();
                        let primitive_enum = self.is_primitive_enum(impl_ty.id);
                        let decl_ty = if primitive_enum {
                            DeclaringType::PrimitiveEnum
                        } else {
                            DeclaringType::Struct
                        };
                        self.emit_cs_fn(
                            &mut std::fmt::Formatter::new(&mut fn_def, Default::default()),
                            Some(&ty_name),
                            id,
                            decl_ty,
                        )?;

                        if primitive_enum {
                            writeln!(
                                f,
                                "namespace {namespace} {{ public static partial class {display_name}Extensions {{\n{fn_def}\n}} }}"
                            )?;
                        } else {
                            let struct_kw = if REF_STRUCT_TYPES.contains(&ty_name.as_str()) {
                                "struct"
                            } else {
                                "record struct"
                            };

                            if Self::is_ui_fn(&self.krate.index[&id]) {
                                writeln!(
                                    f,
                                    "namespace {namespace} {{ public partial {struct_kw} {display_name} : IWidget {{\n{fn_def}\n}} }}"
                                )?;
                            } else {
                                writeln!(
                                    f,
                                    "namespace {namespace} {{ public partial {struct_kw} {display_name} {{\n{fn_def}\n}} }}"
                                )?;
                            }
                        }
                    }

                    return Ok(());
                }
            }
        } else {
            let name = self.krate.index[&id].name.as_deref().unwrap_or_default();
            let namespace = self
                .namespaces
                .get(name)
                .cloned()
                .unwrap_or_else(|| "Egui".to_string());

            let short_namespace = namespace.rsplit_once(".").unwrap_or(("", &namespace)).1;

            let mut fn_def = String::new();

            self.emit_cs_fn(
                &mut std::fmt::Formatter::new(&mut fn_def, Default::default()),
                None,
                id,
                DeclaringType::None,
            )?;

            writeln!(
                f,
                "namespace {namespace} {{ public static partial class {short_namespace}Helpers {{\n{fn_def}\n}} }}"
            )?;
            return Ok(());
        }

        Err(std::fmt::Error)
    }

    /// Writes a single C# method definition to `f`.
    fn emit_cs_fn(
        &mut self,
        f: &mut std::fmt::Formatter,
        ty_name: Option<&str>,
        id: RdId,
        decl_ty: DeclaringType,
    ) -> std::fmt::Result {
        let item = &self.krate.index[&id];
        let ItemEnum::Function(func) = &item.inner else {
            panic!("Expected id to refer to a function")
        };

        let has_this = func
            .sig
            .inputs
            .first()
            .map(|(name, _)| name == "self")
            .unwrap_or_default();
        let returns_this = func
            .sig
            .output
            .as_ref()
            .map(|x| {
                x == &Type::Generic("Self".to_string())
                    || (if let Type::ResolvedPath(p) = x {
                        Some(p.path.as_str()) == ty_name
                    } else {
                        false
                    })
            })
            .unwrap_or_default();
        let original_name = item.name.as_deref().expect("Failed to get function name");
        let cs_name = if ty_name
            .map(|x| self.ty_has_field(x, original_name))
            .unwrap_or_default()
        {
            format!("with_{original_name}").to_case(Case::Pascal)
        } else {
            let new_name = original_name.to_case(Case::Pascal);
            if new_name == "New" || new_name == "Default" {
                new_name
            } else if ty_name == Some(new_name.as_str()) {
                format!("Get{new_name}")
            } else if let Some(ContainerFormat::Enum(variants)) =
                self.registry.get(ty_name.unwrap_or_default())
                && variants.values().find(|x| x.name == new_name).is_some()
            {
                format!("From{new_name}")
            } else {
                new_name
            }
        };

        let constructor = !has_this && returns_this && (cs_name == "New" || cs_name == "Default");

        if let Some(comment) = self.get_doc_comment(id) {
            writeln!(f, "/// {}", comment.replace("\n", "\n/// "))?;
        } else if constructor {
            writeln!(f, "/// <summary>")?;
            if cs_name == "Default" {
                writeln!(f, "/// Returns the \"default value\" for a type.")?;
                writeln!(
                    f,
                    "/// Default values are often some kind of initial value, identity value, or anything else that may make sense as a default."
                )?;
            } else {
                writeln!(f, "/// Constructs a new instance of this type.")?;
            }
            writeln!(f, "/// </summary>")?;
        }

        if constructor {
            if decl_ty != DeclaringType::Struct {
                return Err(std::fmt::Error);
            }

            let ty_name_inner = ty_name.expect("Expected type to be provided");
            write!(
                f,
                "public {}",
                Self::new_name(ty_name_inner).unwrap_or(ty_name_inner)
            )?;
            self.emit_cs_fn_def(f, ty_name, id, FnType::Constructor, &func, returns_this)?;

            if func.sig.inputs.is_empty() {
                self.parameterless_constructor_types.insert(
                    self.declaring_type(id)
                        .expect("Function did not have declaring type"),
                );
            }
        } else {
            let return_name = if let Some(bound_ty) = func
                .sig
                .output
                .as_ref()
                .and_then(|x| self.bound_ty(ty_name, x))
            {
                if matches!(bound_ty.kind, BoundTypeKind::Pointer { .. }) {
                    return Err(std::fmt::Error);
                } else {
                    bound_ty.name.cs_name
                }
            } else {
                "void".to_string()
            };

            let (qualifiers, fn_type) = match (has_this, decl_ty) {
                (false, DeclaringType::Handle)
                | (false, DeclaringType::Struct)
                | (false, DeclaringType::Pointer) => ("static", FnType::Static),
                (true, DeclaringType::Struct) | (true, DeclaringType::Pointer) => {
                    ("", FnType::Instance)
                }
                (true, DeclaringType::Handle) => ("", FnType::Instance),
                (false, DeclaringType::PrimitiveEnum) => ("static", FnType::Static),
                (true, DeclaringType::PrimitiveEnum) => ("static", FnType::Extension),
                (_, DeclaringType::None) => ("static", FnType::Static),
            };

            if !self.is_property(id, fn_type, returns_this, func) {
                if let Some(name) = ty_name
                    && HANDLE_TYPES.contains(&name)
                    && !IMMUTABLE_HANDLE_TYPES.contains(&name)
                {
                    writeln!(
                        f,
                        "[MethodImpl(MethodImplOptions.AggressiveInlining | MethodImplOptions.Synchronized)]"
                    )?;
                } else {
                    writeln!(f, "[MethodImpl(MethodImplOptions.AggressiveInlining)]")?;
                }
            }

            if Self::is_ui_fn(item) {
                write!(f, "Response IWidget.Ui")?;
            } else {
                write!(f, "public {qualifiers} {return_name} {cs_name}")?;
            }

            self.emit_cs_fn_def(f, ty_name, id, fn_type, func, returns_this)?;
        }

        Ok(())
    }

    /// Whether this is the [`Ui`] interface function.
    fn is_ui_fn(item: &Item) -> bool {
        if item.name.as_deref() == Some("ui")
            && let ItemEnum::Function(func) = &item.inner
        {
            func.sig.inputs.len() == 2
                && func
                    .sig
                    .output
                    .as_ref()
                    .map(|x| format!("{x:?}").contains("Response"))
                    .unwrap_or_default()
        } else {
            false
        }
    }

    /// Whether the given type should be treated as a property.
    fn is_property(&self, id: RdId, fn_ty: FnType, returns_this: bool, func: &Function) -> bool {
        let original_name = &self.krate.index[&id]
            .name
            .as_deref()
            .expect("Failed to get function name");
        let sig = &func.sig;

        (match fn_ty {
            FnType::Instance => sig.inputs.len() == 1 && sig.output.is_some() && !returns_this,
            FnType::Static => sig.inputs.is_empty() && sig.output.is_some(),
            _ => false,
        }) && !original_name.contains("take")
    }

    /// Emits the body of a C# function (excluding the name and return type).
    fn emit_cs_fn_def(
        &self,
        f: &mut std::fmt::Formatter,
        ty_name: Option<&str>,
        id: RdId,
        fn_ty: FnType,
        func: &Function,
        returns_this: bool,
    ) -> std::fmt::Result {
        let sig = &func.sig;
        let property = self.is_property(id, fn_ty, returns_this, func);

        if sig
            .output
            .as_ref()
            .and_then(|x| {
                Some(!matches!(
                    self.bound_ty(ty_name, x)?.kind,
                    BoundTypeKind::Value | BoundTypeKind::Reference { mutable: false }
                ))
            })
            .unwrap_or_default()
        {
            return Err(std::fmt::Error);
        }

        let synchronized = ty_name
            .map(|name| HANDLE_TYPES.contains(&name) && !IMMUTABLE_HANDLE_TYPES.contains(&name))
            .unwrap_or_default();

        if property {
            if synchronized {
                writeln!(
                    f,
                    "{{ [MethodImpl(MethodImplOptions.Synchronized)]\n get {{"
                )?;
            } else {
                writeln!(f, "{{ get {{")?;
            }
        } else {
            writeln!(
                f,
                "({}) {{",
                self.cs_binding_signature(ty_name, fn_ty, func)
                    .ok_or(std::fmt::Error)?
            )?;
        }

        self.emit_cs_fn_body(f, ty_name, id, fn_ty, func)?;

        if property {
            writeln!(f, "}}")?;

            if let Some(&setter_id) = self.getter_setters.get(&id) {
                let ItemEnum::Function(setter_func) = &self.krate.index[&setter_id].inner else {
                    panic!("Expected id to refer to a function")
                };

                // Use the C# convention of naming the setter's incoming value `value`,
                // regardless of what the parameter is called on the Rust side.
                let mut setter_func = setter_func.clone();
                if let Some((name, _)) = setter_func.sig.inputs.get_mut(1) {
                    *name = "value".to_string();
                }

                if synchronized {
                    writeln!(f, "[MethodImpl(MethodImplOptions.Synchronized)]\n set {{")?;
                } else {
                    writeln!(f, "set {{")?;
                }

                self.emit_cs_fn_body(f, ty_name, setter_id, FnType::Instance, &setter_func)?;

                writeln!(f, "}}")?;
            }
        }

        writeln!(f, "}}")?;
        Ok(())
    }

    /// Emits the call to the native `egui` function that backs a C# function or property
    /// accessor, including argument marshalling and the return statement (if any).
    fn emit_cs_fn_body(
        &self,
        f: &mut std::fmt::Formatter,
        ty_name: Option<&str>,
        id: RdId,
        fn_ty: FnType,
        func: &Function,
    ) -> std::fmt::Result {
        let sig = &func.sig;

        let pointer_checks = self.cs_binding_ptr_checks(ty_name, fn_ty, func);
        writeln!(f, "    {pointer_checks}")?;

        let binding_generics = self
            .cs_binding_generics(ty_name, func)
            .ok_or(std::fmt::Error)?;
        if fn_ty == FnType::Constructor {
            write!(f, "    this = ")?;
        } else {
            write!(f, "{}", self.cs_binding_result_decls(ty_name, func))?;
        }

        if binding_generics.is_empty() {
            writeln!(f, "EguiMarshal.Call(")?;
        } else {
            writeln!(f, "EguiMarshal.Call<{}>(", binding_generics)?;
        }

        let enum_name = format!("EguiFn.{}", self.fn_enum_variant_name(id));

        write!(
            f,
            "{}",
            [enum_name]
                .into_iter()
                .chain(
                    self.cs_binding_arguments(ty_name, fn_ty, func)
                        .ok_or(std::fmt::Error)?
                )
                .collect::<Vec<_>>()
                .join(", ")
        )?;
        writeln!(f, ");")?;

        writeln!(
            f,
            "{}",
            self.cs_binding_result_assignments(ty_name, fn_ty, func)
        )?;

        if sig.output.is_some() && fn_ty != FnType::Constructor {
            writeln!(f, "    return result;")?;
        }

        Ok(())
    }

    /// Populates [`Self::getter_setters`] with the getter/setter pairs that should be merged
    /// into C# properties, excluding any pair where one half is individually excluded from
    /// binding (which would otherwise cause that half to silently disappear).
    fn gather_getters_setters(&mut self) {
        let binding_exclude_fns = BINDING_EXCLUDE_FNS.into_iter().collect::<HashSet<_>>();
        self.getter_setters = self
            .gather_setter_pairs(&self.gather_fns())
            .into_iter()
            .filter(|&(getter_id, setter_id)| {
                !binding_exclude_fns.contains(&&*self.fn_enum_variant_name(getter_id))
                    && !binding_exclude_fns.contains(&&*self.fn_enum_variant_name(setter_id))
            })
            .collect();
    }

    /// Finds instance getter functions of the form `fn xxx(&self) -> T` or `-> &T`, keyed by
    /// their declaring type and name, so they can be paired with a matching setter in
    /// [`Self::gather_setter_pairs`]. Reuses [`Self::is_property`] - the same check that
    /// decides which getters are exposed as C# properties in the first place - so only
    /// getters that would already be bound as properties are considered as merge candidates.
    fn gather_getters(&self, ids: &[RdId]) -> HashMap<(RdId, String), RdId> {
        let mut getters = HashMap::new();

        for &id in ids {
            let ItemEnum::Function(func) = &self.krate.index[&id].inner else {
                continue;
            };
            let Some(decl_ty) = self.declaring_type(id) else {
                continue;
            };
            let has_this = func
                .sig
                .inputs
                .first()
                .map(|(name, _)| name == "self")
                .unwrap_or_default();

            // A getter on a primitive enum is bound as a static extension method rather than
            // an instance property, so it can never be paired with a setter accessor.
            if !has_this || self.is_primitive_enum(decl_ty) {
                continue;
            }

            let ty_name = self.krate.index[&decl_ty].name.as_deref();
            let returns_this = func
                .sig
                .output
                .as_ref()
                .map(|x| {
                    x == &Type::Generic("Self".to_string())
                        || (if let Type::ResolvedPath(p) = x {
                            Some(p.path.as_str()) == ty_name
                        } else {
                            false
                        })
                })
                .unwrap_or_default();

            if !self.is_property(id, FnType::Instance, returns_this, func) {
                continue;
            }

            // A property can only be given a getter that returns a value outright (`T`) or an
            // immutable reference to one (`&T`) - anything else (e.g. `&mut T`) can't be
            // expressed as a plain C# property type.
            let Some(output_bound) = func
                .sig
                .output
                .as_ref()
                .and_then(|x| self.bound_ty(ty_name, x))
            else {
                continue;
            };
            if !matches!(
                output_bound.kind,
                BoundTypeKind::Value | BoundTypeKind::Reference { mutable: false }
            ) {
                continue;
            }

            let name = self.krate.index[&id]
                .name
                .as_deref()
                .expect("Failed to get function name");
            getters.insert((decl_ty, name.to_string()), id);
        }

        getters
    }

    /// Finds setter functions of the form `fn set_xxx(&mut self, value: T)` that have a
    /// corresponding getter `fn xxx(&self) -> &T` on the same type, so the two can be merged
    /// into a single C# property with both a `get` and a `set` accessor. Functions in `ids`
    /// that don't fit this shape (including setters without a matching getter) are left
    /// untouched, and continue to be bound as ordinary methods.
    ///
    /// Returns a map from each getter's ID to its paired setter's ID.
    fn gather_setter_pairs(&self, ids: &[RdId]) -> HashMap<RdId, RdId> {
        let getters = self.gather_getters(ids);
        let mut result = HashMap::new();

        for &id in ids {
            let ItemEnum::Function(func) = &self.krate.index[&id].inner else {
                continue;
            };
            let Some(decl_ty) = self.declaring_type(id) else {
                continue;
            };
            let Some(name) = self.krate.index[&id].name.as_deref() else {
                continue;
            };
            let Some(base_name) = name.strip_prefix("set_") else {
                continue;
            };
            let has_this = func
                .sig
                .inputs
                .first()
                .map(|(name, _)| name == "self")
                .unwrap_or_default();

            if !has_this || func.sig.inputs.len() != 2 {
                continue;
            }

            let Some(&getter_id) = getters.get(&(decl_ty, base_name.to_string())) else {
                continue;
            };
            let ItemEnum::Function(getter_func) = &self.krate.index[&getter_id].inner else {
                continue;
            };
            let ty_name = self.krate.index[&decl_ty].name.as_deref();

            let Some(getter_bound) = getter_func
                .sig
                .output
                .as_ref()
                .and_then(|x| self.bound_ty(ty_name, x))
            else {
                continue;
            };
            let Some((_, value_ty)) = func.sig.inputs.get(1) else {
                continue;
            };
            let Some(setter_bound) = self.bound_ty(ty_name, value_ty) else {
                continue;
            };

            // The setter's value must resolve to the same C# type as the getter's returned
            // reference, so the property can be given a single, consistent C# type.
            if getter_bound.name.cs_name == setter_bound.name.cs_name {
                result.insert(getter_id, id);
            }
        }

        result
    }

    /// Emits a registry of all functions that have been bound, generating bindings in small
    /// chunks to avoid large expressions that choke the Rust compiler.
    fn emit_fn_enum_bindings(
        &self,
        f: &mut std::fmt::Formatter,
        bound_ids: &[RdId],
    ) -> std::fmt::Result {
        /// The number of `.with()` calls per chunk.
        const CHUNK_SIZE: usize = 16;

        let mut chunk_names = Vec::new();

        for (chunk_index, chunk) in bound_ids.chunks(CHUNK_SIZE).enumerate() {
            let chunk_name = format!("AUTOGENERATED_EGUI_FNS_CHUNK_{chunk_index}");
            writeln!(f, "const {chunk_name}: EguiFnMap = egui_fn_map()")?;

            for id in chunk {
                let ty_name = self
                    .declaring_type(*id)
                    .and_then(|x| self.krate.index[&x].name.clone());

                let ItemEnum::Function(func) = &self.krate.index[id].inner else {
                    panic!("Expected function items only")
                };

                let param_decls = self.rs_binding_signature(ty_name.as_deref(), func);
                let args = self.rs_binding_arguments(ty_name.as_deref(), func);
                let returns = self.rs_binding_returns(ty_name.as_deref(), func);

                let enum_name = self.fn_enum_variant_name(*id);
                let path = self.fn_enum_path(*id);

                let clone_return = if func
                    .sig
                    .output
                    .as_ref()
                    .map(|x| {
                        matches!(
                            self.bound_ty(ty_name.as_deref(), x)
                                .expect("Failed to get return type")
                                .kind,
                            BoundTypeKind::Reference { mutable: false }
                        )
                    })
                    .unwrap_or_default()
                {
                    ".to_owned()"
                } else {
                    ""
                };

                writeln!(
                    f,
                    "    .with(EguiFn::{enum_name}, |{param_decls}| unsafe {{ ({path}({args}){clone_return}, {returns}) }})"
                )?;
            }
            writeln!(f, ";")?;

            chunk_names.push(chunk_name);
        }

        write!(f, "const AUTOGENERATED_EGUI_FNS: EguiFnMap = egui_fn_map()")?;
        for chunk_name in &chunk_names {
            write!(f, ".merge(&{chunk_name})")?;
        }
        writeln!(f, ";")?;

        Ok(())
    }

    /// Gets the signature to use for an autobound Rust function.
    fn rs_binding_signature(&self, self_ty: Option<&str>, f: &Function) -> String {
        f.sig
            .inputs
            .iter()
            .map(|(name, ty)| {
                let bound_ty = self
                    .bound_ty(self_ty, ty)
                    .expect("Failed to get binding for type");
                let ty_name = match bound_ty.kind {
                    BoundTypeKind::Pointer { .. } => {
                        format!("EguiPointer<{}>", bound_ty.name.rs_name)
                    }
                    BoundTypeKind::Reference { .. } | BoundTypeKind::Value => {
                        bound_ty.name.rs_name.to_string()
                    }
                };

                let ty_name = if STATIC_LIFETIME_TYS.contains(&ty_name.as_str()) {
                    format!("{ty_name}<'static>")
                } else {
                    ty_name
                };

                format!("mut {name}_: {ty_name}")
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Gets the arguments list for an autobound Rust function.
    fn rs_binding_arguments(&self, self_ty: Option<&str>, f: &Function) -> String {
        f.sig
            .inputs
            .iter()
            .map(|(name, ty)| {
                let bound_ty = self
                    .bound_ty(self_ty, ty)
                    .expect("Failed to get binding for type");
                match bound_ty.kind {
                    BoundTypeKind::Pointer { owned: true, .. } => format!("{name}_.get().clone()"),
                    BoundTypeKind::Pointer { mutable: false, .. } => format!("{name}_.get()"),
                    BoundTypeKind::Pointer { mutable: true, .. } => format!("{name}_.get_mut()"),
                    BoundTypeKind::Reference { mutable: false } => format!("&{name}_"),
                    BoundTypeKind::Reference { mutable: true } => format!("&mut {name}_"),
                    BoundTypeKind::Value => format!("{name}_"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Gets a list of return values for an autobound function.
    fn rs_binding_returns(&self, self_ty: Option<&str>, f: &Function) -> String {
        f.sig
            .inputs
            .iter()
            .filter(|(_, ty)| {
                let bound_ty = self
                    .bound_ty(self_ty, ty)
                    .expect("Failed to get binding for type");
                matches!(bound_ty.kind, BoundTypeKind::Reference { mutable: true })
            })
            .map(|(name, _)| format!("{name}_"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Gets the signature to use for an autobound C# function.
    fn cs_binding_signature(
        &self,
        self_ty: Option<&str>,
        fn_ty: FnType,
        f: &Function,
    ) -> Option<String> {
        Some(
            f.sig
                .inputs
                .iter()
                .skip(if fn_ty == FnType::Instance { 1 } else { 0 })
                .map(|(name, ty)| {
                    let bound_ty = self.bound_ty(self_ty, ty)?;
                    let ty_name = bound_ty.name.cs_name;
                    let is_ref_mut =
                        matches!(bound_ty.kind, BoundTypeKind::Reference { mutable: true });
                    let ref_prefix = if is_ref_mut { "ref " } else { "" };
                    Some(format!(
                        "{ref_prefix}{ty_name} {}",
                        Self::cs_param_name(fn_ty, &name)
                    ))
                })
                .collect::<Option<Vec<_>>>()?
                .join(", "),
        )
    }

    /// Gets the name to use for a parameter in C#.
    fn cs_param_name(fn_ty: FnType, rs_name: &str) -> String {
        if rs_name == "self" && fn_ty == FnType::Instance {
            "this".to_string()
        } else {
            match rs_name {
                "checked" => "isChecked".to_string(),
                "class" => "classArg".to_string(),
                "event" => "eventArg".to_string(),
                "new" => "newArg".to_string(),
                "this" => "thisArg".to_string(),
                _ => rs_name.to_case(Case::Camel),
            }
        }
    }

    /// Gets the signature to use for an autobound C# function.
    fn cs_binding_ptr_checks(&self, self_ty: Option<&str>, fn_ty: FnType, f: &Function) -> String {
        f.sig.inputs.iter().skip(if fn_ty == FnType::Instance { 1 } else { 0 })
            .filter(|(_, ty)| matches!(self.bound_ty(self_ty, ty).expect("Failed to get parameter type").kind, BoundTypeKind::Pointer { .. }))
            .map(|(name, _)| {
                let cs_name = Self::cs_param_name(fn_ty, &name);
                format!("if({cs_name}.Ptr == 0) {{ throw new NullReferenceException(\"{cs_name} was null\"); }}")
            })
            .collect::<Vec<_>>().join("\n    ")
    }

    /// Gets the call generics to use for an autobound C# function.
    fn cs_binding_generics(&self, self_ty: Option<&str>, f: &Function) -> Option<String> {
        let mut outputs = Vec::new();

        if let Some(x) = &f.sig.output {
            let bound_ty = self.bound_ty(self_ty, x)?;
            if matches!(
                bound_ty.kind,
                BoundTypeKind::Reference { mutable: true } | BoundTypeKind::Pointer { .. }
            ) {
                return None;
            }

            outputs.push(bound_ty.name.cs_name);
        }

        let mut generics = f
            .sig
            .inputs
            .iter()
            .map(|(_, ty)| {
                let bound_ty = self.bound_ty(self_ty, ty)?;
                let ty_name = match bound_ty.kind {
                    BoundTypeKind::Pointer { .. } => "nuint",
                    BoundTypeKind::Reference { .. } | BoundTypeKind::Value => {
                        bound_ty.name.cs_name.as_str()
                    }
                };

                if matches!(bound_ty.kind, BoundTypeKind::Reference { mutable: true }) {
                    outputs.push(bound_ty.name.cs_name.clone());
                }

                Some(format!("{ty_name}"))
            })
            .collect::<Option<Vec<_>>>()?;

        match outputs.len() {
            0 => {}
            1 => generics.push(outputs[0].clone()),
            _ => generics.push(format!("({})", outputs.join(","))),
        }

        Some(generics.join(", "))
    }

    /// Gets the arguments list for an autobound C# function.
    fn cs_binding_arguments(
        &self,
        self_ty: Option<&str>,
        fn_ty: FnType,
        f: &Function,
    ) -> Option<Vec<String>> {
        f.sig
            .inputs
            .iter()
            .map(|(name, ty)| {
                let cs_name = Self::cs_param_name(fn_ty, &name);

                Some(match self.bound_ty(self_ty, ty)?.kind {
                    BoundTypeKind::Pointer { .. } => format!("{cs_name}.Ptr"),
                    BoundTypeKind::Reference { .. } | BoundTypeKind::Value => format!("{cs_name}"),
                })
            })
            .collect::<Option<Vec<_>>>()
    }

    /// Gets the result declarations list for an autobound C# function.
    fn cs_binding_result_decls(&self, self_ty: Option<&str>, f: &Function) -> String {
        let mut vars = Vec::new();

        if f.sig.output.is_some() {
            vars.push("result".to_string());
        }

        vars.extend(
            f.sig
                .inputs
                .iter()
                .filter_map(|(name, ty)| {
                    matches!(
                        self.bound_ty(self_ty, ty)
                            .expect("Failed to resolve result declaration")
                            .kind,
                        BoundTypeKind::Reference { mutable: true }
                    )
                    .then(|| format!("{name}_result").to_case(Case::Camel))
                })
                .collect::<Vec<String>>(),
        );

        match vars.len() {
            0 => String::new(),
            1 => format!("var {} = ", vars[0]),
            _ => format!("var ({}) =", vars.join(", ")),
        }
    }

    /// Gets the result declarations list for an autobound C# function.
    fn cs_binding_result_assignments(
        &self,
        self_ty: Option<&str>,
        fn_ty: FnType,
        f: &Function,
    ) -> String {
        f.sig
            .inputs
            .iter()
            .filter_map(|(name, ty)| {
                matches!(
                    self.bound_ty(self_ty, ty)
                        .expect("Failed to resolve result declaration")
                        .kind,
                    BoundTypeKind::Reference { mutable: true }
                )
                .then(|| {
                    format!(
                        "{} = {};",
                        Self::cs_param_name(fn_ty, &name),
                        format!("{name}_result").to_case(Case::Camel)
                    )
                })
            })
            .collect::<Vec<String>>()
            .join("\n    ")
    }

    /// Emits an `enum` containing the names of all public `egui` functions.
    fn emit_fn_enum(&self, bound_ids: &[RdId]) {
        let variants = self.fn_enum_variant_names();
        let mut result = String::new();

        result += "#[allow(warnings)]\n";
        result += "#[derive(Clone, Copy, Debug)]\n";
        result += "#[repr(C)]\n";
        result += "pub enum EguiFn {\n    ";
        result += &variants.join(",\n    ").trim();
        result += "}\n";

        result += "impl EguiFn {\n";
        result += "    /// All enum variants.\n";
        result += "    pub const ALL: &[Self] = &[\n    ";
        result += &variants
            .iter()
            .map(|x| "Self::".to_string() + x)
            .collect::<Vec<_>>()
            .join(",\n    ")
            .trim();
        result += "    ];\n";
        result += "}\n";

        for (old, new) in TYPE_RENAMES {
            if *old == "RangeInclusive" {
                result += &format!("type {new} = {old}<f64>;\n");
            } else {
                result += &format!("type {new} = {old};\n");
            }
        }

        self.emit_fn_enum_bindings(
            &mut std::fmt::Formatter::new(&mut result, Default::default()),
            bound_ids,
        )
        .expect("Failed to emit function enum bindings");

        std::fs::write(self.output_path.join("egui_fn.rs"), result)
            .expect("Failed to write egui function enum");
    }

    /// Gets the variant names for an `enum` containing all public `egui` functions.
    fn fn_enum_variant_names(&self) -> Vec<String> {
        let mut result = self
            .gather_fns()
            .into_iter()
            .map(|id| self.fn_enum_variant_name(id))
            .collect::<Vec<_>>();
        result.extend(CUSTOM_FNS.into_iter().map(|x| x.to_string()));
        result.sort();
        result
    }

    /// Gets the `EguiFn` variant name of `id`.
    fn fn_enum_variant_name(&self, id: RdId) -> String {
        if let Some(impl_ty) = self.declaring_type(id) {
            format!(
                "{}_{}",
                self.krate.paths[&impl_ty].path.join("_"),
                self.krate.index[&id].name.clone().unwrap_or_default()
            )
        } else if self.krate.paths.contains_key(&id) {
            format!("{}", self.krate.paths[&id].path.join("_"))
        } else {
            panic!("Item was not a bindable egui function")
        }
    }

    /// Gets the Rust path of a function with `id`.
    fn fn_enum_path(&self, id: RdId) -> String {
        if let Some(impl_ty) = self.declaring_type(id) {
            format!(
                "{}::{}",
                self.krate.paths[&impl_ty]
                    .path
                    .last()
                    .expect("Couldn't find type name"),
                self.krate.index[&id].name.clone().unwrap_or_default()
            )
        } else if self.krate.paths.contains_key(&id) {
            self.krate.index[&id].name.clone().unwrap_or_default()
        } else {
            panic!("Item was not a bindable egui function")
        }
    }

    /// Gets all doc-comments to emit for types and fields.
    fn gather_doc_comments(&self) -> DocComments {
        let mut result = DocComments::default();
        for name in self.registry.keys() {
            if let Some(id) = self.get_type_id(name) {
                if let Some(docs) = self.get_doc_comment(id) {
                    result.insert(vec!["Egui".to_string(), name.clone()], docs);
                }

                let fields = match &self.krate.index[&id].inner {
                    ItemEnum::Struct(Struct {
                        kind: StructKind::Plain { fields, .. },
                        ..
                    }) => &**fields,
                    ItemEnum::Enum(Enum { variants, .. }) => &**variants,
                    _ => &[],
                };

                for field in fields {
                    let field_name = self.krate.index[field].name.clone().unwrap_or_default();
                    if let Some(docs) = self.get_doc_comment(*field) {
                        result.insert(
                            vec![
                                "Egui".to_string(),
                                name.clone(),
                                field_name.to_case(Case::Pascal),
                            ],
                            docs,
                        );
                    }
                }
            }
        }
        result
    }

    /// Gets a list of all functions that should be bound for `egui`.
    fn gather_fns(&self) -> Vec<RdId> {
        let ignore_fns = IGNORE_FNS.into_iter().collect::<HashSet<_>>();

        let candidates = self.krate.index.iter().filter_map(|(id, item)| {
            (item.crate_id == 0
                && item.deprecation.is_none()
                && item.name.is_some()
                && if let Some(decl_ty) = self.declaring_type(*id) {
                    !(item.name.as_deref() == Some("default") && self.is_primitive_enum(decl_ty))
                } else {
                    self.krate.paths.contains_key(id)
                }
                // Trait method declarations have no body to call. They only reach `paths` when a doc link names them.
                && matches!(&item.inner, ItemEnum::Function(f) if f.has_body)
                && {
                    let variant_name = self.fn_enum_variant_name(*id);
                    variant_name.starts_with("e")
                        && !ignore_fns.contains(&&*variant_name)
                        && !variant_name.contains("__")
                        && !variant_name.rsplit_once("_").is_some_and(|(_, a)| {
                            a.chars().next() == a.chars().next().map(|x| x.to_ascii_uppercase())
                        })
                }
                && item
                    .name
                    .as_deref()
                    .map(|x| !IGNORE_FN_NAMES.contains(&x))
                    .unwrap_or(true))
            .then_some(*id)
        });

        // Filter out trait methods which duplicate the names of inherent methods
        let trait_impl_fns = self.trait_impl_fn_ids();
        let mut by_name: HashMap<String, RdId> = HashMap::new();
        for id in candidates {
            let name = self.fn_enum_variant_name(id);
            match by_name.get(&name) {
                Some(&existing) if trait_impl_fns.contains(&existing) => {
                    if !trait_impl_fns.contains(&id) {
                        by_name.insert(name, id);
                    }
                }
                Some(_) => {}
                None => {
                    by_name.insert(name, id);
                }
            }
        }

        by_name.into_values().collect()
    }

    /// Gets the IDs of all functions defined inside a trait `impl` block (as opposed to an
    /// inherent `impl` block).
    fn trait_impl_fn_ids(&self) -> HashSet<RdId> {
        let mut result = HashSet::new();

        for item in self.krate.index.values() {
            if let ItemEnum::Impl(Impl {
                trait_: Some(_),
                items,
                ..
            }) = &item.inner
            {
                for child in items {
                    if matches!(self.krate.index[child].inner, ItemEnum::Function(_)) {
                        result.insert(*child);
                    }
                }
            }
        }

        result
    }

    /// Gets the ID of the type that declares the given function.
    fn declaring_type(&self, fn_id: RdId) -> Option<RdId> {
        self.declaring_tys.get(&fn_id).cloned()
    }

    /// Checks if the enum only has primitive variants.
    fn is_primitive_enum(&self, id: RdId) -> bool {
        let ItemEnum::Enum(x) = &self.krate.index[&id].inner else {
            return false;
        };
        for variant in &x.variants {
            let ItemEnum::Variant(x) = &self.krate.index[variant].inner else {
                unreachable!()
            };
            if x.kind != VariantKind::Plain {
                return false;
            }
        }

        true
    }

    /// Renames all fields in the registry from Rust to C# casing.
    fn rename_struct_fields(&mut self) {
        for (ty_name, item) in &mut self.registry {
            match item {
                ContainerFormat::Struct(nameds) => {
                    for field in nameds {
                        if Self::field_is_private(
                            &self.name_to_id,
                            &self.public_fields,
                            Self::original_name(ty_name),
                            &field.name,
                        ) {
                            field.name = format!("_{}", field.name.to_case(Case::Camel));
                        } else {
                            field.name = field.name.to_case(Case::Pascal);
                        }
                    }
                }
                ContainerFormat::Enum(variants) => {
                    for variant in variants.values_mut() {
                        variant.name = variant.name.to_case(Case::Pascal);
                        if let VariantFormat::Struct(nameds) = &mut variant.value {
                            for named in nameds {
                                named.name = named.name.to_case(Case::Pascal);
                                if named.name == variant.name {
                                    named.name = "Inner".to_string();
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Gets the C# doc-comment to use for an item given its ID.
    fn get_doc_comment(&self, id: RdId) -> Option<String> {
        let docs = self.krate.index[&id].docs.clone().unwrap_or_default();
        let converted_docs = self
            .inline_code_to_cs(&Self::strip_links(&Self::strip_code_comments(
                docs.trim_end(),
            )))
            .replace("\n\n", "<br/>\n\n");
        if converted_docs.is_empty() {
            None
        } else {
            Some(format!("<summary>\n{converted_docs}\n</summary>"))
        }
    }

    /// Gets the `rustdoc` ID for a type given its name.
    fn get_type_id(&self, name: &str) -> Option<RdId> {
        self.name_to_id.get(name).cloned()
    }

    /// Computes a mapping from IDs to declaring types.
    fn declaring_types(krate: &Crate) -> HashMap<RdId, RdId> {
        let mut extant_items = HashSet::new();
        let mut result = HashMap::new();

        for parent in krate.index.values() {
            if let ItemEnum::Impl(Impl {
                for_: Type::ResolvedPath(p),
                items,
                ..
            }) = &parent.inner
            {
                for child in items {
                    if matches!(krate.index[child].inner, ItemEnum::Function(_)) {
                        // Prevent items with multiple parents from being processed
                        if extant_items.insert(*child) {
                            result.insert(*child, p.id);
                        } else {
                            result.remove(child);
                        }
                    }
                }
            }
        }

        result
    }

    /// Computes a mapping from names to type IDs.
    fn names_to_ids(krate: &Crate) -> HashMap<String, RdId> {
        let mut result = HashMap::new();

        for (item_id, item) in &krate.index {
            if matches!(item.inner, ItemEnum::Enum(_) | ItemEnum::Struct(_)) {
                if let Some(name) = &item.name {
                    result.insert(name.clone(), *item_id);
                }
            }
        }

        result
    }

    /// Performs reflection on `egui` types to determine fields.
    fn trace_serde_types() -> Registry {
        let samples = Samples::new();
        let mut tracer = Tracer::new(
            TracerConfig::default()
                .default_u64_value(1)
                // Gives `accesskit::Uuid` (in `TreeId`) a valid 16-byte sample to parse.
                .default_borrowed_bytes_value(&[0u8; 16])
                .record_samples_for_newtype_structs(true)
                .record_samples_for_tuple_structs(true)
                .record_samples_for_structs(true),
        );

        tracer
            .trace_type::<FontColorTransferFunction>(&samples)
            .expect("Failed to trace FontColorTransferFunction");
        tracer
            .trace_type::<TextureId>(&samples)
            .expect("Failed to trace AlphaFromCoverage");
        tracer
            .trace_simple_type::<Align>()
            .expect("Failed to trace Align");
        tracer
            .trace_simple_type::<FontFamily>()
            .expect("Failed to trace FontFamily");
        tracer
            .trace_simple_type::<TextWrapMode>()
            .expect("Failed to trace TextWrapMode");
        tracer
            .trace_simple_type::<PinchType>()
            .expect("Failed to trace PinchType");
        tracer
            .trace_simple_type::<PointerEvent>()
            .expect("Failed to trace PointerEvent");
        tracer
            .trace_simple_type::<PointerButton>()
            .expect("Failed to trace PointerButton");
        tracer
            .trace_simple_type::<ProgressBarText>()
            .expect("Failed to trace ProgressBarText");
        tracer
            .trace_simple_type::<SidesKind>()
            .expect("Failed to trace SidesKind");
        tracer
            .trace_simple_type::<TextStyle>()
            .expect("Failed to trace SidesKind");
        tracer
            .trace_simple_type::<WidgetText>()
            .expect("Failed to trace WidgetText");
        // Needed to fully trace `Event::AccessKitActionRequest`; excluded from the final registry below.
        tracer
            .trace_simple_type::<egui::accesskit::Action>()
            .expect("Failed to trace Action");
        tracer
            .trace_simple_type::<egui::accesskit::ActionData>()
            .expect("Failed to trace ActionData");
        tracer
            .trace_simple_type::<egui::accesskit::Role>()
            .expect("Failed to trace Role");
        tracer
            .trace_simple_type::<egui::accesskit::ActionRequest>()
            .expect("Failed to trace ActionRequest");
        tracer
            .trace_simple_type::<egui::accesskit::TreeId>()
            .expect("Failed to trace TreeId");
        tracer
            .trace_simple_type::<egui::accesskit::NodeId>()
            .expect("Failed to trace NodeId");
        tracer
            .trace_simple_type::<egui::accesskit::ScrollHint>()
            .expect("Failed to trace ScrollHint");
        tracer
            .trace_simple_type::<egui::accesskit::ScrollUnit>()
            .expect("Failed to trace ScrollUnit");

        trace_auto_egui_types(&mut tracer);
        trace_auto_emath_types(&mut tracer);
        trace_auto_epaint_types(&mut tracer);
        trace_auto_ecolor_types(&mut tracer);
        trace_auto_egui_extras_types(&mut tracer);
        trace_auto_egui_plot_types(&mut tracer);

        let mut result = tracer
            .registry()
            .expect("Failed to generate serde registry");

        let Some(ContainerFormat::Enum(variants)) = result.get_mut("Event") else {
            panic!("Could not get Event in registry")
        };
        variants.retain(|_, variant| variant.name != "AccessKitActionRequest");
        for variant in variants.values_mut() {
            if variant.name == "Key" {
                let VariantFormat::Struct(fields) = &mut variant.value else {
                    panic!("Event::Key did not have correct format")
                };
                for field in fields {
                    if field.name == "key" {
                        field.name = "logical_key".to_string();
                    }
                }
            }
        }

        for ty in BINDING_EXCLUDE_TYPES {
            let _ = result.remove(*ty);
        }

        result
    }

    /// Removes all code examples from the given documentation string.
    fn strip_code_comments(docs: &str) -> String {
        let mut result = Cow::Borrowed(docs);
        while let Some(index) = result.find("```") {
            let base_offset = index + "```".len();
            if let Some(remaining) = result[base_offset..].find("```") {
                result = Cow::Owned(
                    result[..index].trim_end().to_owned()
                        + result[base_offset + remaining + "```".len()..].trim_start(),
                );
            } else {
                break;
            }
        }

        result.trim().to_string()
    }

    /// Removes all links from the given documentation string.
    fn strip_links(docs: &str) -> String {
        let mut result = Cow::Borrowed(docs);
        while let Some(index) = result.find("[") {
            let base_offset = index + "[".len();
            if let Some(remaining) = result[base_offset..].find("]") {
                let inner_text = result[base_offset..base_offset + remaining].to_string();
                let rest_begin = base_offset + remaining + "]".len();
                let final_offset = if result[rest_begin..].starts_with("(") {
                    rest_begin
                        + result[rest_begin..]
                            .find(")")
                            .expect("Malformatted documentation link")
                        + ")".len()
                } else {
                    rest_begin
                };

                result =
                    Cow::Owned(result[..index].to_owned() + &inner_text + &result[final_offset..]);
            } else {
                break;
            }
        }

        result.trim().to_string()
    }

    /// Removes everything before the last instance of `ending` in `value`.
    fn strip_prefix_with_ending(value: &str, ending: &str) -> String {
        let mut start_pos = 0;
        while let Some(prefix) = value[start_pos..].find(ending) {
            start_pos = start_pos + prefix + ending.len();
        }
        value[start_pos..].to_string()
    }

    /// Converts all inline code snippets to their C# equivalent.
    fn inline_code_to_cs(&self, docs: &str) -> String {
        let mut result = Cow::Borrowed(docs);
        while let Some(index) = result.find("`") {
            let base_offset = index + "`".len();
            if let Some(remaining) = result[base_offset..].find("`") {
                let end_offset = base_offset + remaining + "`".len();

                let inner = Self::strip_prefix_with_ending(
                    &result[base_offset..base_offset + remaining],
                    "::",
                )
                .to_case(Case::Pascal);
                if self.registry.contains_key(&inner) {
                    result = Cow::Owned(
                        result[..index].to_owned()
                            + "<see cref=\""
                            + &inner
                            + "\"/>"
                            + &result[end_offset..],
                    );
                } else {
                    result = Cow::Owned(
                        result[..index].to_owned()
                            + "<c>"
                            + &inner
                            + "</c>"
                            + &result[end_offset..],
                    );
                }
            } else {
                break;
            }
        }

        result.trim().to_string()
    }

    /// Converts the given Rust primitive to a C# primitive, or returns
    /// [`None`] if the primitive was not recognized.
    fn cs_primitive_name(x: &str) -> Option<&'static str> {
        Some(match x {
            "bool" => "bool",
            "char" => "Rune",
            "str" => "string",
            "u8" => "byte",
            "u16" => "ushort",
            "u32" => "uint",
            "u64" => "ulong",
            "i8" => "sbyte",
            "i16" => "short",
            "i32" => "int",
            "i64" => "long",
            "f32" => "float",
            "f64" => "double",
            "isize" => "nint",
            "usize" => "nuint",
            _ => return None,
        })
    }

    /// Converts the given Rust primitive (porentially unsized) to a sized primitive.
    fn rs_primitive_sized_name(x: &str) -> &str {
        match x {
            "str" => "String",
            x => x,
        }
    }

    /// Gathers the public paths of all types that are exported from all crates.
    fn find_public_paths(krate: &Crate, crate_names: &[&str]) -> HashMap<String, Vec<String>> {
        let mut result = HashMap::new();

        for crate_name in crate_names {
            for (item_id, item) in &krate.index {
                if let ItemEnum::Module(module) = &item.inner {
                    if module.is_crate && item.name.as_deref() == Some(crate_name) {
                        let initial_path = if *crate_name == "egui" {
                            vec![crate_name.to_string()]
                        } else {
                            vec!["egui".to_string(), crate_name.to_string()]
                        };
                        for (name, mut path) in Self::find_public_paths_for_module(krate, *item_id)
                        {
                            for (i, segment) in initial_path.iter().enumerate() {
                                path.insert(i, segment.to_string());
                            }

                            Self::insert_shortest_path(&mut result, name, path);
                        }
                    }
                }
            }
        }

        result
    }

    /// Records the path of an item, unless a shorter path to it is already known.
    fn insert_shortest_path(
        paths: &mut HashMap<String, Vec<String>>,
        name: String,
        path: Vec<String>,
    ) {
        if paths
            .get(&name)
            .is_none_or(|existing| path.len() < existing.len())
        {
            paths.insert(name, path);
        }
    }

    /// Gathers the public paths of all types that are exported from the given module.
    fn find_public_paths_for_module(krate: &Crate, id: RdId) -> HashMap<String, Vec<String>> {
        let ItemEnum::Module(module) = &krate.index[&id].inner else {
            panic!("Item was not module")
        };

        let mut result = HashMap::new();
        for item_id in &module.items {
            let item = &krate.index[item_id];
            let item_name = item.name.as_deref().unwrap_or_default();

            match &item.inner {
                ItemEnum::Module(_) => {
                    for (name, mut path) in Self::find_public_paths_for_module(krate, *item_id) {
                        path.insert(0, item_name.to_string());
                        Self::insert_shortest_path(&mut result, name, path);
                    }
                }
                ItemEnum::Function(_) => {
                    result.insert(item_name.to_string(), vec![item_name.to_string()]);
                }
                ItemEnum::Struct(_) | ItemEnum::Enum(_) => {
                    result.insert(item_name.to_string(), vec![item_name.to_string()]);
                }
                ItemEnum::Use(use_decl) => {
                    if use_decl.is_glob {
                        if let Some(glob_id) = use_decl.id {
                            for (name, path) in Self::find_public_paths_for_module(krate, glob_id) {
                                Self::insert_shortest_path(&mut result, name, path);
                            }
                        }
                    } else {
                        result.insert(use_decl.name.clone(), vec![use_decl.name.clone()]);
                    }
                }
                ItemEnum::Union(_)
                | ItemEnum::Primitive(_)
                | ItemEnum::ProcMacro(_)
                | ItemEnum::Macro(_)
                | ItemEnum::ExternType
                | ItemEnum::Static(_)
                | ItemEnum::Constant { .. }
                | ItemEnum::Trait(_)
                | ItemEnum::TraitAlias(_)
                | ItemEnum::Variant(_)
                | ItemEnum::StructField(_)
                | ItemEnum::AssocConst { .. }
                | ItemEnum::ExternCrate { .. }
                | ItemEnum::AssocType { .. }
                | ItemEnum::Impl(_)
                | ItemEnum::TypeAlias(_) => {}
            }
        }

        result
    }

    /// Combines two crate documentation objects into one.
    fn merge_crates(target: &mut Crate, source: &Crate) {
        assert!(!target.includes_private);
        assert!(!source.includes_private);

        let mut remapper = CrateIdRemapper::new(target);

        for (old_id, item) in source.index.iter().map(|(a, b)| (*a, b.clone())) {
            let new_id = remapper.map(old_id);
            target.index.insert(
                new_id,
                Item {
                    id: new_id,
                    links: item
                        .links
                        .into_iter()
                        .map(|(k, v)| (k, remapper.map(v)))
                        .collect(),
                    inner: match item.inner {
                        ItemEnum::Module(module) => ItemEnum::Module(Module {
                            is_crate: module.is_crate,
                            items: module.items.into_iter().map(|x| remapper.map(x)).collect(),
                            is_stripped: module.is_stripped,
                        }),
                        ItemEnum::Enum(x) => ItemEnum::Enum(Enum {
                            variants: x.variants.into_iter().map(|x| remapper.map(x)).collect(),
                            ..x
                        }),
                        ItemEnum::Struct(x) => ItemEnum::Struct(Struct {
                            kind: match x.kind {
                                StructKind::Unit => StructKind::Unit,
                                StructKind::Tuple(ids) => StructKind::Tuple(
                                    ids.into_iter()
                                        .map(|x| x.map(|y| remapper.map(y)))
                                        .collect(),
                                ),
                                StructKind::Plain {
                                    fields,
                                    has_stripped_fields,
                                } => StructKind::Plain {
                                    fields: fields.into_iter().map(|x| remapper.map(x)).collect(),
                                    has_stripped_fields,
                                },
                            },
                            ..x
                        }),
                        ItemEnum::Function(function) => ItemEnum::Function(Function {
                            sig: FunctionSignature {
                                inputs: function
                                    .sig
                                    .inputs
                                    .into_iter()
                                    .map(|(k, v)| (k, remapper.map_type(v)))
                                    .collect(),
                                output: function.sig.output.map(|x| remapper.map_type(x)),
                                is_c_variadic: function.sig.is_c_variadic,
                            },
                            ..function
                        }),
                        ItemEnum::Impl(x) => ItemEnum::Impl(Impl {
                            for_: remapper.map_type(x.for_),
                            trait_: x.trait_.map(|x| RdPath {
                                id: remapper.map(x.id),
                                ..x
                            }),
                            items: x.items.iter().map(|x| remapper.map(*x)).collect(),
                            ..x
                        }),
                        ItemEnum::Use(x) => ItemEnum::Use(Use {
                            id: x.id.map(|y| remapper.map(y)),
                            ..x
                        }),
                        x => x,
                    },
                    ..item
                },
            );
        }

        for (old_id, path) in source.paths.iter().map(|(a, b)| (*a, b.clone())) {
            let new_id = remapper.map(old_id);
            target.paths.insert(new_id, path);
        }
    }

    /// Determines whether a field is private.
    fn field_is_private(
        ty_set: &HashMap<String, RdId>,
        name_set: &HashSet<(String, String)>,
        ty_name: &str,
        field_name: &str,
    ) -> bool {
        ty_set.contains_key(ty_name)
            && !name_set.contains(&(ty_name.to_string(), field_name.to_string()))
    }

    fn public_fields(krate: &Crate) -> HashSet<(String, String)> {
        let mut result = HashSet::new();

        for item in krate.index.values() {
            if let ItemEnum::Struct(Struct {
                kind: StructKind::Plain { fields, .. },
                ..
            }) = &item.inner
            {
                let Some(ty_name) = item.name.as_deref() else {
                    continue;
                };

                for field_id in fields {
                    let field = &krate.index[field_id];
                    if let Some(field_name) = &field.name {
                        result.insert((ty_name.to_string(), field_name.to_string()));
                    }
                }
            }
        }

        result
    }

    /// Gets the Rust name of a type that may have been renamed via [`TYPE_RENAMES`].
    fn original_name(name: &str) -> &str {
        TYPE_RENAMES
            .iter()
            .find(|(_, new)| *new == name)
            .map(|(old, _)| *old)
            .unwrap_or(name)
    }

    /// Gets the new name of a type, if it is in the [`TYPE_RENAMES`] list.
    fn new_name(name: &str) -> Option<&'static str> {
        TYPE_RENAMES
            .iter()
            .find(|(old, _)| *old == name)
            .map(|(_, new)| *new)
    }
}

/// Describes the type that declares a function.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum DeclaringType {
    /// The type is a primitive C-style enum.
    PrimitiveEnum,
    /// The type is a pass-by-value `struct`.
    Struct,
    /// The type is a garbage-collected `class`.
    Handle,
    /// The type is a `ref struct`.`
    Pointer,
    /// The type will be a static helper class.
    None,
}

/// How to emit a particular function.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum FnType {
    /// The function should be treated as a constructor.
    Constructor,
    /// The function should be treated as an instance extension method.
    Extension,
    /// The function should be treated as an instance method.
    Instance,
    /// The function should be treated as a static method.
    Static,
}

/// Facilitates assigning new IDs to items.
struct CrateIdRemapper {
    /// The next available ID.
    next_id: u32,
    /// A map from old IDs to new IDs.
    remappings: HashMap<RdId, RdId>,
}

impl CrateIdRemapper {
    /// Creates a new remapper.
    pub fn new(target: &Crate) -> Self {
        let next_id = target
            .index
            .keys()
            .map(|x| x.0)
            .max()
            .unwrap_or_default()
            .max(target.paths.keys().map(|x| x.0).max().unwrap_or_default())
            + 1;
        Self {
            next_id,
            remappings: HashMap::default(),
        }
    }

    /// Maps an old ID to a new ID.
    pub fn map(&mut self, id: RdId) -> RdId {
        *self.remappings.entry(id).or_insert_with(|| {
            let result = Id(self.next_id);
            self.next_id += 1;
            result
        })
    }

    /// Maps all relevant IDs within `ty` to new ones.
    pub fn map_type(&mut self, ty: Type) -> Type {
        match ty {
            Type::ResolvedPath(path) => Type::ResolvedPath(RdPath {
                id: self.map(path.id),
                ..path
            }),
            x => x,
        }
    }
}

/// Specifies the name of a type in C# and Rust.
#[derive(Clone, Debug)]
struct BoundTypeName {
    /// The name of the type to use in C#.
    pub cs_name: String,
    /// The name of the type to use in Rust.
    pub rs_name: String,
}

impl BoundTypeName {
    /// Defines a type name in C# and Rust.
    pub fn cs_rs(cs_name: impl Into<String>, rs_name: impl Into<String>) -> Self {
        Self {
            cs_name: cs_name.into(),
            rs_name: rs_name.into(),
        }
    }
}

/// Describes the type of a parameter or return value from a function.
#[derive(Clone, Debug)]
struct BoundType {
    /// How the type is used.
    kind: BoundTypeKind,
    /// The name of the type in C# and Rust.
    name: BoundTypeName,
}

/// The semantics of passing a bound type between C# and Rust.
#[derive(Copy, Clone, Debug)]
enum BoundTypeKind {
    /// The type should be treated as a pointer, and deserialized as a memory address.
    Pointer {
        /// Whether the pointer is mutable.
        mutable: bool,
        /// Whether the pointee must be cloned out from behind the pointer (e.g. an owned
        /// `Arc<Galley>` parameter) rather than merely borrowed.
        owned: bool,
    },
    /// During function calls, the type should be deserialized and then passed by reference.
    Reference {
        /// Whether the reference is mtuable.
        mutable: bool,
    },
    /// During function calls, the type should be deserialized and then passed by value.
    Value,
}
