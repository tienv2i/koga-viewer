//! Unified vector icon geometry and 4x4 supersampled rasterizer (`L4`, zero GUI).
//!
//! Used by both `ui-egui` (native vector painting) and `ui-iced` (cached 4x4 SSAA RGBA bitmaps)
//! so every icon looks crisp and visually consistent across backends.

use std::f32::consts::TAU;

use photon_image_viewer_engine_ui::{IconId, Rgba8};

/// Normalized `[0.0..1.0]` vector primitive for shared cross-backend icon rendering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IconPrimitive {
    Segment { a: [f32; 2], b: [f32; 2], width: f32 },
    CircleStroke { center: [f32; 2], radius: f32, width: f32 },
    CircleFill { center: [f32; 2], radius: f32 },
    ArcStroke { center: [f32; 2], radius: f32, start_deg: f32, end_deg: f32, width: f32 },
    TriangleFill { a: [f32; 2], b: [f32; 2], c: [f32; 2] },
}

pub const ALL_ICONS: &[IconId] = &[
    IconId::Open,
    IconId::Export,
    IconId::Print,
    IconId::Help,
    IconId::ZoomIn,
    IconId::ZoomOut,
    IconId::ZoomActual,
    IconId::ZoomFit,
    IconId::Prev,
    IconId::Play,
    IconId::Pause,
    IconId::Next,
    IconId::RotateRight,
    IconId::RotateLeft,
    IconId::RotateReset,
    IconId::Filmstrip,
    IconId::Fullscreen,
    IconId::Settings,
    IconId::ChevronLeft,
    IconId::ChevronRight,
    IconId::Minimize,
    IconId::Maximize,
    IconId::Close,
    IconId::Trash,
    IconId::Home,
    IconId::NewFile,
    IconId::Save,
    IconId::Undo,
    IconId::Redo,
    IconId::Move,
    IconId::Marquee,
    IconId::Lasso,
    IconId::Wand,
    IconId::Crop,
    IconId::Eyedropper,
    IconId::Healing,
    IconId::Brush,
    IconId::Pencil,
    IconId::Eraser,
    IconId::Fill,
    IconId::Gradient,
    IconId::CloneStamp,
    IconId::Blur,
    IconId::Dodge,
    IconId::Pen,
    IconId::Text,
    IconId::Shape,
    IconId::Hand,
    IconId::RotateView,
    IconId::Layers,
    IconId::Channels,
    IconId::Paths,
    IconId::ColorPalette,
    IconId::Swatches,
    IconId::Properties,
    IconId::Adjustments,
    IconId::Navigator,
    IconId::Histogram,
    IconId::History,
    IconId::Brushes,
    IconId::ColumnsToggle,
    IconId::Swap,
    IconId::ResetColors,
    IconId::QuickMask,
    IconId::ScreenMode,
    IconId::Menu,
    IconId::ChevronDown,
    IconId::Eye,
    IconId::EyeOff,
    IconId::Lock,
    IconId::LockAlpha,
    IconId::Folder,
    IconId::FolderOpen,
    IconId::LayerMask,
    IconId::ClippingMask,
    IconId::Effects,
    IconId::ArrowUp,
    IconId::ArrowDown,
    IconId::Search,
    IconId::MirrorHorizontal,
    IconId::GroupAdd,
    IconId::Ungroup,
    IconId::Check,
    IconId::PathSelect,
    IconId::MarqueeEllipse,
    IconId::LassoPoly,
    IconId::Sharpen,
    IconId::Smudge,
    IconId::Burn,
    IconId::Sponge,
    IconId::FlyoutCorner,
    IconId::FreeTransform,
    IconId::AlignLeft,
    IconId::AlignCenterH,
    IconId::AlignRight,
    IconId::AlignTop,
    IconId::AlignCenterV,
    IconId::AlignBottom,
    IconId::DistributeH,
    IconId::DistributeV,
    IconId::FlipV,
    IconId::Plus,
    IconId::Minus,
    IconId::TransformSkew,
    IconId::TransformDistort,
    IconId::TransformPerspective,
    IconId::TransformWarp,
    IconId::LinkChain,
    IconId::AnchorGrid,
    IconId::TransformScale,
    IconId::TransformRotate,
    IconId::Cancel,
    IconId::SelectReplace,
    IconId::SelectAdd,
    IconId::SelectSubtract,
    IconId::SelectIntersect,
    IconId::LassoMagnetic,
    IconId::DirectSelect,
    IconId::AddAnchor,
    IconId::DeleteAnchor,
    IconId::ConvertPoint,
    IconId::GradientLinear,
    IconId::GradientRadial,
    IconId::GradientAngle,
    IconId::GradientReflected,
    IconId::GradientDiamond,
    IconId::ViewSingle,
    IconId::ViewDual,
    IconId::ViewManhwa,
    IconId::Translate,
];

/// Returns normalized `[0.0..1.0]` vector primitives describing `icon`.
pub fn icon_primitives(icon: IconId) -> Vec<IconPrimitive> {
    let w = 0.072;
    match icon {
        IconId::ZoomIn => vec![
            IconPrimitive::CircleStroke { center: [0.44, 0.44], radius: 0.27, width: w },
            IconPrimitive::Segment { a: [0.64, 0.64], b: [0.84, 0.84], width: 0.078 },
            IconPrimitive::Segment { a: [0.33, 0.44], b: [0.55, 0.44], width: 0.066 },
            IconPrimitive::Segment { a: [0.44, 0.33], b: [0.44, 0.55], width: 0.066 },
        ],
        IconId::ZoomOut => vec![
            IconPrimitive::CircleStroke { center: [0.44, 0.44], radius: 0.27, width: w },
            IconPrimitive::Segment { a: [0.64, 0.64], b: [0.84, 0.84], width: 0.078 },
            IconPrimitive::Segment { a: [0.33, 0.44], b: [0.55, 0.44], width: 0.066 },
        ],
        IconId::ZoomFit => vec![
            // Minimalist 4-corner frame + center dot (Lucide scan/fit style)
            IconPrimitive::Segment { a: [0.18, 0.36], b: [0.18, 0.18], width: w },
            IconPrimitive::Segment { a: [0.18, 0.18], b: [0.36, 0.18], width: w },
            IconPrimitive::Segment { a: [0.64, 0.18], b: [0.82, 0.18], width: w },
            IconPrimitive::Segment { a: [0.82, 0.18], b: [0.82, 0.36], width: w },
            IconPrimitive::Segment { a: [0.82, 0.64], b: [0.82, 0.82], width: w },
            IconPrimitive::Segment { a: [0.82, 0.82], b: [0.64, 0.82], width: w },
            IconPrimitive::Segment { a: [0.36, 0.82], b: [0.18, 0.82], width: w },
            IconPrimitive::Segment { a: [0.18, 0.82], b: [0.18, 0.64], width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.50], radius: 0.055 },
        ],
        IconId::ZoomActual => vec![
            // Clean minimalist `1:1`
            IconPrimitive::Segment { a: [0.24, 0.34], b: [0.31, 0.26], width: w },
            IconPrimitive::Segment { a: [0.31, 0.26], b: [0.31, 0.74], width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.40], radius: 0.044 },
            IconPrimitive::CircleFill { center: [0.50, 0.62], radius: 0.044 },
            IconPrimitive::Segment { a: [0.66, 0.34], b: [0.73, 0.26], width: w },
            IconPrimitive::Segment { a: [0.73, 0.26], b: [0.73, 0.74], width: w },
        ],
        IconId::Prev => vec![
            // Minimalist left chevron
            IconPrimitive::Segment { a: [0.62, 0.22], b: [0.34, 0.50], width: 0.078 },
            IconPrimitive::Segment { a: [0.34, 0.50], b: [0.62, 0.78], width: 0.078 },
        ],
        IconId::Next => vec![
            // Minimalist right chevron
            IconPrimitive::Segment { a: [0.38, 0.22], b: [0.66, 0.50], width: 0.078 },
            IconPrimitive::Segment { a: [0.66, 0.50], b: [0.38, 0.78], width: 0.078 },
        ],
        IconId::Play => vec![IconPrimitive::TriangleFill { a: [0.76, 0.50], b: [0.34, 0.25], c: [0.34, 0.75] }],
        IconId::Pause => vec![
            IconPrimitive::Segment { a: [0.38, 0.26], b: [0.38, 0.74], width: 0.105 },
            IconPrimitive::Segment { a: [0.62, 0.26], b: [0.62, 0.74], width: 0.105 },
        ],
        IconId::RotateLeft => vec![
            // Minimalist Lucide `rotate-ccw`
            IconPrimitive::ArcStroke { center: [0.50, 0.52], radius: 0.28, start_deg: 215.0, end_deg: 465.0, width: w },
            IconPrimitive::Segment { a: [0.25, 0.20], b: [0.25, 0.38], width: w },
            IconPrimitive::Segment { a: [0.25, 0.38], b: [0.43, 0.38], width: w },
        ],
        IconId::RotateRight => vec![
            // Minimalist Lucide `rotate-cw`
            IconPrimitive::ArcStroke { center: [0.50, 0.52], radius: 0.28, start_deg: 75.0, end_deg: 325.0, width: w },
            IconPrimitive::Segment { a: [0.75, 0.20], b: [0.75, 0.38], width: w },
            IconPrimitive::Segment { a: [0.75, 0.38], b: [0.57, 0.38], width: w },
        ],
        IconId::RotateReset => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.27, width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.50], radius: 0.065 },
        ],
        IconId::Trash => vec![
            // Minimalist Lucide `trash-2`
            IconPrimitive::Segment { a: [0.40, 0.18], b: [0.60, 0.18], width: 0.068 },
            IconPrimitive::Segment { a: [0.22, 0.28], b: [0.78, 0.28], width: 0.070 },
            IconPrimitive::Segment { a: [0.30, 0.28], b: [0.34, 0.80], width: 0.068 },
            IconPrimitive::Segment { a: [0.70, 0.28], b: [0.66, 0.80], width: 0.068 },
            IconPrimitive::Segment { a: [0.34, 0.80], b: [0.66, 0.80], width: 0.068 },
            IconPrimitive::Segment { a: [0.44, 0.42], b: [0.45, 0.68], width: 0.058 },
            IconPrimitive::Segment { a: [0.56, 0.42], b: [0.55, 0.68], width: 0.058 },
        ],
        other => chrome_primitives(other, w),
    }
}

fn chrome_primitives(icon: IconId, w: f32) -> Vec<IconPrimitive> {
    match icon {
        IconId::ChevronLeft => vec![
            IconPrimitive::Segment { a: [0.64, 0.22], b: [0.34, 0.50], width: 0.11 },
            IconPrimitive::Segment { a: [0.34, 0.50], b: [0.64, 0.78], width: 0.11 },
        ],
        IconId::ChevronRight => vec![
            IconPrimitive::Segment { a: [0.36, 0.22], b: [0.66, 0.50], width: 0.11 },
            IconPrimitive::Segment { a: [0.66, 0.50], b: [0.36, 0.78], width: 0.11 },
        ],
        IconId::ChevronUp => vec![
            IconPrimitive::Segment { a: [0.22, 0.64], b: [0.50, 0.34], width: 0.11 },
            IconPrimitive::Segment { a: [0.50, 0.34], b: [0.78, 0.64], width: 0.11 },
        ],
        IconId::Minimize => vec![IconPrimitive::Segment { a: [0.22, 0.76], b: [0.78, 0.76], width: 0.11 }],
        IconId::Maximize => vec![
            IconPrimitive::Segment { a: [0.22, 0.22], b: [0.78, 0.22], width: 0.10 },
            IconPrimitive::Segment { a: [0.78, 0.22], b: [0.78, 0.78], width: 0.10 },
            IconPrimitive::Segment { a: [0.78, 0.78], b: [0.22, 0.78], width: 0.10 },
            IconPrimitive::Segment { a: [0.22, 0.78], b: [0.22, 0.22], width: 0.10 },
        ],
        IconId::Close => vec![
            IconPrimitive::Segment { a: [0.24, 0.24], b: [0.76, 0.76], width: 0.11 },
            IconPrimitive::Segment { a: [0.76, 0.24], b: [0.24, 0.76], width: 0.11 },
        ],
        IconId::Filmstrip => vec![
            IconPrimitive::Segment { a: [0.16, 0.24], b: [0.84, 0.24], width: w },
            IconPrimitive::Segment { a: [0.84, 0.24], b: [0.84, 0.76], width: w },
            IconPrimitive::Segment { a: [0.84, 0.76], b: [0.16, 0.76], width: w },
            IconPrimitive::Segment { a: [0.16, 0.76], b: [0.16, 0.24], width: w },
            IconPrimitive::Segment { a: [0.38, 0.24], b: [0.38, 0.76], width: 0.075 },
            IconPrimitive::Segment { a: [0.62, 0.24], b: [0.62, 0.76], width: 0.075 },
        ],
        IconId::Fullscreen => vec![
            IconPrimitive::Segment { a: [0.18, 0.36], b: [0.18, 0.18], width: w },
            IconPrimitive::Segment { a: [0.18, 0.18], b: [0.36, 0.18], width: w },
            IconPrimitive::Segment { a: [0.64, 0.18], b: [0.82, 0.18], width: w },
            IconPrimitive::Segment { a: [0.82, 0.18], b: [0.82, 0.36], width: w },
            IconPrimitive::Segment { a: [0.82, 0.64], b: [0.82, 0.82], width: w },
            IconPrimitive::Segment { a: [0.82, 0.82], b: [0.64, 0.82], width: w },
            IconPrimitive::Segment { a: [0.36, 0.82], b: [0.18, 0.82], width: w },
            IconPrimitive::Segment { a: [0.18, 0.82], b: [0.18, 0.64], width: w },
        ],
        IconId::Settings => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.21, width: 0.10 },
            IconPrimitive::Segment { a: [0.50, 0.14], b: [0.50, 0.24], width: 0.10 },
            IconPrimitive::Segment { a: [0.50, 0.76], b: [0.50, 0.86], width: 0.10 },
            IconPrimitive::Segment { a: [0.14, 0.50], b: [0.24, 0.50], width: 0.10 },
            IconPrimitive::Segment { a: [0.76, 0.50], b: [0.86, 0.50], width: 0.10 },
            IconPrimitive::Segment { a: [0.25, 0.25], b: [0.32, 0.32], width: 0.10 },
            IconPrimitive::Segment { a: [0.68, 0.68], b: [0.75, 0.75], width: 0.10 },
            IconPrimitive::Segment { a: [0.75, 0.25], b: [0.68, 0.32], width: 0.10 },
            IconPrimitive::Segment { a: [0.32, 0.68], b: [0.25, 0.75], width: 0.10 },
        ],
        IconId::Open => vec![
            IconPrimitive::Segment { a: [0.16, 0.26], b: [0.42, 0.26], width: w },
            IconPrimitive::Segment { a: [0.42, 0.26], b: [0.50, 0.36], width: w },
            IconPrimitive::Segment { a: [0.50, 0.36], b: [0.84, 0.36], width: w },
            IconPrimitive::Segment { a: [0.84, 0.36], b: [0.84, 0.76], width: w },
            IconPrimitive::Segment { a: [0.84, 0.76], b: [0.16, 0.76], width: w },
            IconPrimitive::Segment { a: [0.16, 0.76], b: [0.16, 0.26], width: w },
        ],
        IconId::Export => vec![
            IconPrimitive::Segment { a: [0.50, 0.62], b: [0.50, 0.20], width: w },
            IconPrimitive::TriangleFill { a: [0.50, 0.16], b: [0.34, 0.34], c: [0.66, 0.34] },
            IconPrimitive::Segment { a: [0.22, 0.58], b: [0.22, 0.80], width: w },
            IconPrimitive::Segment { a: [0.22, 0.80], b: [0.78, 0.80], width: w },
            IconPrimitive::Segment { a: [0.78, 0.80], b: [0.78, 0.58], width: w },
        ],
        IconId::Print => vec![
            IconPrimitive::Segment { a: [0.32, 0.20], b: [0.68, 0.20], width: w },
            IconPrimitive::Segment { a: [0.32, 0.20], b: [0.32, 0.40], width: w },
            IconPrimitive::Segment { a: [0.68, 0.20], b: [0.68, 0.40], width: w },
            IconPrimitive::Segment { a: [0.18, 0.40], b: [0.82, 0.40], width: w },
            IconPrimitive::Segment { a: [0.82, 0.40], b: [0.82, 0.68], width: w },
            IconPrimitive::Segment { a: [0.18, 0.40], b: [0.18, 0.68], width: w },
            IconPrimitive::Segment { a: [0.32, 0.62], b: [0.68, 0.62], width: w },
            IconPrimitive::Segment { a: [0.32, 0.62], b: [0.32, 0.82], width: w },
            IconPrimitive::Segment { a: [0.68, 0.62], b: [0.68, 0.82], width: w },
            IconPrimitive::Segment { a: [0.32, 0.82], b: [0.68, 0.82], width: w },
        ],
        IconId::Help => vec![
            IconPrimitive::ArcStroke { center: [0.50, 0.38], radius: 0.16, start_deg: 180.0, end_deg: 410.0, width: w },
            IconPrimitive::Segment { a: [0.58, 0.50], b: [0.50, 0.62], width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.78], radius: 0.065 },
        ],
        other => studio_primitives(other, w),
    }
}

fn selection_square(min: f32, max: f32, width: f32) -> [IconPrimitive; 4] {
    let corners = [[min, min], [max, min], [max, max], [min, max]];
    std::array::from_fn(|i| IconPrimitive::Segment { a: corners[i], b: corners[(i + 1) % 4], width })
}

fn studio_primitives(icon: IconId, w: f32) -> Vec<IconPrimitive> {
    match icon {
        IconId::Home => vec![
            IconPrimitive::Segment { a: [0.16, 0.50], b: [0.50, 0.20], width: w },
            IconPrimitive::Segment { a: [0.50, 0.20], b: [0.84, 0.50], width: w },
            IconPrimitive::Segment { a: [0.26, 0.44], b: [0.26, 0.82], width: w },
            IconPrimitive::Segment { a: [0.26, 0.82], b: [0.74, 0.82], width: w },
            IconPrimitive::Segment { a: [0.74, 0.82], b: [0.74, 0.44], width: w },
        ],
        IconId::NewFile => vec![
            IconPrimitive::Segment { a: [0.24, 0.16], b: [0.60, 0.16], width: w },
            IconPrimitive::Segment { a: [0.60, 0.16], b: [0.76, 0.32], width: w },
            IconPrimitive::Segment { a: [0.76, 0.32], b: [0.76, 0.84], width: w },
            IconPrimitive::Segment { a: [0.76, 0.84], b: [0.24, 0.84], width: w },
            IconPrimitive::Segment { a: [0.24, 0.84], b: [0.24, 0.16], width: w },
            IconPrimitive::Segment { a: [0.50, 0.44], b: [0.50, 0.68], width: 0.085 },
            IconPrimitive::Segment { a: [0.38, 0.56], b: [0.62, 0.56], width: 0.085 },
        ],
        IconId::Save => vec![
            IconPrimitive::Segment { a: [0.20, 0.18], b: [0.70, 0.18], width: w },
            IconPrimitive::Segment { a: [0.70, 0.18], b: [0.82, 0.30], width: w },
            IconPrimitive::Segment { a: [0.82, 0.30], b: [0.82, 0.82], width: w },
            IconPrimitive::Segment { a: [0.82, 0.82], b: [0.18, 0.82], width: w },
            IconPrimitive::Segment { a: [0.18, 0.82], b: [0.18, 0.18], width: w },
            IconPrimitive::Segment { a: [0.32, 0.54], b: [0.68, 0.54], width: 0.08 },
            IconPrimitive::Segment { a: [0.32, 0.54], b: [0.32, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.68, 0.54], b: [0.68, 0.82], width: 0.08 },
        ],
        IconId::Undo => vec![
            IconPrimitive::ArcStroke { center: [0.54, 0.56], radius: 0.27, start_deg: 200.0, end_deg: 430.0, width: w },
            IconPrimitive::TriangleFill { a: [0.18, 0.44], b: [0.34, 0.24], c: [0.38, 0.50] },
        ],
        IconId::Redo => vec![
            IconPrimitive::ArcStroke { center: [0.46, 0.56], radius: 0.27, start_deg: 110.0, end_deg: 340.0, width: w },
            IconPrimitive::TriangleFill { a: [0.82, 0.44], b: [0.66, 0.24], c: [0.62, 0.50] },
        ],
        IconId::Move => vec![
            IconPrimitive::Segment { a: [0.50, 0.18], b: [0.50, 0.82], width: 0.085 },
            IconPrimitive::Segment { a: [0.18, 0.50], b: [0.82, 0.50], width: 0.085 },
            IconPrimitive::TriangleFill { a: [0.50, 0.10], b: [0.38, 0.26], c: [0.62, 0.26] },
            IconPrimitive::TriangleFill { a: [0.50, 0.90], b: [0.38, 0.74], c: [0.62, 0.74] },
            IconPrimitive::TriangleFill { a: [0.10, 0.50], b: [0.26, 0.38], c: [0.26, 0.62] },
            IconPrimitive::TriangleFill { a: [0.90, 0.50], b: [0.74, 0.38], c: [0.74, 0.62] },
        ],
        IconId::PathSelect => vec![
            IconPrimitive::TriangleFill { a: [0.24, 0.14], b: [0.24, 0.74], c: [0.70, 0.48] },
            IconPrimitive::Segment { a: [0.44, 0.52], b: [0.64, 0.86], width: 0.10 },
        ],
        IconId::SelectReplace => selection_square(0.25, 0.75, w).to_vec(),
        IconId::SelectAdd | IconId::SelectSubtract | IconId::SelectIntersect => {
            let mut primitives = selection_square(0.16, 0.60, w).to_vec();
            primitives.extend(selection_square(0.38, 0.84, w));
            if icon == IconId::SelectIntersect {
                primitives.push(IconPrimitive::CircleFill { center: [0.49, 0.49], radius: 0.095 });
            } else {
                primitives.push(IconPrimitive::Segment { a: [0.54, 0.67], b: [0.76, 0.67], width: w });
                if icon == IconId::SelectAdd {
                    primitives.push(IconPrimitive::Segment { a: [0.65, 0.56], b: [0.65, 0.78], width: w });
                }
            }
            primitives
        }
        IconId::Marquee => vec![
            IconPrimitive::Segment { a: [0.20, 0.20], b: [0.44, 0.20], width: w },
            IconPrimitive::Segment { a: [0.58, 0.20], b: [0.80, 0.20], width: w },
            IconPrimitive::Segment { a: [0.80, 0.20], b: [0.80, 0.44], width: w },
            IconPrimitive::Segment { a: [0.80, 0.58], b: [0.80, 0.80], width: w },
            IconPrimitive::Segment { a: [0.20, 0.80], b: [0.44, 0.80], width: w },
            IconPrimitive::Segment { a: [0.58, 0.80], b: [0.80, 0.80], width: w },
            IconPrimitive::Segment { a: [0.20, 0.20], b: [0.20, 0.44], width: w },
            IconPrimitive::Segment { a: [0.20, 0.58], b: [0.20, 0.80], width: w },
        ],
        IconId::LassoMagnetic => vec![
            IconPrimitive::ArcStroke { center: [0.5, 0.46], radius: 0.27, start_deg: 0.0, end_deg: 180.0, width: w },
            IconPrimitive::Segment { a: [0.23, 0.46], b: [0.23, 0.20], width: w },
            IconPrimitive::Segment { a: [0.77, 0.46], b: [0.77, 0.20], width: w },
            IconPrimitive::Segment { a: [0.50, 0.73], b: [0.40, 0.88], width: w },
        ],
        IconId::DirectSelect => vec![
            // Hollow white-arrow outline matching Photoshop Direct Selection Tool.
            IconPrimitive::Segment { a: [0.26, 0.16], b: [0.26, 0.82], width: w },
            IconPrimitive::Segment { a: [0.26, 0.16], b: [0.76, 0.62], width: w },
            IconPrimitive::Segment { a: [0.76, 0.62], b: [0.47, 0.62], width: w },
            IconPrimitive::Segment { a: [0.47, 0.62], b: [0.26, 0.82], width: w },
        ],
        IconId::AddAnchor => vec![
            IconPrimitive::Segment { a: [0.18, 0.74], b: [0.54, 0.20], width: w },
            IconPrimitive::Segment { a: [0.54, 0.20], b: [0.70, 0.46], width: w },
            IconPrimitive::Segment { a: [0.18, 0.74], b: [0.50, 0.64], width: w },
            IconPrimitive::Segment { a: [0.64, 0.74], b: [0.90, 0.74], width: 0.085 },
            IconPrimitive::Segment { a: [0.77, 0.61], b: [0.77, 0.87], width: 0.085 },
        ],
        IconId::DeleteAnchor => vec![
            IconPrimitive::Segment { a: [0.18, 0.74], b: [0.54, 0.20], width: w },
            IconPrimitive::Segment { a: [0.54, 0.20], b: [0.70, 0.46], width: w },
            IconPrimitive::Segment { a: [0.18, 0.74], b: [0.50, 0.64], width: w },
            IconPrimitive::Segment { a: [0.62, 0.74], b: [0.90, 0.74], width: 0.09 },
        ],
        IconId::ConvertPoint => vec![
            IconPrimitive::Segment { a: [0.22, 0.82], b: [0.50, 0.22], width: 0.105 },
            IconPrimitive::Segment { a: [0.50, 0.22], b: [0.78, 0.82], width: 0.105 },
        ],
        IconId::Lasso => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.43], radius: 0.26, width: w },
            IconPrimitive::Segment { a: [0.48, 0.69], b: [0.36, 0.86], width: w },
            IconPrimitive::CircleFill { center: [0.36, 0.86], radius: 0.06 },
        ],
        IconId::Wand => vec![
            IconPrimitive::Segment { a: [0.22, 0.78], b: [0.66, 0.34], width: 0.11 },
            IconPrimitive::Segment { a: [0.72, 0.14], b: [0.72, 0.30], width: 0.075 },
            IconPrimitive::Segment { a: [0.64, 0.22], b: [0.80, 0.22], width: 0.075 },
            IconPrimitive::CircleFill { center: [0.84, 0.40], radius: 0.055 },
        ],
        IconId::Crop => vec![
            IconPrimitive::Segment { a: [0.30, 0.16], b: [0.30, 0.70], width: w },
            IconPrimitive::Segment { a: [0.30, 0.70], b: [0.84, 0.70], width: w },
            IconPrimitive::Segment { a: [0.16, 0.30], b: [0.70, 0.30], width: w },
            IconPrimitive::Segment { a: [0.70, 0.30], b: [0.70, 0.84], width: w },
        ],
        IconId::Eyedropper => vec![
            IconPrimitive::Segment { a: [0.22, 0.78], b: [0.58, 0.42], width: 0.10 },
            IconPrimitive::Segment { a: [0.50, 0.34], b: [0.70, 0.54], width: w },
            IconPrimitive::CircleFill { center: [0.72, 0.28], radius: 0.11 },
        ],
        IconId::Healing => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.28, width: w },
            IconPrimitive::Segment { a: [0.38, 0.50], b: [0.62, 0.50], width: 0.08 },
            IconPrimitive::Segment { a: [0.50, 0.38], b: [0.50, 0.62], width: 0.08 },
        ],
        IconId::Brush => vec![
            IconPrimitive::Segment { a: [0.34, 0.66], b: [0.78, 0.22], width: 0.12 },
            IconPrimitive::TriangleFill { a: [0.18, 0.82], b: [0.26, 0.56], c: [0.44, 0.74] },
        ],
        IconId::Pencil => vec![
            IconPrimitive::Segment { a: [0.32, 0.68], b: [0.74, 0.26], width: 0.10 },
            IconPrimitive::TriangleFill { a: [0.20, 0.80], b: [0.26, 0.60], c: [0.40, 0.74] },
        ],
        IconId::Eraser => vec![
            IconPrimitive::Segment { a: [0.22, 0.66], b: [0.56, 0.32], width: 0.18 },
            IconPrimitive::Segment { a: [0.20, 0.80], b: [0.80, 0.80], width: w },
        ],
        IconId::Fill => vec![
            IconPrimitive::Segment { a: [0.26, 0.48], b: [0.54, 0.20], width: 0.13 },
            IconPrimitive::Segment { a: [0.26, 0.48], b: [0.54, 0.74], width: 0.13 },
            IconPrimitive::CircleFill { center: [0.76, 0.66], radius: 0.10 },
        ],
        IconId::Gradient => vec![
            IconPrimitive::Segment { a: [0.20, 0.24], b: [0.80, 0.24], width: w },
            IconPrimitive::Segment { a: [0.80, 0.24], b: [0.80, 0.76], width: w },
            IconPrimitive::Segment { a: [0.80, 0.76], b: [0.20, 0.76], width: w },
            IconPrimitive::Segment { a: [0.20, 0.76], b: [0.20, 0.24], width: w },
            IconPrimitive::Segment { a: [0.22, 0.74], b: [0.78, 0.26], width: 0.085 },
        ],
        IconId::CloneStamp => vec![
            IconPrimitive::CircleFill { center: [0.50, 0.30], radius: 0.14 },
            IconPrimitive::Segment { a: [0.50, 0.38], b: [0.50, 0.64], width: 0.12 },
            IconPrimitive::Segment { a: [0.22, 0.74], b: [0.78, 0.74], width: 0.13 },
        ],
        IconId::Blur => vec![
            IconPrimitive::TriangleFill { a: [0.50, 0.16], b: [0.28, 0.56], c: [0.72, 0.56] },
            IconPrimitive::CircleFill { center: [0.50, 0.60], radius: 0.22 },
        ],
        IconId::Dodge => vec![
            IconPrimitive::CircleFill { center: [0.36, 0.36], radius: 0.14 },
            IconPrimitive::Segment { a: [0.44, 0.44], b: [0.80, 0.80], width: 0.11 },
        ],
        IconId::Pen => vec![
            IconPrimitive::TriangleFill { a: [0.50, 0.16], b: [0.24, 0.56], c: [0.76, 0.56] },
            IconPrimitive::Segment { a: [0.32, 0.56], b: [0.36, 0.82], width: w },
            IconPrimitive::Segment { a: [0.68, 0.56], b: [0.64, 0.82], width: w },
            IconPrimitive::Segment { a: [0.36, 0.82], b: [0.64, 0.82], width: w },
        ],
        IconId::Text => vec![
            IconPrimitive::Segment { a: [0.22, 0.22], b: [0.78, 0.22], width: 0.11 },
            IconPrimitive::Segment { a: [0.50, 0.22], b: [0.50, 0.80], width: 0.11 },
            IconPrimitive::Segment { a: [0.36, 0.80], b: [0.64, 0.80], width: 0.09 },
        ],
        IconId::Shape => vec![
            IconPrimitive::Segment { a: [0.20, 0.26], b: [0.64, 0.26], width: w },
            IconPrimitive::Segment { a: [0.64, 0.26], b: [0.64, 0.70], width: w },
            IconPrimitive::Segment { a: [0.64, 0.70], b: [0.20, 0.70], width: w },
            IconPrimitive::Segment { a: [0.20, 0.70], b: [0.20, 0.26], width: w },
            IconPrimitive::CircleFill { center: [0.68, 0.68], radius: 0.16 },
        ],
        IconId::Hand => vec![
            IconPrimitive::Segment { a: [0.34, 0.22], b: [0.34, 0.56], width: 0.08 },
            IconPrimitive::Segment { a: [0.50, 0.16], b: [0.50, 0.56], width: 0.08 },
            IconPrimitive::Segment { a: [0.66, 0.22], b: [0.66, 0.56], width: 0.08 },
            IconPrimitive::CircleFill { center: [0.50, 0.64], radius: 0.20 },
        ],
        IconId::RotateView => vec![
            IconPrimitive::ArcStroke { center: [0.50, 0.50], radius: 0.30, start_deg: 20.0, end_deg: 290.0, width: w },
            IconPrimitive::TriangleFill { a: [0.78, 0.44], b: [0.60, 0.28], c: [0.84, 0.22] },
        ],
        IconId::Layers => vec![
            IconPrimitive::TriangleFill { a: [0.50, 0.16], b: [0.16, 0.36], c: [0.84, 0.36] },
            IconPrimitive::Segment { a: [0.20, 0.54], b: [0.80, 0.54], width: 0.09 },
            IconPrimitive::Segment { a: [0.20, 0.74], b: [0.80, 0.74], width: 0.09 },
        ],
        IconId::Channels => vec![
            IconPrimitive::CircleStroke { center: [0.42, 0.44], radius: 0.20, width: w },
            IconPrimitive::CircleStroke { center: [0.58, 0.56], radius: 0.20, width: w },
        ],
        IconId::Paths => vec![
            IconPrimitive::Segment { a: [0.22, 0.76], b: [0.78, 0.24], width: w },
            IconPrimitive::CircleFill { center: [0.22, 0.76], radius: 0.09 },
            IconPrimitive::CircleFill { center: [0.78, 0.24], radius: 0.09 },
        ],
        IconId::ColorPalette | IconId::Brushes => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.30, width: 0.10 },
            IconPrimitive::CircleFill { center: [0.38, 0.42], radius: 0.06 },
            IconPrimitive::CircleFill { center: [0.60, 0.40], radius: 0.06 },
            IconPrimitive::CircleFill { center: [0.62, 0.62], radius: 0.07 },
        ],
        IconId::Swatches => vec![
            IconPrimitive::CircleFill { center: [0.32, 0.32], radius: 0.12 },
            IconPrimitive::CircleFill { center: [0.68, 0.32], radius: 0.12 },
            IconPrimitive::CircleFill { center: [0.32, 0.68], radius: 0.12 },
            IconPrimitive::CircleFill { center: [0.68, 0.68], radius: 0.12 },
        ],
        IconId::Properties => vec![
            IconPrimitive::Segment { a: [0.20, 0.30], b: [0.80, 0.30], width: 0.085 },
            IconPrimitive::CircleFill { center: [0.38, 0.30], radius: 0.09 },
            IconPrimitive::Segment { a: [0.20, 0.54], b: [0.80, 0.54], width: 0.085 },
            IconPrimitive::CircleFill { center: [0.66, 0.54], radius: 0.09 },
            IconPrimitive::Segment { a: [0.20, 0.76], b: [0.80, 0.76], width: 0.085 },
            IconPrimitive::CircleFill { center: [0.46, 0.76], radius: 0.09 },
        ],
        IconId::Adjustments => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.29, width: w },
            IconPrimitive::TriangleFill { a: [0.50, 0.22], b: [0.50, 0.78], c: [0.76, 0.50] },
        ],
        IconId::Navigator => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.30, width: w },
            IconPrimitive::TriangleFill { a: [0.50, 0.26], b: [0.42, 0.50], c: [0.58, 0.50] },
        ],
        IconId::Histogram => vec![
            IconPrimitive::Segment { a: [0.22, 0.78], b: [0.22, 0.54], width: 0.11 },
            IconPrimitive::Segment { a: [0.42, 0.78], b: [0.42, 0.30], width: 0.11 },
            IconPrimitive::Segment { a: [0.62, 0.78], b: [0.62, 0.42], width: 0.11 },
            IconPrimitive::Segment { a: [0.80, 0.78], b: [0.80, 0.24], width: 0.11 },
        ],
        IconId::History => vec![
            IconPrimitive::ArcStroke { center: [0.50, 0.50], radius: 0.29, start_deg: 40.0, end_deg: 330.0, width: w },
            IconPrimitive::Segment { a: [0.50, 0.34], b: [0.50, 0.52], width: 0.08 },
            IconPrimitive::Segment { a: [0.50, 0.52], b: [0.64, 0.60], width: 0.08 },
        ],
        IconId::ColumnsToggle => vec![
            IconPrimitive::Segment { a: [0.42, 0.26], b: [0.24, 0.50], width: 0.09 },
            IconPrimitive::Segment { a: [0.24, 0.50], b: [0.42, 0.74], width: 0.09 },
            IconPrimitive::Segment { a: [0.74, 0.26], b: [0.56, 0.50], width: 0.09 },
            IconPrimitive::Segment { a: [0.56, 0.50], b: [0.74, 0.74], width: 0.09 },
        ],
        IconId::Swap => vec![
            IconPrimitive::Segment { a: [0.24, 0.34], b: [0.74, 0.34], width: 0.09 },
            IconPrimitive::TriangleFill { a: [0.82, 0.34], b: [0.64, 0.20], c: [0.64, 0.48] },
            IconPrimitive::Segment { a: [0.26, 0.66], b: [0.76, 0.66], width: 0.09 },
            IconPrimitive::TriangleFill { a: [0.18, 0.66], b: [0.36, 0.52], c: [0.36, 0.80] },
        ],
        IconId::ResetColors => vec![
            IconPrimitive::Segment { a: [0.22, 0.22], b: [0.54, 0.22], width: 0.14 },
            IconPrimitive::Segment { a: [0.46, 0.58], b: [0.78, 0.58], width: 0.14 },
        ],
        IconId::QuickMask => vec![
            IconPrimitive::Segment { a: [0.20, 0.22], b: [0.80, 0.22], width: w },
            IconPrimitive::Segment { a: [0.80, 0.22], b: [0.80, 0.78], width: w },
            IconPrimitive::Segment { a: [0.80, 0.78], b: [0.20, 0.78], width: w },
            IconPrimitive::Segment { a: [0.20, 0.78], b: [0.20, 0.22], width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.50], radius: 0.17 },
        ],
        IconId::ScreenMode => vec![
            IconPrimitive::Segment { a: [0.18, 0.24], b: [0.82, 0.24], width: w },
            IconPrimitive::Segment { a: [0.82, 0.24], b: [0.82, 0.76], width: w },
            IconPrimitive::Segment { a: [0.82, 0.76], b: [0.18, 0.76], width: w },
            IconPrimitive::Segment { a: [0.18, 0.76], b: [0.18, 0.24], width: w },
            IconPrimitive::Segment { a: [0.34, 0.40], b: [0.66, 0.40], width: 0.075 },
        ],
        IconId::Menu => vec![
            IconPrimitive::Segment { a: [0.20, 0.28], b: [0.80, 0.28], width: 0.078 },
            IconPrimitive::Segment { a: [0.20, 0.50], b: [0.80, 0.50], width: 0.078 },
            IconPrimitive::Segment { a: [0.20, 0.72], b: [0.80, 0.72], width: 0.078 },
        ],
        IconId::ChevronDown => vec![
            IconPrimitive::Segment { a: [0.22, 0.36], b: [0.50, 0.66], width: 0.11 },
            IconPrimitive::Segment { a: [0.50, 0.66], b: [0.78, 0.36], width: 0.11 },
        ],
        IconId::Eye => vec![
            IconPrimitive::ArcStroke { center: [0.50, 0.72], radius: 0.44, start_deg: 218.0, end_deg: 322.0, width: w },
            IconPrimitive::ArcStroke { center: [0.50, 0.28], radius: 0.44, start_deg: 38.0, end_deg: 142.0, width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.50], radius: 0.13 },
        ],
        IconId::EyeOff => vec![
            IconPrimitive::ArcStroke { center: [0.50, 0.72], radius: 0.44, start_deg: 218.0, end_deg: 322.0, width: w },
            IconPrimitive::ArcStroke { center: [0.50, 0.28], radius: 0.44, start_deg: 38.0, end_deg: 142.0, width: w },
            IconPrimitive::Segment { a: [0.20, 0.80], b: [0.80, 0.20], width: 0.10 },
        ],
        IconId::Lock => vec![
            IconPrimitive::ArcStroke { center: [0.50, 0.40], radius: 0.18, start_deg: 180.0, end_deg: 360.0, width: w },
            IconPrimitive::Segment { a: [0.32, 0.40], b: [0.32, 0.48], width: w },
            IconPrimitive::Segment { a: [0.68, 0.40], b: [0.68, 0.48], width: w },
            IconPrimitive::Segment { a: [0.24, 0.48], b: [0.76, 0.48], width: w },
            IconPrimitive::Segment { a: [0.76, 0.48], b: [0.76, 0.82], width: w },
            IconPrimitive::Segment { a: [0.76, 0.82], b: [0.24, 0.82], width: w },
            IconPrimitive::Segment { a: [0.24, 0.82], b: [0.24, 0.48], width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.64], radius: 0.07 },
        ],
        IconId::LockAlpha => vec![
            IconPrimitive::Segment { a: [0.20, 0.20], b: [0.46, 0.20], width: 0.22 },
            IconPrimitive::Segment { a: [0.54, 0.48], b: [0.80, 0.48], width: 0.22 },
            IconPrimitive::Segment { a: [0.20, 0.76], b: [0.46, 0.76], width: 0.22 },
            IconPrimitive::Segment { a: [0.18, 0.18], b: [0.82, 0.18], width: 0.06 },
            IconPrimitive::Segment { a: [0.82, 0.18], b: [0.82, 0.82], width: 0.06 },
            IconPrimitive::Segment { a: [0.82, 0.82], b: [0.18, 0.82], width: 0.06 },
            IconPrimitive::Segment { a: [0.18, 0.82], b: [0.18, 0.18], width: 0.06 },
        ],
        IconId::Folder => vec![
            IconPrimitive::Segment { a: [0.16, 0.26], b: [0.44, 0.26], width: w },
            IconPrimitive::Segment { a: [0.44, 0.26], b: [0.54, 0.36], width: w },
            IconPrimitive::Segment { a: [0.54, 0.36], b: [0.84, 0.36], width: w },
            IconPrimitive::Segment { a: [0.84, 0.36], b: [0.84, 0.78], width: w },
            IconPrimitive::Segment { a: [0.84, 0.78], b: [0.16, 0.78], width: w },
            IconPrimitive::Segment { a: [0.16, 0.78], b: [0.16, 0.26], width: w },
        ],
        IconId::FolderOpen => vec![
            IconPrimitive::Segment { a: [0.16, 0.24], b: [0.42, 0.24], width: w },
            IconPrimitive::Segment { a: [0.42, 0.24], b: [0.52, 0.34], width: w },
            IconPrimitive::Segment { a: [0.52, 0.34], b: [0.80, 0.34], width: w },
            IconPrimitive::Segment { a: [0.16, 0.24], b: [0.16, 0.76], width: w },
            IconPrimitive::Segment { a: [0.16, 0.76], b: [0.28, 0.48], width: w },
            IconPrimitive::Segment { a: [0.28, 0.48], b: [0.88, 0.48], width: w },
            IconPrimitive::Segment { a: [0.88, 0.48], b: [0.76, 0.76], width: w },
            IconPrimitive::Segment { a: [0.76, 0.76], b: [0.16, 0.76], width: w },
        ],
        IconId::LayerMask => vec![
            IconPrimitive::Segment { a: [0.18, 0.22], b: [0.82, 0.22], width: w },
            IconPrimitive::Segment { a: [0.82, 0.22], b: [0.82, 0.78], width: w },
            IconPrimitive::Segment { a: [0.82, 0.78], b: [0.18, 0.78], width: w },
            IconPrimitive::Segment { a: [0.18, 0.78], b: [0.18, 0.22], width: w },
            IconPrimitive::CircleFill { center: [0.50, 0.50], radius: 0.16 },
        ],
        IconId::ClippingMask => vec![
            IconPrimitive::Segment { a: [0.26, 0.20], b: [0.26, 0.62], width: 0.095 },
            IconPrimitive::Segment { a: [0.26, 0.62], b: [0.70, 0.62], width: 0.095 },
            IconPrimitive::TriangleFill { a: [0.82, 0.62], b: [0.60, 0.46], c: [0.60, 0.78] },
        ],
        IconId::Effects => vec![
            // Stylized "fx" mark from clean geometric strokes
            IconPrimitive::Segment { a: [0.28, 0.24], b: [0.28, 0.78], width: 0.09 },
            IconPrimitive::Segment { a: [0.28, 0.24], b: [0.46, 0.24], width: 0.09 },
            IconPrimitive::Segment { a: [0.20, 0.48], b: [0.42, 0.48], width: 0.085 },
            IconPrimitive::Segment { a: [0.54, 0.44], b: [0.82, 0.78], width: 0.09 },
            IconPrimitive::Segment { a: [0.82, 0.44], b: [0.54, 0.78], width: 0.09 },
        ],
        IconId::ArrowUp => vec![
            IconPrimitive::Segment { a: [0.50, 0.80], b: [0.50, 0.26], width: 0.10 },
            IconPrimitive::TriangleFill { a: [0.50, 0.16], b: [0.26, 0.42], c: [0.74, 0.42] },
        ],
        IconId::ArrowDown => vec![
            IconPrimitive::Segment { a: [0.50, 0.20], b: [0.50, 0.74], width: 0.10 },
            IconPrimitive::TriangleFill { a: [0.50, 0.84], b: [0.26, 0.58], c: [0.74, 0.58] },
        ],
        IconId::Search => vec![
            IconPrimitive::CircleStroke { center: [0.44, 0.44], radius: 0.24, width: w },
            IconPrimitive::Segment { a: [0.62, 0.62], b: [0.82, 0.82], width: 0.10 },
        ],
        IconId::MirrorHorizontal => vec![
            IconPrimitive::Segment { a: [0.50, 0.16], b: [0.50, 0.84], width: 0.08 },
            IconPrimitive::TriangleFill { a: [0.18, 0.50], b: [0.40, 0.26], c: [0.40, 0.74] },
            IconPrimitive::Segment { a: [0.60, 0.26], b: [0.82, 0.50], width: 0.08 },
            IconPrimitive::Segment { a: [0.82, 0.50], b: [0.60, 0.74], width: 0.08 },
            IconPrimitive::Segment { a: [0.60, 0.26], b: [0.60, 0.74], width: 0.08 },
        ],
        IconId::GroupAdd => vec![
            IconPrimitive::Segment { a: [0.16, 0.26], b: [0.42, 0.26], width: w },
            IconPrimitive::Segment { a: [0.42, 0.26], b: [0.52, 0.36], width: w },
            IconPrimitive::Segment { a: [0.52, 0.36], b: [0.84, 0.36], width: w },
            IconPrimitive::Segment { a: [0.84, 0.36], b: [0.84, 0.78], width: w },
            IconPrimitive::Segment { a: [0.84, 0.78], b: [0.16, 0.78], width: w },
            IconPrimitive::Segment { a: [0.16, 0.78], b: [0.16, 0.26], width: w },
            IconPrimitive::Segment { a: [0.50, 0.48], b: [0.50, 0.68], width: 0.08 },
            IconPrimitive::Segment { a: [0.40, 0.58], b: [0.60, 0.58], width: 0.08 },
        ],
        IconId::Ungroup => vec![
            IconPrimitive::Segment { a: [0.16, 0.26], b: [0.42, 0.26], width: w },
            IconPrimitive::Segment { a: [0.42, 0.26], b: [0.52, 0.36], width: w },
            IconPrimitive::Segment { a: [0.52, 0.36], b: [0.84, 0.36], width: w },
            IconPrimitive::Segment { a: [0.84, 0.36], b: [0.84, 0.78], width: w },
            IconPrimitive::Segment { a: [0.84, 0.78], b: [0.16, 0.78], width: w },
            IconPrimitive::Segment { a: [0.16, 0.78], b: [0.16, 0.26], width: w },
            IconPrimitive::Segment { a: [0.38, 0.58], b: [0.62, 0.58], width: 0.085 },
        ],
        IconId::Check => vec![
            IconPrimitive::Segment { a: [0.20, 0.54], b: [0.42, 0.76], width: 0.11 },
            IconPrimitive::Segment { a: [0.42, 0.76], b: [0.82, 0.26], width: 0.11 },
        ],
        IconId::MarqueeEllipse => vec![
            IconPrimitive::ArcStroke { center: [0.50, 0.50], radius: 0.30, start_deg: 15.0, end_deg: 75.0, width: w },
            IconPrimitive::ArcStroke { center: [0.50, 0.50], radius: 0.30, start_deg: 105.0, end_deg: 165.0, width: w },
            IconPrimitive::ArcStroke { center: [0.50, 0.50], radius: 0.30, start_deg: 195.0, end_deg: 255.0, width: w },
            IconPrimitive::ArcStroke { center: [0.50, 0.50], radius: 0.30, start_deg: 285.0, end_deg: 345.0, width: w },
        ],
        IconId::LassoPoly => vec![
            IconPrimitive::Segment { a: [0.22, 0.34], b: [0.62, 0.18], width: w },
            IconPrimitive::Segment { a: [0.62, 0.18], b: [0.80, 0.56], width: w },
            IconPrimitive::Segment { a: [0.80, 0.56], b: [0.48, 0.68], width: w },
            IconPrimitive::Segment { a: [0.48, 0.68], b: [0.22, 0.34], width: w },
            IconPrimitive::Segment { a: [0.48, 0.68], b: [0.34, 0.86], width: w },
            IconPrimitive::CircleFill { center: [0.34, 0.86], radius: 0.06 },
        ],
        IconId::Sharpen => vec![
            IconPrimitive::Segment { a: [0.50, 0.18], b: [0.20, 0.78], width: w },
            IconPrimitive::Segment { a: [0.20, 0.78], b: [0.80, 0.78], width: w },
            IconPrimitive::Segment { a: [0.80, 0.78], b: [0.50, 0.18], width: w },
        ],
        IconId::Smudge => vec![
            IconPrimitive::Segment { a: [0.34, 0.18], b: [0.34, 0.58], width: 0.12 },
            IconPrimitive::ArcStroke { center: [0.56, 0.58], radius: 0.22, start_deg: 180.0, end_deg: 360.0, width: w },
            IconPrimitive::Segment { a: [0.24, 0.80], b: [0.82, 0.80], width: 0.085 },
        ],
        IconId::Burn => vec![
            IconPrimitive::CircleStroke { center: [0.48, 0.52], radius: 0.28, width: w },
            IconPrimitive::ArcStroke {
                center: [0.54, 0.52],
                radius: 0.16,
                start_deg: 30.0,
                end_deg: 210.0,
                width: 0.10,
            },
        ],
        IconId::Sponge => vec![
            IconPrimitive::Segment { a: [0.22, 0.32], b: [0.78, 0.32], width: 0.10 },
            IconPrimitive::Segment { a: [0.78, 0.32], b: [0.78, 0.68], width: 0.10 },
            IconPrimitive::Segment { a: [0.78, 0.68], b: [0.22, 0.68], width: 0.10 },
            IconPrimitive::Segment { a: [0.22, 0.68], b: [0.22, 0.32], width: 0.10 },
            IconPrimitive::CircleFill { center: [0.36, 0.48], radius: 0.055 },
            IconPrimitive::CircleFill { center: [0.52, 0.54], radius: 0.055 },
            IconPrimitive::CircleFill { center: [0.64, 0.44], radius: 0.055 },
        ],
        IconId::FlyoutCorner => vec![IconPrimitive::TriangleFill { a: [0.92, 0.25], b: [0.92, 0.92], c: [0.25, 0.92] }],
        IconId::FreeTransform => vec![
            IconPrimitive::Segment { a: [0.20, 0.20], b: [0.80, 0.20], width: 0.08 },
            IconPrimitive::Segment { a: [0.80, 0.20], b: [0.80, 0.80], width: 0.08 },
            IconPrimitive::Segment { a: [0.80, 0.80], b: [0.20, 0.80], width: 0.08 },
            IconPrimitive::Segment { a: [0.20, 0.80], b: [0.20, 0.20], width: 0.08 },
            IconPrimitive::CircleFill { center: [0.20, 0.20], radius: 0.09 },
            IconPrimitive::CircleFill { center: [0.80, 0.20], radius: 0.09 },
            IconPrimitive::CircleFill { center: [0.80, 0.80], radius: 0.09 },
            IconPrimitive::CircleFill { center: [0.20, 0.80], radius: 0.09 },
        ],
        IconId::AlignLeft => vec![
            IconPrimitive::Segment { a: [0.18, 0.16], b: [0.18, 0.84], width: 0.10 },
            IconPrimitive::Segment { a: [0.32, 0.34], b: [0.82, 0.34], width: 0.16 },
            IconPrimitive::Segment { a: [0.32, 0.66], b: [0.64, 0.66], width: 0.16 },
        ],
        IconId::AlignCenterH => vec![
            IconPrimitive::Segment { a: [0.50, 0.14], b: [0.50, 0.86], width: 0.09 },
            IconPrimitive::Segment { a: [0.20, 0.34], b: [0.80, 0.34], width: 0.16 },
            IconPrimitive::Segment { a: [0.30, 0.66], b: [0.70, 0.66], width: 0.16 },
        ],
        IconId::AlignRight => vec![
            IconPrimitive::Segment { a: [0.82, 0.16], b: [0.82, 0.84], width: 0.10 },
            IconPrimitive::Segment { a: [0.18, 0.34], b: [0.68, 0.34], width: 0.16 },
            IconPrimitive::Segment { a: [0.36, 0.66], b: [0.68, 0.66], width: 0.16 },
        ],
        IconId::AlignTop => vec![
            IconPrimitive::Segment { a: [0.16, 0.18], b: [0.84, 0.18], width: 0.10 },
            IconPrimitive::Segment { a: [0.34, 0.32], b: [0.34, 0.82], width: 0.16 },
            IconPrimitive::Segment { a: [0.66, 0.32], b: [0.66, 0.64], width: 0.16 },
        ],
        IconId::AlignCenterV => vec![
            IconPrimitive::Segment { a: [0.14, 0.50], b: [0.86, 0.50], width: 0.09 },
            IconPrimitive::Segment { a: [0.34, 0.20], b: [0.34, 0.80], width: 0.16 },
            IconPrimitive::Segment { a: [0.66, 0.30], b: [0.66, 0.70], width: 0.16 },
        ],
        IconId::AlignBottom => vec![
            IconPrimitive::Segment { a: [0.16, 0.82], b: [0.84, 0.82], width: 0.10 },
            IconPrimitive::Segment { a: [0.34, 0.18], b: [0.34, 0.68], width: 0.16 },
            IconPrimitive::Segment { a: [0.66, 0.36], b: [0.66, 0.68], width: 0.16 },
        ],
        IconId::DistributeH => vec![
            IconPrimitive::Segment { a: [0.22, 0.18], b: [0.22, 0.82], width: 0.09 },
            IconPrimitive::Segment { a: [0.78, 0.18], b: [0.78, 0.82], width: 0.09 },
            IconPrimitive::Segment { a: [0.50, 0.30], b: [0.50, 0.70], width: 0.18 },
        ],
        IconId::DistributeV => vec![
            IconPrimitive::Segment { a: [0.18, 0.22], b: [0.82, 0.22], width: 0.09 },
            IconPrimitive::Segment { a: [0.18, 0.78], b: [0.82, 0.78], width: 0.09 },
            IconPrimitive::Segment { a: [0.30, 0.50], b: [0.70, 0.50], width: 0.18 },
        ],
        IconId::FlipV => vec![
            IconPrimitive::Segment { a: [0.16, 0.50], b: [0.84, 0.50], width: 0.08 },
            IconPrimitive::TriangleFill { a: [0.50, 0.18], b: [0.26, 0.40], c: [0.74, 0.40] },
            IconPrimitive::Segment { a: [0.26, 0.60], b: [0.50, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.50, 0.82], b: [0.74, 0.60], width: 0.08 },
            IconPrimitive::Segment { a: [0.26, 0.60], b: [0.74, 0.60], width: 0.08 },
        ],
        IconId::Plus => vec![
            IconPrimitive::Segment { a: [0.22, 0.50], b: [0.78, 0.50], width: 0.11 },
            IconPrimitive::Segment { a: [0.50, 0.22], b: [0.50, 0.78], width: 0.11 },
        ],
        IconId::Minus => vec![IconPrimitive::Segment { a: [0.22, 0.50], b: [0.78, 0.50], width: 0.11 }],
        IconId::TransformSkew => vec![
            IconPrimitive::Segment { a: [0.34, 0.22], b: [0.86, 0.22], width: 0.085 },
            IconPrimitive::Segment { a: [0.86, 0.22], b: [0.66, 0.78], width: 0.085 },
            IconPrimitive::Segment { a: [0.66, 0.78], b: [0.14, 0.78], width: 0.085 },
            IconPrimitive::Segment { a: [0.14, 0.78], b: [0.34, 0.22], width: 0.085 },
            IconPrimitive::Segment { a: [0.16, 0.22], b: [0.16, 0.36], width: 0.06 },
            IconPrimitive::Segment { a: [0.84, 0.64], b: [0.84, 0.78], width: 0.06 },
            IconPrimitive::CircleFill { center: [0.34, 0.22], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.86, 0.22], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.66, 0.78], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.14, 0.78], radius: 0.065 },
        ],
        IconId::TransformDistort => vec![
            IconPrimitive::Segment { a: [0.18, 0.16], b: [0.78, 0.28], width: 0.085 },
            IconPrimitive::Segment { a: [0.78, 0.28], b: [0.84, 0.84], width: 0.085 },
            IconPrimitive::Segment { a: [0.84, 0.84], b: [0.26, 0.70], width: 0.085 },
            IconPrimitive::Segment { a: [0.26, 0.70], b: [0.18, 0.16], width: 0.085 },
            IconPrimitive::CircleFill { center: [0.18, 0.16], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.78, 0.28], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.84, 0.84], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.26, 0.70], radius: 0.065 },
        ],
        IconId::TransformPerspective => vec![
            IconPrimitive::Segment { a: [0.34, 0.22], b: [0.66, 0.22], width: 0.085 },
            IconPrimitive::Segment { a: [0.66, 0.22], b: [0.86, 0.78], width: 0.085 },
            IconPrimitive::Segment { a: [0.86, 0.78], b: [0.14, 0.78], width: 0.085 },
            IconPrimitive::Segment { a: [0.14, 0.78], b: [0.34, 0.22], width: 0.085 },
            IconPrimitive::CircleFill { center: [0.34, 0.22], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.66, 0.22], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.86, 0.78], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.14, 0.78], radius: 0.065 },
        ],
        IconId::TransformWarp => vec![
            IconPrimitive::ArcStroke {
                center: [0.50, 0.75],
                radius: 0.55,
                start_deg: 235.0,
                end_deg: 305.0,
                width: 0.085,
            },
            IconPrimitive::ArcStroke {
                center: [0.50, 0.25],
                radius: 0.55,
                start_deg: 55.0,
                end_deg: 125.0,
                width: 0.085,
            },
            IconPrimitive::ArcStroke {
                center: [0.65, 0.50],
                radius: 0.507,
                start_deg: 156.0,
                end_deg: 204.0,
                width: 0.085,
            },
            IconPrimitive::ArcStroke {
                center: [0.35, 0.50],
                radius: 0.507,
                start_deg: 336.0,
                end_deg: 384.0,
                width: 0.085,
            },
            IconPrimitive::Segment { a: [0.15, 0.52], b: [0.38, 0.44], width: 0.065 },
            IconPrimitive::Segment { a: [0.38, 0.44], b: [0.62, 0.56], width: 0.065 },
            IconPrimitive::Segment { a: [0.62, 0.56], b: [0.85, 0.48], width: 0.065 },
            IconPrimitive::Segment { a: [0.50, 0.20], b: [0.45, 0.50], width: 0.065 },
            IconPrimitive::Segment { a: [0.45, 0.50], b: [0.50, 0.80], width: 0.065 },
        ],
        IconId::LinkChain => vec![
            IconPrimitive::ArcStroke {
                center: [0.32, 0.50],
                radius: 0.16,
                start_deg: 90.0,
                end_deg: 270.0,
                width: 0.09,
            },
            IconPrimitive::Segment { a: [0.32, 0.34], b: [0.44, 0.34], width: 0.09 },
            IconPrimitive::Segment { a: [0.32, 0.66], b: [0.44, 0.66], width: 0.09 },
            IconPrimitive::ArcStroke {
                center: [0.68, 0.50],
                radius: 0.16,
                start_deg: 270.0,
                end_deg: 450.0,
                width: 0.09,
            },
            IconPrimitive::Segment { a: [0.56, 0.34], b: [0.68, 0.34], width: 0.09 },
            IconPrimitive::Segment { a: [0.56, 0.66], b: [0.68, 0.66], width: 0.09 },
            IconPrimitive::Segment { a: [0.36, 0.50], b: [0.64, 0.50], width: 0.09 },
        ],
        IconId::AnchorGrid => vec![
            IconPrimitive::Segment { a: [0.22, 0.50], b: [0.78, 0.50], width: 0.05 },
            IconPrimitive::Segment { a: [0.50, 0.22], b: [0.50, 0.78], width: 0.05 },
            IconPrimitive::CircleFill { center: [0.22, 0.22], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.50, 0.22], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.78, 0.22], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.22, 0.50], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.78, 0.50], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.22, 0.78], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.50, 0.78], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.78, 0.78], radius: 0.065 },
            IconPrimitive::CircleFill { center: [0.50, 0.50], radius: 0.10 },
        ],
        IconId::TransformScale => vec![
            IconPrimitive::Segment { a: [0.18, 0.18], b: [0.82, 0.18], width: 0.08 },
            IconPrimitive::Segment { a: [0.82, 0.18], b: [0.82, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.18, 0.50], b: [0.50, 0.50], width: 0.08 },
            IconPrimitive::Segment { a: [0.50, 0.50], b: [0.50, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.50, 0.82], b: [0.18, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.18, 0.82], b: [0.18, 0.50], width: 0.08 },
            IconPrimitive::Segment { a: [0.54, 0.46], b: [0.70, 0.30], width: 0.08 },
            IconPrimitive::TriangleFill { a: [0.76, 0.24], b: [0.58, 0.26], c: [0.74, 0.42] },
        ],
        IconId::TransformRotate => vec![
            IconPrimitive::ArcStroke {
                center: [0.50, 0.52],
                radius: 0.28,
                start_deg: 65.0,
                end_deg: 330.0,
                width: 0.095,
            },
            IconPrimitive::TriangleFill { a: [0.80, 0.44], b: [0.60, 0.26], c: [0.84, 0.20] },
            IconPrimitive::CircleFill { center: [0.50, 0.52], radius: 0.075 },
        ],
        IconId::Cancel => vec![
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.32, width: 0.10 },
            IconPrimitive::Segment { a: [0.27, 0.27], b: [0.73, 0.73], width: 0.10 },
        ],
        IconId::GradientLinear => vec![
            IconPrimitive::Segment { a: [0.16, 0.18], b: [0.84, 0.18], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.18], b: [0.84, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.82], b: [0.16, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.16, 0.82], b: [0.16, 0.18], width: 0.08 },
            IconPrimitive::TriangleFill { a: [0.20, 0.22], b: [0.54, 0.22], c: [0.20, 0.78] },
            IconPrimitive::TriangleFill { a: [0.54, 0.22], b: [0.54, 0.78], c: [0.20, 0.78] },
        ],
        IconId::GradientRadial => vec![
            IconPrimitive::Segment { a: [0.16, 0.18], b: [0.84, 0.18], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.18], b: [0.84, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.82], b: [0.16, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.16, 0.82], b: [0.16, 0.18], width: 0.08 },
            IconPrimitive::CircleFill { center: [0.50, 0.50], radius: 0.14 },
            IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.25, width: 0.06 },
        ],
        IconId::GradientAngle => vec![
            IconPrimitive::Segment { a: [0.16, 0.18], b: [0.84, 0.18], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.18], b: [0.84, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.82], b: [0.16, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.16, 0.82], b: [0.16, 0.18], width: 0.08 },
            IconPrimitive::TriangleFill { a: [0.50, 0.50], b: [0.80, 0.22], c: [0.80, 0.50] },
            IconPrimitive::Segment { a: [0.50, 0.50], b: [0.80, 0.50], width: 0.08 },
        ],
        IconId::GradientReflected => vec![
            IconPrimitive::Segment { a: [0.16, 0.18], b: [0.84, 0.18], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.18], b: [0.84, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.82], b: [0.16, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.16, 0.82], b: [0.16, 0.18], width: 0.08 },
            IconPrimitive::TriangleFill { a: [0.40, 0.22], b: [0.60, 0.22], c: [0.40, 0.78] },
            IconPrimitive::TriangleFill { a: [0.60, 0.22], b: [0.60, 0.78], c: [0.40, 0.78] },
        ],
        IconId::GradientDiamond => vec![
            IconPrimitive::Segment { a: [0.16, 0.18], b: [0.84, 0.18], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.18], b: [0.84, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.84, 0.82], b: [0.16, 0.82], width: 0.08 },
            IconPrimitive::Segment { a: [0.16, 0.82], b: [0.16, 0.18], width: 0.08 },
            IconPrimitive::TriangleFill { a: [0.50, 0.26], b: [0.74, 0.50], c: [0.26, 0.50] },
            IconPrimitive::TriangleFill { a: [0.50, 0.74], b: [0.74, 0.50], c: [0.26, 0.50] },
        ],
        IconId::ViewSingle => vec![
            IconPrimitive::Segment { a: [0.22, 0.16], b: [0.78, 0.16], width: 0.08 },
            IconPrimitive::Segment { a: [0.78, 0.16], b: [0.78, 0.84], width: 0.08 },
            IconPrimitive::Segment { a: [0.78, 0.84], b: [0.22, 0.84], width: 0.08 },
            IconPrimitive::Segment { a: [0.22, 0.84], b: [0.22, 0.16], width: 0.08 },
        ],
        IconId::ViewDual => vec![
            IconPrimitive::Segment { a: [0.12, 0.20], b: [0.88, 0.20], width: 0.08 },
            IconPrimitive::Segment { a: [0.88, 0.20], b: [0.88, 0.80], width: 0.08 },
            IconPrimitive::Segment { a: [0.88, 0.80], b: [0.12, 0.80], width: 0.08 },
            IconPrimitive::Segment { a: [0.12, 0.80], b: [0.12, 0.20], width: 0.08 },
            IconPrimitive::Segment { a: [0.50, 0.20], b: [0.50, 0.80], width: 0.08 },
        ],
        IconId::ViewManhwa => vec![
            IconPrimitive::Segment { a: [0.22, 0.14], b: [0.78, 0.14], width: 0.08 },
            IconPrimitive::Segment { a: [0.78, 0.14], b: [0.78, 0.44], width: 0.08 },
            IconPrimitive::Segment { a: [0.78, 0.44], b: [0.22, 0.44], width: 0.08 },
            IconPrimitive::Segment { a: [0.22, 0.44], b: [0.22, 0.14], width: 0.08 },
            IconPrimitive::Segment { a: [0.22, 0.56], b: [0.78, 0.56], width: 0.08 },
            IconPrimitive::Segment { a: [0.78, 0.56], b: [0.78, 0.86], width: 0.08 },
            IconPrimitive::Segment { a: [0.78, 0.86], b: [0.22, 0.86], width: 0.08 },
            IconPrimitive::Segment { a: [0.22, 0.86], b: [0.22, 0.56], width: 0.08 },
        ],
        IconId::Translate => vec![
            // Left glyph ("A" / Latin)
            IconPrimitive::Segment { a: [0.18, 0.78], b: [0.34, 0.24], width: 0.08 },
            IconPrimitive::Segment { a: [0.34, 0.24], b: [0.50, 0.78], width: 0.08 },
            IconPrimitive::Segment { a: [0.23, 0.58], b: [0.45, 0.58], width: 0.075 },
            // Right glyph (CJK/translation bar)
            IconPrimitive::Segment { a: [0.56, 0.30], b: [0.86, 0.30], width: 0.08 },
            IconPrimitive::Segment { a: [0.71, 0.20], b: [0.71, 0.30], width: 0.08 },
            IconPrimitive::Segment { a: [0.60, 0.32], b: [0.82, 0.76], width: 0.08 },
            IconPrimitive::Segment { a: [0.82, 0.32], b: [0.58, 0.76], width: 0.08 },
        ],
        _ => vec![IconPrimitive::CircleStroke { center: [0.50, 0.50], radius: 0.26, width: w }],
    }
}

/// Rasterizes `icon` into tight RGBA8 bytes (`size_px * size_px * 4`) using 4x4 subpixel supersampling.
pub fn rasterize_icon_rgba(icon: IconId, size_px: u32, color: Rgba8) -> Vec<u8> {
    let size = size_px.max(4) as usize;
    let prims = icon_primitives(icon);
    let mut out = vec![0u8; size * size * 4];
    let inv = 1.0 / size as f32;
    let base_alpha = color.a as f32 / 255.0;

    for py in 0..size {
        for px in 0..size {
            let mut hits = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = (px as f32 + (sx as f32 + 0.5) * 0.25) * inv;
                    let v = (py as f32 + (sy as f32 + 0.5) * 0.25) * inv;
                    if prims.iter().any(|p| hit_primitive(*p, u, v)) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let cov = (hits as f32 / 16.0) * base_alpha;
                let idx = (py * size + px) * 4;
                out[idx] = color.r;
                out[idx + 1] = color.g;
                out[idx + 2] = color.b;
                out[idx + 3] = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn hit_primitive(prim: IconPrimitive, u: f32, v: f32) -> bool {
    match prim {
        IconPrimitive::Segment { a, b, width } => dist_to_segment([u, v], a, b) <= width * 0.5,
        IconPrimitive::CircleStroke { center, radius, width } => {
            let dx = u - center[0];
            let dy = v - center[1];
            ((dx * dx + dy * dy).sqrt() - radius).abs() <= width * 0.5
        }
        IconPrimitive::CircleFill { center, radius } => {
            let dx = u - center[0];
            let dy = v - center[1];
            dx * dx + dy * dy <= radius * radius
        }
        IconPrimitive::ArcStroke { center, radius, start_deg, end_deg, width } => {
            let dx = u - center[0];
            let dy = v - center[1];
            if ((dx * dx + dy * dy).sqrt() - radius).abs() > width * 0.5 {
                return false;
            }
            let ang = dy.atan2(dx).rem_euclid(TAU).to_degrees();
            let s = start_deg.rem_euclid(360.0);
            let span = (end_deg - start_deg).clamp(0.0, 360.0);
            let rel = (ang - s).rem_euclid(360.0);
            rel <= span
        }
        IconPrimitive::TriangleFill { a, b, c } => point_in_triangle([u, v], a, b, c),
    }
}

fn dist_to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let apx = p[0] - a[0];
    let apy = p[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq <= 1e-8 { 0.0 } else { ((apx * abx + apy * aby) / len_sq).clamp(0.0, 1.0) };
    let dx = p[0] - (a[0] + abx * t);
    let dy = p[1] - (a[1] + aby * t);
    (dx * dx + dy * dy).sqrt()
}

fn point_in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let c1 = cross(a, b, p);
    let c2 = cross(b, c, p);
    let c3 = cross(c, a, p);
    (c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0) || (c1 <= 0.0 && c2 <= 0.0 && c3 <= 0.0)
}

fn cross(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
