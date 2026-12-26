use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::keyboard::{self, key};
use iced::mouse;
use iced::widget::{text_input, TextInput};
use iced::{Element, Event, Length, Rectangle, Size, Theme};

/// Обёртка вокруг `iced::widget::TextInput`, исправляющая:
/// 1. Работу Ctrl+V / Ctrl+C / Ctrl+X / Ctrl+A при любой раскладке клавиатуры (включая русскую и CapsLock)
///    за счёт проверки физического скан-кода клавиши (`Physical::Code`).
/// 2. Вставку по Shift+Insert.
/// 3. Вставку по правому клику мыши в поле ввода.
pub struct SmartTextInput<'a, Message> {
    inner: TextInput<'a, Message, Theme, iced::Renderer>,
}

impl<'a, Message> SmartTextInput<'a, Message>
where
    Message: Clone + 'a,
{
    pub fn new(placeholder: &str, value: &str) -> Self {
        Self {
            inner: text_input(placeholder, value),
        }
    }

    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.inner = self.inner.on_input(f);
        self
    }

    pub fn padding(mut self, padding: impl Into<iced::Padding>) -> Self {
        self.inner = self.inner.padding(padding);
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }

    pub fn style(
        mut self,
        style: impl Fn(&Theme, text_input::Status) -> text_input::Style + 'a,
    ) -> Self {
        self.inner = self.inner.style(style);
        self
    }
}

pub fn smart_input<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
) -> SmartTextInput<'a, Message> {
    SmartTextInput::new(placeholder, value)
}

impl<'a, Message> Widget<Message, Theme, iced::Renderer> for SmartTextInput<'a, Message>
where
    Message: Clone + 'a,
{
    fn tag(&self) -> widget::tree::Tag {
        Widget::tag(&self.inner)
    }

    fn state(&self) -> widget::tree::State {
        Widget::state(&self.inner)
    }

    fn children(&self) -> Vec<Tree> {
        Widget::children(&self.inner)
    }

    fn diff(&self, tree: &mut Tree) {
        Widget::diff(&self.inner, tree);
    }

    fn size(&self) -> Size<Length> {
        Widget::size(&self.inner)
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        Widget::layout(&self.inner, tree, renderer, limits)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        Widget::operate(&self.inner, tree, layout, renderer, operation);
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
        match event {
            // Перехватываем Ctrl+V/C/X/A по физическому коду клавиши (работает в русской раскладке и с CapsLock!)
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                location,
                modifiers,
                text,
            }) => {
                if modifiers.command() && !modifiers.alt() {
                    let remapped = match physical_key {
                        key::Physical::Code(key::Code::KeyV) => {
                            Some(keyboard::Key::Character("v".into()))
                        }
                        key::Physical::Code(key::Code::KeyC) => {
                            Some(keyboard::Key::Character("c".into()))
                        }
                        key::Physical::Code(key::Code::KeyX) => {
                            Some(keyboard::Key::Character("x".into()))
                        }
                        key::Physical::Code(key::Code::KeyA) => {
                            Some(keyboard::Key::Character("a".into()))
                        }
                        _ => None,
                    };

                    if let Some(latin_key) = remapped {
                        // Убеждаемся, что TextInput знает про зажатый Ctrl
                        let _ = self.inner.on_event(
                            tree,
                            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)),
                            layout,
                            cursor,
                            renderer,
                            clipboard,
                            shell,
                            viewport,
                        );
                        let synthetic = Event::Keyboard(keyboard::Event::KeyPressed {
                            key: latin_key.clone(),
                            modified_key: latin_key.clone(),
                            physical_key,
                            location,
                            modifiers,
                            text: None,
                        });
                        let status = self.inner.on_event(
                            tree, synthetic, layout, cursor, renderer, clipboard, shell, viewport,
                        );
                        if matches!(physical_key, key::Physical::Code(key::Code::KeyV)) {
                            let _ = self.inner.on_event(
                                tree,
                                Event::Keyboard(keyboard::Event::KeyReleased {
                                    key: latin_key,
                                    location,
                                    modifiers,
                                }),
                                layout,
                                cursor,
                                renderer,
                                clipboard,
                                shell,
                                viewport,
                            );
                        }
                        return status;
                    }
                }

                // Shift+Insert — стандартная вставка в Windows
                if modifiers.shift() && matches!(key, keyboard::Key::Named(key::Named::Insert)) {
                    return trigger_paste(
                        &mut self.inner,
                        tree,
                        layout,
                        cursor,
                        renderer,
                        clipboard,
                        shell,
                        viewport,
                        modifiers,
                    );
                }

                let orig = Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    modified_key,
                    physical_key,
                    location,
                    modifiers,
                    text,
                });
                self.inner
                    .on_event(tree, orig, layout, cursor, renderer, clipboard, shell, viewport)
            }

            // Сбрасываем состояние вставки при отпускании V / М в любой раскладке
            Event::Keyboard(keyboard::Event::KeyReleased {
                key,
                location,
                modifiers,
            }) => {
                let normalized_key = match key.as_ref() {
                    keyboard::Key::Character("V")
                    | keyboard::Key::Character("м")
                    | keyboard::Key::Character("М") => keyboard::Key::Character("v".into()),
                    _ => key,
                };
                self.inner.on_event(
                    tree,
                    Event::Keyboard(keyboard::Event::KeyReleased {
                        key: normalized_key,
                        location,
                        modifiers,
                    }),
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                )
            }

            // Правый клик внутри поля ввода — фокусируем поле и вставляем из буфера обмена
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
                if cursor.is_over(layout.bounds()) =>
            {
                let _ = self.inner.on_event(
                    tree,
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
                let _ = self.inner.on_event(
                    tree,
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
                trigger_paste(
                    &mut self.inner,
                    tree,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                    keyboard::Modifiers::empty(),
                )
            }

            other => self
                .inner
                .on_event(tree, other, layout, cursor, renderer, clipboard, shell, viewport),
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        Widget::mouse_interaction(&self.inner, tree, layout, cursor, viewport, renderer)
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
        Widget::draw(&self.inner, tree, renderer, theme, style, layout, cursor, viewport);
    }
}

#[allow(clippy::too_many_arguments)]
fn trigger_paste<'a, Message: Clone + 'a>(
    inner: &mut TextInput<'a, Message, Theme, iced::Renderer>,
    tree: &mut Tree,
    layout: Layout<'_>,
    cursor: mouse::Cursor,
    renderer: &iced::Renderer,
    clipboard: &mut dyn Clipboard,
    shell: &mut Shell<'_, Message>,
    viewport: &Rectangle,
    restore_modifiers: keyboard::Modifiers,
) -> iced::event::Status {
    let ctrl = keyboard::Modifiers::CTRL;
    let _ = inner.on_event(
        tree,
        Event::Keyboard(keyboard::Event::ModifiersChanged(ctrl)),
        layout,
        cursor,
        renderer,
        clipboard,
        shell,
        viewport,
    );
    let status = inner.on_event(
        tree,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Character("v".into()),
            modified_key: keyboard::Key::Character("v".into()),
            physical_key: key::Physical::Code(key::Code::KeyV),
            location: keyboard::Location::Standard,
            modifiers: ctrl,
            text: None,
        }),
        layout,
        cursor,
        renderer,
        clipboard,
        shell,
        viewport,
    );
    let _ = inner.on_event(
        tree,
        Event::Keyboard(keyboard::Event::KeyReleased {
            key: keyboard::Key::Character("v".into()),
            location: keyboard::Location::Standard,
            modifiers: ctrl,
        }),
        layout,
        cursor,
        renderer,
        clipboard,
        shell,
        viewport,
    );
    let _ = inner.on_event(
        tree,
        Event::Keyboard(keyboard::Event::ModifiersChanged(restore_modifiers)),
        layout,
        cursor,
        renderer,
        clipboard,
        shell,
        viewport,
    );
    status
}

impl<'a, Message: Clone + 'a> From<SmartTextInput<'a, Message>> for Element<'a, Message> {
    fn from(input: SmartTextInput<'a, Message>) -> Self {
        Element::new(input)
    }
}
