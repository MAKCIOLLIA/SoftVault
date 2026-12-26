use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

// Палитра в стиле ArtCraft (светлая, воздушная, современная)
pub const BG_APP: Color = Color::from_rgb(0.965, 0.969, 0.984); // #F6F7FB
pub const BG_CARD: Color = Color::WHITE;
pub const BG_SUBTLE: Color = Color::from_rgb(0.953, 0.957, 0.965); // #F3F4F6
pub const BORDER_CARD: Color = Color::from_rgb(0.898, 0.906, 0.922); // #E5E7EB
pub const BORDER_BTN: Color = Color::from_rgb(0.820, 0.835, 0.859); // #D1D5DB
pub const TEXT_PRIMARY: Color = Color::from_rgb(0.067, 0.094, 0.153); // #111827
pub const TEXT_SECONDARY: Color = Color::from_rgb(0.420, 0.447, 0.502); // #6B7280
pub const TEXT_MUTED: Color = Color::from_rgb(0.545, 0.576, 0.624); // #8B939F
pub const ACCENT: Color = Color::from_rgb(0.310, 0.275, 0.898); // #4F46E5 (Indigo)
pub const ACCENT_HOVER: Color = Color::from_rgb(0.263, 0.220, 0.792); // #4338CA
pub const ACCENT_SOFT: Color = Color::from_rgb(0.933, 0.941, 1.0); // #EEF0FF
pub const SUCCESS: Color = Color::from_rgb(0.086, 0.639, 0.290); // #16A34A
pub const SUCCESS_SOFT: Color = Color::from_rgb(0.910, 0.980, 0.933);
pub const DANGER: Color = Color::from_rgb(0.863, 0.149, 0.149); // #DC2626
pub const DANGER_SOFT: Color = Color::from_rgb(0.996, 0.929, 0.929);
pub const WARNING_BG: Color = Color::from_rgb(0.996, 0.965, 0.886);
pub const WARNING_BORDER: Color = Color::from_rgb(0.961, 0.820, 0.467);
pub const DARK_BTN: Color = Color::from_rgb(0.118, 0.161, 0.231); // #1E293B
pub const DARK_BTN_HOVER: Color = Color::from_rgb(0.059, 0.090, 0.165);

pub fn app_bg(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_APP)),
        text_color: Some(TEXT_PRIMARY),
        ..Default::default()
    }
}

pub fn header_bar(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CARD)),
        border: Border {
            color: BORDER_CARD,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CARD)),
        border: Border {
            color: BORDER_CARD,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.03),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 3.0,
        },
        ..Default::default()
    }
}

pub fn icon_placeholder_style(installed: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(if installed {
            ACCENT_SOFT
        } else {
            BG_SUBTLE
        })),
        border: Border {
            color: BORDER_CARD,
            width: 1.0,
            radius: 12.0.into(),
        },
        ..Default::default()
    }
}

pub fn modal_backdrop(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.067, 0.094, 0.153, 0.45))),
        ..Default::default()
    }
}

pub fn modal_card(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CARD)),
        border: Border {
            color: BORDER_CARD,
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.18),
            offset: Vector::new(0.0, 10.0),
            blur_radius: 30.0,
        },
        ..Default::default()
    }
}

#[allow(dead_code)]
pub fn banner_info(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(ACCENT_SOFT)),
        border: Border {
            color: Color::from_rgb(0.765, 0.788, 0.988),
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn banner_warning(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(WARNING_BG)),
        border: Border {
            color: WARNING_BORDER,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn toast_style(is_error: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(if is_error {
            DANGER_SOFT
        } else {
            SUCCESS_SOFT
        })),
        border: Border {
            color: if is_error { DANGER } else { SUCCESS },
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn menu_bar_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SUBTLE)),
        border: Border {
            color: BORDER_CARD,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn context_menu_popup(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CARD)),
        border: Border {
            color: BORDER_CARD,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.16),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 20.0,
        },
        ..Default::default()
    }
}

pub fn context_menu_item(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => BG_SUBTLE,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 5.0.into(),
        },
        ..Default::default()
    }
}

pub fn context_menu_danger_item(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => DANGER_SOFT,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: DANGER,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 5.0.into(),
        },
        ..Default::default()
    }
}

pub fn installed_badge_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SUCCESS_SOFT)),
        border: Border {
            color: Color::from_rgb(0.733, 0.922, 0.800),
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn card_action_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.969, 0.973, 0.980),
        button::Status::Pressed => Color::from_rgb(0.933, 0.941, 0.953),
        _ => BG_CARD,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            color: BORDER_BTN,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => ACCENT_HOVER,
        _ => ACCENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::WHITE,
        border: Border {
            color: bg,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn dark_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => DARK_BTN_HOVER,
        _ => DARK_BTN,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::WHITE,
        border: Border {
            color: bg,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => BG_SUBTLE,
        button::Status::Pressed => BORDER_CARD,
        _ => BG_CARD,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            color: BORDER_BTN,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => DANGER,
        _ => DANGER_SOFT,
    };
    let text = match status {
        button::Status::Hovered | button::Status::Pressed => Color::WHITE,
        _ => DANGER,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: text,
        border: Border {
            color: DANGER,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn tab_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        if active {
            button::Style {
                background: Some(Background::Color(ACCENT_SOFT)),
                text_color: ACCENT,
                border: Border {
                    color: Color::from_rgb(0.765, 0.788, 0.988),
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }
        } else {
            let bg = match status {
                button::Status::Hovered => BG_SUBTLE,
                _ => Color::TRANSPARENT,
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: TEXT_SECONDARY,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }
        }
    }
}

pub fn clean_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused => ACCENT,
        text_input::Status::Hovered => TEXT_MUTED,
        _ => BORDER_BTN,
    };
    text_input::Style {
        background: Background::Color(BG_CARD),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: TEXT_MUTED,
        placeholder: TEXT_MUTED,
        value: TEXT_PRIMARY,
        selection: ACCENT_SOFT,
    }
}
