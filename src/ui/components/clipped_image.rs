//! Viewport-clipped raster image widget for `iced 0.13.1`.
//!
//! `iced_widget::Image` ignores the `viewport` clip rectangle when pushing a GPU layer
//! for overflowing content (`ContentFit::Cover`), because `iced_graphics::layer::Stack::push_clip`
//! does not intersect child layer bounds with the parent layer's clip region.
//! `ClippedImage` mirrors `iced_widget::Image` layout and aspect-ratio math while clipping
//! any pushed layer to `layout.bounds().intersection(viewport)`.

use iced::advanced::image;
use iced::advanced::layout;
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, Widget};
use iced::{mouse, ContentFit, Element, Length, Point, Rectangle, Rotation, Size, Vector};

/// A raster image widget that clips overflowing content against the active `viewport`.
#[derive(Debug)]
pub struct ClippedImage<Handle = iced::widget::image::Handle> {
    handle: Handle,
    width: Length,
    height: Length,
    content_fit: ContentFit,
    filter_method: image::FilterMethod,
    rotation: Rotation,
    opacity: f32,
}

impl<Handle> ClippedImage<Handle> {
    /// Creates a new [`ClippedImage`] with the given handle.
    pub fn new(handle: impl Into<Handle>) -> Self {
        Self {
            handle: handle.into(),
            width: Length::Shrink,
            height: Length::Shrink,
            content_fit: ContentFit::default(),
            filter_method: image::FilterMethod::default(),
            rotation: Rotation::default(),
            opacity: 1.0,
        }
    }

    /// Sets the width of the [`ClippedImage`] boundaries.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Sets the height of the [`ClippedImage`] boundaries.
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    /// Sets the [`ContentFit`] of the [`ClippedImage`].
    pub fn content_fit(mut self, content_fit: ContentFit) -> Self {
        self.content_fit = content_fit;
        self
    }

    /// Sets the [`image::FilterMethod`] of the [`ClippedImage`].
    pub fn filter_method(mut self, filter_method: image::FilterMethod) -> Self {
        self.filter_method = filter_method;
        self
    }

    /// Applies the given [`Rotation`] to the [`ClippedImage`].
    pub fn rotation(mut self, rotation: impl Into<Rotation>) -> Self {
        self.rotation = rotation.into();
        self
    }

    /// Sets the opacity of the [`ClippedImage`].
    pub fn opacity(mut self, opacity: impl Into<f32>) -> Self {
        self.opacity = opacity.into();
        self
    }
}

impl<Message, Theme, Renderer, Handle> Widget<Message, Theme, Renderer> for ClippedImage<Handle>
where
    Renderer: image::Renderer<Handle = Handle>,
    Handle: Clone,
{
    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let image_size = renderer.measure_image(&self.handle);
        let image_size = Size::new(image_size.width as f32, image_size.height as f32);
        let rotated_size = self.rotation.apply(image_size);
        let raw_size = limits.resolve(self.width, self.height, rotated_size);
        let full_size = self.content_fit.fit(rotated_size, raw_size);

        let final_size = Size {
            width: match self.width {
                Length::Shrink => f32::min(raw_size.width, full_size.width),
                _ => raw_size.width,
            },
            height: match self.height {
                Length::Shrink => f32::min(raw_size.height, full_size.height),
                _ => raw_size.height,
            },
        };

        layout::Node::new(final_size)
    }

    fn draw(
        &self,
        _state: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clipped_bounds) = bounds.intersection(viewport) else {
            return;
        };

        let Size { width, height } = renderer.measure_image(&self.handle);
        if width == 0 || height == 0 {
            return;
        }

        let image_size = Size::new(width as f32, height as f32);
        let rotated_size = self.rotation.apply(image_size);
        let adjusted_fit = self.content_fit.fit(rotated_size, bounds.size());

        let scale = Vector::new(
            adjusted_fit.width / rotated_size.width,
            adjusted_fit.height / rotated_size.height,
        );

        let final_size = image_size * scale;

        let position = match self.content_fit {
            ContentFit::None => Point::new(
                bounds.x + (rotated_size.width - adjusted_fit.width) / 2.0,
                bounds.y + (rotated_size.height - adjusted_fit.height) / 2.0,
            ),
            _ => Point::new(
                bounds.center_x() - final_size.width / 2.0,
                bounds.center_y() - final_size.height / 2.0,
            ),
        };

        let drawing_bounds = Rectangle::new(position, final_size);

        let render = |renderer: &mut Renderer| {
            renderer.draw_image(
                image::Image {
                    handle: self.handle.clone(),
                    filter_method: self.filter_method,
                    rotation: self.rotation.radians(),
                    opacity: self.opacity,
                    snap: true,
                },
                drawing_bounds,
            );
        };

        if adjusted_fit.width > bounds.width || adjusted_fit.height > bounds.height {
            renderer.with_layer(clipped_bounds, render);
        } else {
            render(renderer);
        }
    }
}

impl<'a, Message, Theme, Renderer, Handle> From<ClippedImage<Handle>>
    for Element<'a, Message, Theme, Renderer>
where
    Renderer: image::Renderer<Handle = Handle>,
    Handle: Clone + 'a,
{
    fn from(image: ClippedImage<Handle>) -> Element<'a, Message, Theme, Renderer> {
        Element::new(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{Background, Transformation};

    #[derive(Default)]
    struct RecordingRenderer {
        image_size: Size<u32>,
        layers: Vec<Rectangle>,
        active_layer_depth: usize,
        drawn: Vec<Rectangle>,
    }

    impl iced::advanced::Renderer for RecordingRenderer {
        fn start_layer(&mut self, bounds: Rectangle) {
            self.layers.push(bounds);
            self.active_layer_depth += 1;
        }

        fn end_layer(&mut self) {
            self.active_layer_depth = self.active_layer_depth.saturating_sub(1);
        }

        fn start_transformation(&mut self, _transformation: Transformation) {}

        fn end_transformation(&mut self) {}

        fn fill_quad(&mut self, _quad: renderer::Quad, _background: impl Into<Background>) {}

        fn clear(&mut self) {
            self.layers.clear();
            self.drawn.clear();
            self.active_layer_depth = 0;
        }
    }

    impl image::Renderer for RecordingRenderer {
        type Handle = u64;

        fn measure_image(&self, _handle: &Self::Handle) -> Size<u32> {
            self.image_size
        }

        fn draw_image(&mut self, _image: image::Image<Self::Handle>, bounds: Rectangle) {
            self.drawn.push(bounds);
        }
    }

    fn draw_with_mock(
        content_fit: ContentFit,
        image_size: Size<u32>,
        card_bounds: Rectangle,
        viewport: Rectangle,
    ) -> RecordingRenderer {
        let widget = ClippedImage::new(1u64)
            .width(Length::Fixed(card_bounds.width))
            .height(Length::Fixed(card_bounds.height))
            .content_fit(content_fit);

        let mut node = layout::Node::new(card_bounds.size());
        node.move_to_mut(card_bounds.position());
        let layout = Layout::new(&node);
        let tree = Tree::empty();
        let mut renderer = RecordingRenderer {
            image_size,
            ..Default::default()
        };

        <ClippedImage<u64> as Widget<(), (), RecordingRenderer>>::draw(
            &widget,
            &tree,
            &mut renderer,
            &(),
            &renderer::Style::default(),
            layout,
            mouse::Cursor::Unavailable,
            &viewport,
        );
        renderer
    }

    #[test]
    fn partial_scroll_clips_layer_to_viewport_while_preserving_cover_geometry() {
        // Card scrolled 80px above top of viewport (viewport starts at y = 100)
        let card_bounds = Rectangle::new(Point::new(20.0, 20.0), Size::new(176.0, 256.0));
        let viewport = Rectangle::new(Point::new(0.0, 100.0), Size::new(800.0, 600.0));
        // Wider aspect image (400x400) with Cover overflows card width -> pushes layer
        let rec = draw_with_mock(
            ContentFit::Cover,
            Size::new(400, 400),
            card_bounds,
            viewport,
        );

        assert_eq!(rec.active_layer_depth, 0);
        assert_eq!(rec.layers.len(), 1);
        assert_eq!(
            rec.layers[0],
            Rectangle::new(Point::new(20.0, 100.0), Size::new(176.0, 176.0))
        );
        // Drawing bounds remain centered on full card_bounds so aspect ratio never distorts
        assert_eq!(rec.drawn.len(), 1);
        assert_eq!(
            rec.drawn[0],
            Rectangle::new(Point::new(-20.0, 20.0), Size::new(256.0, 256.0))
        );
    }

    #[test]
    fn completely_offscreen_cards_produce_no_layers_or_draws() {
        let viewport = Rectangle::new(Point::new(0.0, 100.0), Size::new(800.0, 600.0));

        let above = Rectangle::new(Point::new(20.0, -260.0), Size::new(176.0, 256.0));
        let rec_above = draw_with_mock(ContentFit::Cover, Size::new(400, 400), above, viewport);
        assert!(rec_above.layers.is_empty());
        assert!(rec_above.drawn.is_empty());

        let below = Rectangle::new(Point::new(20.0, 705.0), Size::new(176.0, 256.0));
        let rec_below = draw_with_mock(ContentFit::Cover, Size::new(400, 400), below, viewport);
        assert!(rec_below.layers.is_empty());
        assert!(rec_below.drawn.is_empty());
    }

    #[test]
    fn fully_visible_cover_card_clips_to_exact_bounds() {
        let card_bounds = Rectangle::new(Point::new(20.0, 140.0), Size::new(176.0, 256.0));
        let viewport = Rectangle::new(Point::new(0.0, 100.0), Size::new(800.0, 600.0));
        let rec = draw_with_mock(
            ContentFit::Cover,
            Size::new(400, 400),
            card_bounds,
            viewport,
        );

        assert_eq!(rec.layers, vec![card_bounds]);
        assert_eq!(rec.drawn.len(), 1);
    }

    #[test]
    fn contain_fit_draws_without_pushing_layer() {
        let card_bounds = Rectangle::new(Point::new(20.0, 140.0), Size::new(176.0, 256.0));
        let viewport = Rectangle::new(Point::new(0.0, 100.0), Size::new(800.0, 600.0));
        let rec = draw_with_mock(
            ContentFit::Contain,
            Size::new(400, 400),
            card_bounds,
            viewport,
        );

        assert!(rec.layers.is_empty());
        assert_eq!(rec.drawn.len(), 1);
    }
}
