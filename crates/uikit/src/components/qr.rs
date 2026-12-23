use std::borrow::Cow;

use freya::engine::prelude::{Paint, PaintStyle, Rect as SkRect};
use freya::prelude::*;
use qrcode::{EcLevel, QrCode as Matrix};

use super::navigation::Logo;
use crate::theme::Appearance;
use crate::tokens::{Brand, Space, TextRole, TextRoleExt};

/// Modules of `content` at high error correction, row by row, `true` for
/// dark. `None` when the content is too long for a QR code.
fn modules(content: &str) -> Option<(usize, Vec<bool>)> {
    let code = Matrix::with_error_correction_level(content, EcLevel::H).ok()?;
    let dark = code
        .to_colors()
        .into_iter()
        .map(|color| color == qrcode::Color::Dark)
        .collect();
    Some((code.width(), dark))
}

/// QR code of a share link (R5).
///
/// Carbón modules on a chalk tile in both appearances (scanners need dark
/// on light), the Myos symbol in the middle, and an optional caption.
///
/// High error correction keeps the code readable under the symbol.
#[derive(Clone, PartialEq)]
pub struct QrCode {
    content: Cow<'static, str>,
    caption: Option<Cow<'static, str>>,
    size: f32,
    name: Cow<'static, str>,
}

impl QrCode {
    /// Code for `content`, announced as `name` ("Código QR de la rutina").
    #[must_use]
    pub fn new(content: impl Into<Cow<'static, str>>, name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            content: content.into(),
            caption: None,
            size: 200.,
            name: name.into(),
        }
    }

    /// Text under the tile ("Que lo escaneen con la cámara o con Myos.").
    #[must_use]
    pub fn caption(mut self, caption: impl Into<Cow<'static, str>>) -> Self {
        self.caption = Some(caption.into());
        self
    }

    /// Tile side (default 200).
    #[must_use]
    pub const fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl Component for QrCode {
    fn render(&self) -> impl IntoElement {
        let palette = crate::theme::use_theme().palette;
        let size = self.size;
        let quiet = size * 0.07;
        let matrix = use_memo({
            let content = self.content.to_string();
            move || modules(&content)
        });
        let matrix = matrix.read().clone();
        let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, .. } = &ctx.target else {
                return;
            };
            let Some((width, dark)) = &matrix else {
                return;
            };
            #[expect(
                clippy::cast_precision_loss,
                reason = "a QR code is at most 177 modules wide"
            )]
            let module = quiet.mul_add(-2., size) / *width as f32;
            let mut paint = Paint::default();
            paint.set_anti_alias(false);
            paint.set_style(PaintStyle::Fill);
            paint.set_color(Brand::CARBON);
            for (index, is_dark) in dark.iter().enumerate() {
                if *is_dark {
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "a QR code is at most 177 modules wide"
                    )]
                    let (x, y) = ((index % width) as f32, (index / width) as f32);
                    let left = x.mul_add(module, quiet);
                    let top = y.mul_add(module, quiet);
                    canvas.draw_rect(SkRect::new(left, top, left + module, top + module), &paint);
                }
            }
        });
        let badge = size * 0.22;
        rect()
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .child(
                rect()
                    .width(Size::px(size))
                    .height(Size::px(size))
                    .center()
                    .corner_radius(16.)
                    .background(Brand::CHALK)
                    .a11y_role(AccessibilityRole::Image)
                    .a11y_alt(format!("{} {}", self.name, self.content))
                    .child(
                        rect()
                            .position(Position::new_absolute().top(0.).left(0.))
                            .width(Size::px(size))
                            .height(Size::px(size))
                            .background(painter),
                    )
                    .child(
                        rect()
                            .width(Size::px(badge))
                            .height(Size::px(badge))
                            .center()
                            .corner_radius(badge * 0.28)
                            .background(Brand::CARBON)
                            .border(
                                Border::new()
                                    .fill(Brand::CHALK)
                                    .width(4.)
                                    .alignment(BorderAlignment::Outer),
                            )
                            .child(
                                // The symbol on carbón is always the
                                // reversed (dark appearance) cut.
                                Logo::new(badge * 0.62).symbol().on(Appearance::Dark),
                            ),
                    ),
            )
            .maybe_child(self.caption.clone().map(|caption| {
                // As wide as the code: a centered label narrower than its
                // box is painted off center.
                label()
                    .width(Size::px(size))
                    .text(caption)
                    .text_role(TextRole::Detail)
                    .text_align(TextAlign::Center)
                    .color(palette.ink_subtle)
            }))
    }
}
