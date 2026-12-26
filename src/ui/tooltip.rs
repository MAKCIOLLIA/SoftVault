use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::mouse;
use iced::widget::{container, text};
use iced::window;
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Shadow, Size, Theme, Vector};
use std::time::{Duration, Instant};

const HOVER_DELAY: Duration = Duration::from_millis(500);
const TOOLTIP_GAP: f32 = 8.0;
const TOOLTIP_MAX_WIDTH: f32 = 280.0;

#[derive(Debug, Default)]
struct TooltipState {
    hover_started: Option<Instant>,
    visible: bool,
}

/// Wraps any widget with a floating tooltip that appears after 500ms of hovering.
pub struct DelayedTooltip<'a, Message> {
    content: Element<'a, Message>,
    tip: Element<'a, Message>,
}

impl<'a, Message: 'a> DelayedTooltip<'a, Message> {
    pub fn new(content: impl Into<Element<'a, Message>>, tip_text: impl Into<String>) -> Self {
        let tip_widget = container(
            text(tip_text.into())
                .size(12)
                .color(Color::from_rgb(0.96, 0.97, 0.98)),
        )
        .padding([7, 10])
        .max_width(TOOLTIP_MAX_WIDTH)
        .style(|_theme: &Theme| container::Style {
            background: Some(Color::from_rgba(0.09, 0.12, 0.18, 0.96).into()),
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
                width: 1.0,
                radius: 7.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 10.0,
            },
            ..Default::default()
        });

        Self {
            content: content.into(),
            tip: tip_widget.into(),
        }
    }
}

/// Convenience helper: wraps any widget with a 500ms hover tooltip.
pub fn tip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tip_text: impl Into<String>,
) -> Element<'a, Message> {
    Element::new(DelayedTooltip::new(content, tip_text))
}

impl<'a, Message: 'a> Widget<Message, Theme, iced::Renderer> for DelayedTooltip<'a, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<TooltipState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(TooltipState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content), Tree::new(&self.tip)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content, &self.tip]);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> iced::event::Status {
        let state = tree.state.downcast_mut::<TooltipState>();
        let is_over = cursor.is_over(layout.bounds());

        match &event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                // Hide tooltip immediately when the user clicks the widget
                state.hover_started = None;
                state.visible = false;
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                state.hover_started = None;
                state.visible = false;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if is_over {
                    if let Some(started) = state.hover_started {
                        if started.elapsed() >= HOVER_DELAY {
                            state.visible = true;
                        } else {
                            shell.request_redraw(window::RedrawRequest::At(started + HOVER_DELAY));
                        }
                    } else {
                        let now = Instant::now();
                        state.hover_started = Some(now);
                        state.visible = false;
                        shell.request_redraw(window::RedrawRequest::At(now + HOVER_DELAY));
                    }
                } else if state.hover_started.is_some() || state.visible {
                    state.hover_started = None;
                    state.visible = false;
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if is_over {
                    if let Some(started) = state.hover_started {
                        if *now >= started + HOVER_DELAY {
                            state.visible = true;
                        } else {
                            shell.request_redraw(window::RedrawRequest::At(started + HOVER_DELAY));
                        }
                    }
                } else {
                    state.hover_started = None;
                    state.visible = false;
                }
            }
            _ => {}
        }

        self.content.as_widget_mut().on_event(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let state = tree.state.downcast_ref::<TooltipState>();
        let show_tip = state.visible
            || state
                .hover_started
                .map(|t| t.elapsed() >= HOVER_DELAY)
                .unwrap_or(false);

        if show_tip {
            let mut children = tree.children.iter_mut();
            let _content_tree = children.next();
            let tip_tree = children.next()?;
            return Some(overlay::Element::new(Box::new(TooltipOverlay {
                tip: &self.tip,
                tip_tree,
                target_bounds: layout.bounds() + translation,
            })));
        }

        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            translation,
        )
    }
}

struct TooltipOverlay<'a, 'b, Message> {
    tip: &'b Element<'a, Message>,
    tip_tree: &'b mut Tree,
    target_bounds: Rectangle,
}

impl<'a, 'b, Message> overlay::Overlay<Message, Theme, iced::Renderer>
    for TooltipOverlay<'a, 'b, Message>
{
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let limits = layout::Limits::new(
            Size::ZERO,
            Size::new(TOOLTIP_MAX_WIDTH.min(bounds.width - 16.0), bounds.height - 16.0),
        );
        let node = self.tip.as_widget().layout(self.tip_tree, renderer, &limits);
        let tip_size = node.size();

        // Center horizontally over the target, clamped within viewport
        let mut x = self.target_bounds.x + (self.target_bounds.width - tip_size.width) * 0.5;
        x = x.max(8.0).min((bounds.width - tip_size.width - 8.0).max(8.0));

        // Prefer placing below the target; flip above if near the bottom edge
        let below_y = self.target_bounds.y + self.target_bounds.height + TOOLTIP_GAP;
        let above_y = self.target_bounds.y - tip_size.height - TOOLTIP_GAP;
        let y = if below_y + tip_size.height + 8.0 <= bounds.height || above_y < 8.0 {
            below_y.min((bounds.height - tip_size.height - 8.0).max(8.0))
        } else {
            above_y
        };

        node.move_to(Point::new(x, y))
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let viewport = layout.bounds();
        self.tip.as_widget().draw(
            self.tip_tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            &viewport,
        );
    }
}
