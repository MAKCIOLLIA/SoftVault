use crate::i18n::I18n;
use crate::model::{format_bytes, InstallStatus, Language, PackageKind, ProgramEntry};
use crate::ui::theme;
use crate::ui::tooltip::tip;
use crate::ui::Message;
use iced::widget::{button, column, container, horizontal_space, image, row, text};
use iced::{Alignment, Element, Font, Length};

/// Renders a program card in the ArtCraft visual style.
/// In Portable mode (`portable_mode = true`), the `...` context menu button is hidden.
pub fn program_card<'a>(
    entry: &'a ProgramEntry,
    status: &'a InstallStatus,
    icon_pair: Option<&'a (image::Handle, image::Handle)>,
    portable_mode: bool,
    lang: Language,
) -> Element<'a, Message> {
    let i18n = I18n::new(lang);
    let installed = status.installed;

    // 1. Icon 64x64 with rounded corners (full color if installed, muted grayscale if not)
    let icon_widget: Element<'a, Message> = if let Some((color_h, gray_h)) = icon_pair {
        let handle = if installed {
            color_h.clone()
        } else {
            gray_h.clone()
        };
        container(
            image(handle)
                .width(Length::Fixed(56.0))
                .height(Length::Fixed(56.0)),
        )
        .width(Length::Fixed(64.0))
        .height(Length::Fixed(64.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(theme::icon_placeholder_style(installed))
        .into()
    } else {
        let initials: String = entry
            .name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let initials = if initials.is_empty() {
            "SV".to_string()
        } else {
            initials
        };
        container(
            text(initials)
                .size(20)
                .font(Font {
                    weight: iced::font::Weight::Bold,
                    ..Font::DEFAULT
                })
                .color(if installed {
                    theme::ACCENT
                } else {
                    theme::TEXT_SECONDARY
                }),
        )
        .width(Length::Fixed(64.0))
        .height(Length::Fixed(64.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(theme::icon_placeholder_style(installed))
        .into()
    };

    // 2. Title + description
    let title = text(&entry.name)
        .size(16)
        .font(Font {
            weight: iced::font::Weight::Bold,
            ..Font::DEFAULT
        })
        .color(theme::TEXT_PRIMARY);

    let subtitle_str = if !entry.description.trim().is_empty() {
        entry.description.as_str()
    } else {
        entry.kind.label(lang)
    };
    let subtitle = text(subtitle_str).size(13).color(theme::TEXT_SECONDARY);

    // 3. Metadata row: publisher on the left, installed/available version on the right
    let publisher_label = if !entry.publisher.trim().is_empty() {
        entry.publisher.as_str()
    } else {
        entry.category.as_str()
    };

    let left_meta = row![
        text(i18n.t("By ", "От ")).size(12).color(theme::TEXT_SECONDARY),
        text(publisher_label)
            .size(12)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(theme::TEXT_PRIMARY),
    ]
    .align_y(Alignment::Center);

    let version_str = status
        .detected_version
        .as_deref()
        .or(entry.version.as_deref())
        .unwrap_or("—");

    let right_meta = if installed {
        row![
            text(i18n.t("Installed: ", "Установлена: "))
                .size(12)
                .color(theme::TEXT_SECONDARY),
            text(version_str)
                .size(12)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(theme::ACCENT),
        ]
        .align_y(Alignment::Center)
    } else {
        row![
            text(i18n.t("Version: ", "Версия: "))
                .size(12)
                .color(theme::TEXT_SECONDARY),
            text(version_str)
                .size(12)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(theme::TEXT_PRIMARY),
        ]
        .align_y(Alignment::Center)
    };

    let meta_row = row![left_meta, horizontal_space(), right_meta].align_y(Alignment::Center);

    // 4. Context menu button `...` (Workspace mode only)
    let mut header_top = row![column![title, subtitle].spacing(4).width(Length::Fill)]
        .spacing(8)
        .align_y(Alignment::Start);

    if !portable_mode {
        let menu_btn = tip(
            button(
                container(text("...").size(14).color(theme::TEXT_SECONDARY))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .style(theme::secondary_button)
            .on_press(Message::ToggleCardMenu(entry.id.clone())),
            i18n.t(
                "Program actions: edit, change icon, toggle .7z compression, reinstall, open folder/site, or delete.",
                "Действия с программой: изменить, сменить иконку, сжать/распаковать 7z, переустановить, открыть папку/сайт или удалить.",
            ),
        );
        header_top = header_top.push(menu_btn);
    } else if let Some(ref url) = entry.homepage_url {
        if !url.trim().is_empty() {
            header_top = header_top.push(
                button(
                    text(i18n.t("Site", "Сайт"))
                        .size(11)
                        .color(theme::TEXT_SECONDARY),
                )
                .padding([5, 9])
                .style(theme::secondary_button)
                .on_press(Message::OpenPath(url.clone())),
            );
        }
    }

    let right_col = column![header_top, meta_row]
        .spacing(10)
        .width(Length::Fill);

    let top_section = row![icon_widget, right_col]
        .spacing(14)
        .align_y(Alignment::Start);

    // 5. Bottom action row
    let bottom_row: Element<'a, Message> = if installed {
        match &entry.kind {
            PackageKind::ListOnly => button(
                container(
                    text(i18n.t("Installed (unmark)", "Установлено (снять отметку)"))
                        .size(13)
                        .color(theme::SUCCESS),
                )
                .width(Length::Fill)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([9, 14])
            .style(theme::card_action_button)
            .on_press(Message::ToggleManualInstalled(entry.id.clone()))
            .into(),

            PackageKind::StandaloneOrScript { .. } => button(
                container(
                    text(i18n.t("Placed (place again...)", "Помещено (поместить ещё раз...)"))
                        .size(13)
                        .color(theme::SUCCESS),
                )
                .width(Length::Fill)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([9, 14])
            .style(theme::card_action_button)
            .on_press(Message::InstallProgram(entry.id.clone()))
            .into(),

            _ => container(
                text(i18n.t("Installed", "Установлено"))
                    .size(13)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(theme::SUCCESS),
            )
            .width(Length::Fill)
            .padding([9, 14])
            .align_x(Alignment::Center)
            .style(theme::installed_badge_style)
            .into(),
        }
    } else {
        let size_badge: Option<Element<'a, Message>> = if let Some(sz) = entry.package_size_bytes {
            Some(
                container(
                    text(format_bytes(sz))
                        .size(12)
                        .color(theme::TEXT_SECONDARY),
                )
                .padding([0, 6])
                .align_y(Alignment::Center)
                .into(),
            )
        } else if matches!(entry.kind, PackageKind::ListOnly) {
            Some(
                container(
                    text(i18n.t("List", "Список"))
                        .size(12)
                        .color(theme::TEXT_MUTED),
                )
                .padding([0, 6])
                .align_y(Alignment::Center)
                .into(),
            )
        } else {
            None
        };

        let (btn_label, msg) = match &entry.kind {
            PackageKind::ListOnly => (
                i18n.t("Mark as installed", "Отметить установленной"),
                Message::ToggleManualInstalled(entry.id.clone()),
            ),
            PackageKind::StandaloneOrScript { .. } => (
                i18n.t("Place...", "Поместить..."),
                Message::InstallProgram(entry.id.clone()),
            ),
            _ => (
                i18n.t("Install", "Установить"),
                Message::InstallProgram(entry.id.clone()),
            ),
        };

        let action_btn = button(
            container(text(btn_label).size(13).color(theme::TEXT_PRIMARY))
                .width(Length::Fill)
                .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([9, 14])
        .style(theme::card_action_button)
        .on_press(msg);

        if let Some(badge) = size_badge {
            row![badge, action_btn]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
        } else {
            action_btn.into()
        }
    };

    let card_content = column![top_section, bottom_row].spacing(14);

    container(card_content)
        .padding(18)
        .width(Length::Fill)
        .style(theme::card_style)
        .into()
}
