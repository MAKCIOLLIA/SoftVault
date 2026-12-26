use crate::i18n::I18n;
use crate::model::{
    AppSettings, DetectedProgram, InstallStatus, Language, PackageKind, ProgramEntry,
};
use crate::ui::input::smart_input;
use crate::ui::theme;
use crate::ui::tooltip::tip;
use crate::ui::{AddModeChoice, FormState, InstallTargetState, Message};
use iced::widget::{
    button, checkbox, column, container, horizontal_rule, horizontal_space, mouse_area, opaque,
    row, scrollable, text,
};
use iced::{Alignment, Element, Font, Length, Padding, Point, Size};
use std::path::Path;

/// Add / Edit program modal (supports all 4 storage modes).
pub fn program_form_modal<'a>(form: &'a FormState, lang: Language) -> Element<'a, Message> {
    let i18n = I18n::new(lang);

    let heading = if form.editing_id.is_some() {
        i18n.t("Edit program", "Редактирование программы")
    } else {
        i18n.t("Add program to vault", "Добавить программу в каталог")
    };

    let mode_tabs = row![
        tip(
            mode_btn(
                i18n.t("List only", "Только в списке"),
                AddModeChoice::ListOnly,
                form.mode,
            ),
            i18n.t(
                "Checklist entry only — stores name, version, icon, and download link without copying any files.",
                "Только запись в списке — хранит название, версию, иконку и ссылку без копирования файлов.",
            ),
        ),
        tip(
            mode_btn(
                i18n.t("Pack installed", "Упаковать установленную"),
                AddModeChoice::PackedInstalled,
                form.mode,
            ),
            i18n.t(
                "Compress an already-installed program folder into .7z (LZMA2). Note: apps that depend on registry keys may not work after moving.",
                "Сжать папку уже установленной программы в .7z (LZMA2). Внимание: программы с зависимостью от реестра могут не заработать на другом ПК.",
            ),
        ),
        tip(
            mode_btn(
                i18n.t("Installer", "Установщик"),
                AddModeChoice::ExternalInstaller,
                form.mode,
            ),
            i18n.t(
                "Attach an installer file (.exe, .msi, .ps1, etc.) or folder. Runs the installer when you click Install.",
                "Прикрепить файл установщика (.exe, .msi, .ps1 и др.) или папку. Запускает установщик при нажатии «Установить».",
            ),
        ),
        tip(
            mode_btn(
                i18n.t("Portable / Script", "Портативная / Скрипт"),
                AddModeChoice::StandaloneOrScript,
                form.mode,
            ),
            i18n.t(
                "Store portable .exe tools, scripts, or folders. Asks where to place them when you click Place.",
                "Хранить портативные программы, скрипты или папки. При нажатии «Поместить...» спросит папку назначения.",
            ),
        ),
    ]
    .spacing(8);

    let basic_fields = column![
        row![
            labeled_input(
                i18n.t("Program name *", "Название программы *"),
                i18n.t("e.g., 7-Zip, Notepad++, ArtCraft", "Например: 7-Zip, Notepad++, ArtCraft"),
                &form.name,
                Message::FormNameChanged,
            ),
            labeled_input(
                i18n.t("Version", "Версия"),
                i18n.t("e.g., 24.08", "Например: 24.08"),
                &form.version,
                Message::FormVersionChanged,
            ),
        ]
        .spacing(12),
        row![
            labeled_input(
                i18n.t("Publisher / Author", "Издатель / Автор"),
                i18n.t("e.g., Igor Pavlov", "Например: Igor Pavlov"),
                &form.publisher,
                Message::FormPublisherChanged,
            ),
            labeled_input(
                i18n.t("Category", "Категория"),
                i18n.t("Utilities, Graphics, Dev...", "Утилиты, Графика, Разработка..."),
                &form.category,
                Message::FormCategoryChanged,
            ),
        ]
        .spacing(12),
        labeled_input(
            i18n.t("Short description (shown on card)", "Краткое описание (отображается на карточке)"),
            i18n.t("e.g., High-ratio file archiver", "Например: Архиватор с высокой степенью сжатия"),
            &form.description,
            Message::FormDescriptionChanged,
        ),
        row![
            labeled_input(
                i18n.t("Website / download URL (optional)", "Ссылка на сайт / скачивание (опционально)"),
                "https://...",
                &form.homepage_url,
                Message::FormUrlChanged,
            ),
            column![
                text(i18n.t(
                    "Icon (.svg, .png, .ico, .jpg, .webp, .exe...)",
                    "Иконка (.svg, .png, .ico, .jpg, .webp, .exe...)",
                ))
                .size(12)
                .color(theme::TEXT_SECONDARY),
                row![
                    smart_input(
                        i18n.t("Auto or pick a file", "Автоматически или выберите файл"),
                        &form.icon_source_path,
                    )
                    .on_input(Message::FormIconPathChanged)
                    .padding(8)
                    .style(theme::clean_input),
                    button(text(i18n.t("Browse...", "Обзор...")).size(12))
                        .padding([8, 12])
                        .style(theme::secondary_button)
                        .on_press(Message::FormBrowseIcon),
                ]
                .spacing(6),
            ]
            .spacing(4)
            .width(Length::Fill),
        ]
        .spacing(12),
    ]
    .spacing(10);

    let clean_src = form.source_path.trim().trim_matches('"');
    let src_is_dir = !clean_src.is_empty() && Path::new(clean_src).is_dir();
    let is_multi_or_dir =
        form.selected_files.len() > 1 || src_is_dir || form.existing_is_multi_item;

    // Mode-specific fields
    let mode_section: Element<'a, Message> = match form.mode {
        AddModeChoice::ListOnly => container(
            text(i18n.t(
                "The program will be saved as a list entry with an icon, version, and install checkbox. No files are copied.",
                "Программа будет сохранена как запись в списке с иконкой, версией и отметкой установки. Файлы не копируются.",
            ))
            .size(13)
            .color(theme::TEXT_SECONDARY),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::menu_bar_style)
        .into(),

        AddModeChoice::PackedInstalled => container(
            column![
                container(
                    text(i18n.t(
                        "Warning: this method is unreliable. Many apps store settings and libraries in the Windows registry and system folders, so moving the folder to another PC may not work. Prefer the \"Installer\" tab whenever possible.",
                        "Внимание: этот способ крайне нестабильный. Многие программы хранят настройки и библиотеки в реестре Windows и системных папках, поэтому после переноса папки на другую систему они могут не работать. По возможности используйте вкладку «Установщик».",
                    ))
                    .size(12)
                    .color(theme::DANGER),
                )
                .padding(10)
                .width(Length::Fill)
                .style(theme::toast_style(true)),
                text(i18n.t(
                    "The installed program folder will be packed into .7z (LZMA2). Shortcut creation is asked during installation.",
                    "Папка установленной программы будет упакована в .7z (LZMA2). Создание ярлыков запрашивается при установке.",
                ))
                .size(12)
                .color(theme::TEXT_SECONDARY),
                column![
                    text(i18n.t("Installed program folder *", "Папка установленной программы *"))
                        .size(12)
                        .color(theme::TEXT_SECONDARY),
                    row![
                        smart_input("C:\\Program Files\\MyApp", &form.source_path)
                            .on_input(Message::FormSourcePathChanged)
                            .padding(8)
                            .style(theme::clean_input),
                        button(text(i18n.t("Choose folder...", "Выбрать папку...")).size(12))
                            .padding([8, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::FormBrowseFolder),
                    ]
                    .spacing(6),
                ]
                .spacing(4),
                labeled_input(
                    i18n.t(
                        "Main .exe (relative path, optional — used to create shortcuts on install)",
                        "Главный .exe (относительный путь, опционально — для создания ярлыков при установке)",
                    ),
                    "app.exe",
                    &form.main_executable,
                    Message::FormMainExeChanged,
                ),
            ]
            .spacing(10),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::menu_bar_style)
        .into(),

        AddModeChoice::ExternalInstaller => {
            let mut col = column![
                text(i18n.t(
                    "Supports any installer format (.exe, .msi, .msp, .msix, .appx, .bat, .ps1, etc.) or a multi-file installer folder. The installer is launched on install.",
                    "Поддерживаются любые форматы (.exe, .msi, .msp, .msix, .appx, .bat, .ps1 и др.) и папки с многофайловым установщиком. При установке файл запускается.",
                ))
                .size(12)
                .color(theme::TEXT_SECONDARY),
                column![
                    text(i18n.t("Installer file or folder *", "Файл или папка установщика *"))
                        .size(12)
                        .color(theme::TEXT_SECONDARY),
                    row![
                        smart_input(
                            i18n.t(
                                "C:\\Downloads\\setup.msi or installer folder",
                                "C:\\Downloads\\setup.msi или папка установщика",
                            ),
                            &form.source_path,
                        )
                        .on_input(Message::FormSourcePathChanged)
                        .padding(8)
                        .style(theme::clean_input),
                        button(text(i18n.t("File...", "Файл...")).size(12))
                            .padding([8, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::FormBrowseFile),
                        button(text(i18n.t("Folder...", "Папка...")).size(12))
                            .padding([8, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::FormBrowseFolder),
                    ]
                    .spacing(6),
                ]
                .spacing(4),
            ]
            .spacing(10);

            if src_is_dir {
                col = col.push(labeled_input(
                    i18n.t(
                        "Executable file inside folder (auto-detected)",
                        "Запускаемый файл внутри папки (определяется автоматически)",
                    ),
                    i18n.t("setup.exe or install.msi", "setup.exe или install.msi"),
                    &form.main_executable,
                    Message::FormMainExeChanged,
                ));
            }

            col = col.push(labeled_input(
                i18n.t(
                    "Launch arguments (optional, e.g. /S, /VERYSILENT or /qn)",
                    "Аргументы запуска (опционально, например /S, /VERYSILENT или /qn)",
                ),
                i18n.t("Leave empty for standard install", "Оставьте пустым для обычной установки"),
                &form.silent_args,
                Message::FormSilentArgsChanged,
            ));

            if !is_multi_or_dir {
                col = col.push(
                    checkbox(
                        i18n.t(
                            "Compress to .7z (LZMA2) — off by default since installers are usually pre-compressed",
                            "Сжать в .7z (LZMA2) — по умолчанию выкл., т.к. установщики обычно уже сжаты",
                        ),
                        form.compress_to_7z,
                    )
                    .on_toggle(Message::FormCompressToggled)
                    .size(16),
                );
            }

            container(col)
                .padding(12)
                .width(Length::Fill)
                .style(theme::menu_bar_style)
                .into()
        }

        AddModeChoice::StandaloneOrScript => {
            let mut col = column![
                text(i18n.t(
                    "Add a single file, multiple selected files, or a whole folder with subfolders. On install, SoftVault will ask where to place the contents.",
                    "Можно добавить один файл, несколько выбранных файлов или целую папку со всеми подпапками. При установке программа спросит, куда поместить содержимое.",
                ))
                .size(12)
                .color(theme::TEXT_SECONDARY),
                column![
                    text(i18n.t(
                        "Portable program / script file(s) or folder *",
                        "Файл(ы) или папка портативной программы / скрипта *",
                    ))
                    .size(12)
                    .color(theme::TEXT_SECONDARY),
                    row![
                        smart_input(
                            i18n.t(
                                "Select file(s) or a folder",
                                "Выберите файл(ы) или папку с программой",
                            ),
                            &form.source_path,
                        )
                        .on_input(Message::FormSourcePathChanged)
                        .padding(8)
                        .style(theme::clean_input),
                        button(text(i18n.t("File(s)...", "Файл(ы)...")).size(12))
                            .padding([8, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::FormBrowseFiles),
                        button(text(i18n.t("Folder...", "Папка...")).size(12))
                            .padding([8, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::FormBrowseFolder),
                    ]
                    .spacing(6),
                ]
                .spacing(4),
            ]
            .spacing(10);

            if !is_multi_or_dir {
                col = col.push(
                    checkbox(
                        i18n.t("Compress to .7z (LZMA2)", "Сжать в .7z (LZMA2)"),
                        form.compress_to_7z,
                    )
                    .on_toggle(Message::FormCompressToggled)
                    .size(16),
                );
            }

            container(col)
                .padding(12)
                .width(Length::Fill)
                .style(theme::menu_bar_style)
                .into()
        }
    };

    let footer = row![
        horizontal_space(),
        button(text(i18n.t("Cancel", "Отмена")).size(13))
            .padding([9, 18])
            .style(theme::secondary_button)
            .on_press(Message::CloseModal),
        button(
            text(if form.editing_id.is_some() {
                i18n.t("Save changes", "Сохранить изменения")
            } else {
                i18n.t("Add program", "Добавить программу")
            })
            .size(13),
        )
        .padding([9, 18])
        .style(theme::primary_button)
        .on_press(Message::SubmitProgramForm),
    ]
    .spacing(10);

    let modal = container(
        scrollable(
            column![
                row![
                    text(heading)
                        .size(18)
                        .font(Font {
                            weight: iced::font::Weight::Bold,
                            ..Font::DEFAULT
                        })
                        .color(theme::TEXT_PRIMARY),
                    horizontal_space(),
                    button(text("×").size(16))
                        .padding([4, 10])
                        .style(theme::secondary_button)
                        .on_press(Message::CloseModal),
                ]
                .align_y(Alignment::Center),
                mode_tabs,
                basic_fields,
                mode_section,
                footer,
            ]
            .spacing(14)
            .padding(22),
        )
        .height(Length::Shrink),
    )
    .max_width(720)
    .max_height(680)
    .style(theme::modal_card);

    centered_backdrop(modal.into())
}

/// Modal showing newly detected programs on this PC.
pub fn new_programs_modal<'a>(
    new_programs: &'a [DetectedProgram],
    search_query: &'a str,
    lang: Language,
) -> Element<'a, Message> {
    let i18n = I18n::new(lang);
    let q = search_query.to_lowercase();
    let filtered: Vec<&DetectedProgram> = new_programs
        .iter()
        .filter(|p| {
            q.is_empty()
                || p.display_name.to_lowercase().contains(&q)
                || p.publisher
                    .as_deref()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&q)
        })
        .collect();

    let mut list_col = column![].spacing(8);
    if filtered.is_empty() {
        list_col = list_col.push(
            container(
                text(i18n.t(
                    "No new programs match your query.",
                    "Новых программ по вашему запросу не найдено.",
                ))
                .size(14)
                .color(theme::TEXT_SECONDARY),
            )
            .padding(24)
            .width(Length::Fill)
            .align_x(Alignment::Center),
        );
    } else {
        for prog in filtered {
            let ver = prog.display_version.as_deref().unwrap_or("—");
            let pub_name = prog
                .publisher
                .as_deref()
                .unwrap_or(i18n.t("Unknown publisher", "Неизвестный издатель"));
            let can_pack = prog
                .install_location
                .as_deref()
                .map(|p| std::path::Path::new(p).is_dir())
                .unwrap_or(false);

            let mut actions = row![
                button(text(i18n.t("To list", "В список")).size(12))
                    .padding([6, 10])
                    .style(theme::primary_button)
                    .on_press(Message::QuickAddDetectedListOnly(prog.key.clone())),
            ]
            .spacing(6);

            if can_pack {
                actions = actions.push(
                    button(text(i18n.t("Pack", "Упаковать")).size(12))
                        .padding([6, 10])
                        .style(theme::dark_button)
                        .on_press(Message::QuickAddDetectedPack(prog.key.clone())),
                );
            }

            actions = actions.push(
                button(text(i18n.t("+ Installer", "+ Установщик")).size(12))
                    .padding([6, 10])
                    .style(theme::secondary_button)
                    .on_press(Message::QuickAddDetectedWithInstaller(prog.key.clone())),
            );
            actions = actions.push(
                button(text(i18n.t("Hide", "Скрыть")).size(12))
                    .padding([6, 10])
                    .style(theme::secondary_button)
                    .on_press(Message::IgnoreDetectedProgram(prog.key.clone())),
            );

            let item = container(
                row![
                    column![
                        text(&prog.display_name)
                            .size(14)
                            .font(Font {
                                weight: iced::font::Weight::Semibold,
                                ..Font::DEFAULT
                            })
                            .color(theme::TEXT_PRIMARY),
                        text(i18n.publisher_version(pub_name, ver))
                            .size(12)
                            .color(theme::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    actions,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::card_style);

            list_col = list_col.push(item);
        }
    }

    let modal = container(
        column![
            row![
                column![
                    text(i18n.modal_new_programs_title(new_programs.len()))
                        .size(18)
                        .font(Font {
                            weight: iced::font::Weight::Bold,
                            ..Font::DEFAULT
                        })
                        .color(theme::TEXT_PRIMARY),
                    text(i18n.t(
                        "Choose which programs to add to your vault, pack with LZMA2, or hide.",
                        "Выберите, какие программы добавить в каталог, упаковать в LZMA2 или скрыть.",
                    ))
                    .size(12)
                    .color(theme::TEXT_SECONDARY),
                ]
                .spacing(2),
                horizontal_space(),
                button(text("×").size(16))
                    .padding([4, 10])
                    .style(theme::secondary_button)
                    .on_press(Message::CloseModal),
            ]
            .align_y(Alignment::Center),
            row![
                smart_input(
                    i18n.t("Filter by name or publisher...", "Фильтр по названию или издателю..."),
                    search_query,
                )
                .on_input(Message::NewModalSearchChanged)
                .padding(8)
                .style(theme::clean_input),
                button(text(i18n.t("Hide all remaining", "Скрыть все остальные")).size(12))
                    .padding([8, 12])
                    .style(theme::secondary_button)
                    .on_press(Message::IgnoreAllDetected),
            ]
            .spacing(10),
            scrollable(list_col).height(Length::Fixed(420.0)),
            row![
                horizontal_space(),
                button(text(i18n.t("Done", "Готово")).size(13))
                    .padding([8, 20])
                    .style(theme::primary_button)
                    .on_press(Message::CloseModal),
            ]
        ]
        .spacing(12)
        .padding(22),
    )
    .width(Length::Fixed(820.0))
    .style(theme::modal_card);

    centered_backdrop(modal.into())
}

/// Settings modal (including language selector).
pub fn settings_modal<'a>(
    settings: &'a AppSettings,
    data_dir: String,
    ignored_count: usize,
) -> Element<'a, Message> {
    let i18n = I18n::new(settings.language);
    let open_dir = data_dir.clone();
    let modal = container(
        column![
            row![
                text(i18n.t("SoftVault Settings", "Настройки SoftVault"))
                    .size(18)
                    .font(Font {
                        weight: iced::font::Weight::Bold,
                        ..Font::DEFAULT
                    })
                    .color(theme::TEXT_PRIMARY),
                horizontal_space(),
                button(text("×").size(16))
                    .padding([4, 10])
                    .style(theme::secondary_button)
                    .on_press(Message::CloseModal),
            ]
            .align_y(Alignment::Center),
            row![
                text(i18n.t("Interface language:", "Язык интерфейса:"))
                    .size(13)
                    .color(theme::TEXT_PRIMARY),
                horizontal_space(),
                button(text("English").size(12))
                    .padding([6, 14])
                    .style(theme::tab_button(settings.language == Language::En))
                    .on_press(Message::SettingLanguageChanged(Language::En)),
                button(text("Русский").size(12))
                    .padding([6, 14])
                    .style(theme::tab_button(settings.language == Language::Ru))
                    .on_press(Message::SettingLanguageChanged(Language::Ru)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            container(
                column![
                    text(i18n.t(
                        "Workspace data folder (catalog, icons, .7z packages):",
                        "Рабочая папка данных (каталог, иконки, .7z пакеты):",
                    ))
                    .size(12)
                    .color(theme::TEXT_SECONDARY),
                    row![
                        text(data_dir).size(13).color(theme::TEXT_PRIMARY),
                        horizontal_space(),
                        button(text(i18n.t("Open folder", "Открыть папку")).size(12))
                            .padding([6, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::OpenPath(open_dir)),
                    ]
                    .align_y(Alignment::Center),
                ]
                .spacing(6),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::menu_bar_style),
            checkbox(
                i18n.t(
                    "Scan for new programs on startup",
                    "Сканировать новые программы при каждом запуске",
                ),
                settings.scan_on_startup,
            )
            .on_toggle(Message::SettingScanOnStartupToggled)
            .size(16),
            checkbox(
                i18n.t(
                    "Show Windows system components and updates",
                    "Показывать системные компоненты и обновления Windows",
                ),
                settings.show_system_components,
            )
            .on_toggle(Message::SettingShowSystemToggled)
            .size(16),
            row![
                text(i18n.settings_ignored_count(ignored_count))
                    .size(13)
                    .color(theme::TEXT_SECONDARY),
                horizontal_space(),
                button(text(i18n.t("Clear hidden list", "Очистить список скрытых")).size(12))
                    .padding([6, 12])
                    .style(theme::secondary_button)
                    .on_press(Message::ClearIgnoredList),
            ]
            .align_y(Alignment::Center),
            row![
                text(i18n.t(
                    "Compression for folders & multi-file sets: LZMA2 / 7z (level 9). Single installers and .exe files are stored uncompressed by default.",
                    "Сжатие для папок и выбранных файлов: LZMA2 / 7z (уровень 9). Одиночные установщики и .exe по умолчанию хранятся без сжатия.",
                ))
                .size(13)
                .color(theme::TEXT_SECONDARY),
            ],
            row![
                horizontal_space(),
                button(text(i18n.t("Close", "Закрыть")).size(13))
                    .padding([8, 18])
                    .style(theme::primary_button)
                    .on_press(Message::CloseModal),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(14)
        .padding(22),
    )
    .width(Length::Fixed(580.0))
    .style(theme::modal_card);

    centered_backdrop(modal.into())
}

/// Destination folder modal for placing portable apps/scripts or unpacking packed programs.
pub fn install_target_modal<'a>(
    state: &'a InstallTargetState,
    lang: Language,
) -> Element<'a, Message> {
    let i18n = I18n::new(lang);
    let title = i18n.install_target_title(&state.program_name, state.is_packed_app);
    let subtitle = i18n.install_target_subtitle(&state.program_name, state.is_packed_app);

    let action_label = if state.is_packed_app {
        i18n.t("Install here", "Установить сюда")
    } else {
        i18n.t("Place here", "Поместить сюда")
    };

    let mut content = column![
        row![
            text(title)
                .size(17)
                .font(Font {
                    weight: iced::font::Weight::Bold,
                    ..Font::DEFAULT
                })
                .color(theme::TEXT_PRIMARY),
            horizontal_space(),
            button(text("×").size(16))
                .padding([4, 10])
                .style(theme::secondary_button)
                .on_press(Message::CloseModal),
        ]
        .align_y(Alignment::Center),
        text(subtitle).size(12).color(theme::TEXT_SECONDARY),
        column![
            text(i18n.t("Destination folder *", "Папка назначения *"))
                .size(12)
                .color(theme::TEXT_SECONDARY),
            row![
                smart_input(
                    i18n.t(
                        "Choose destination folder",
                        "Выберите папку, куда поместить содержимое",
                    ),
                    &state.target_dir,
                )
                .on_input(Message::InstallModalPathChanged)
                .padding(8)
                .style(theme::clean_input),
                button(text(i18n.t("Choose folder...", "Выбрать папку...")).size(12))
                    .padding([8, 12])
                    .style(theme::secondary_button)
                    .on_press(Message::InstallModalBrowseFolder),
            ]
            .spacing(8),
        ]
        .spacing(4),
    ]
    .spacing(14)
    .padding(22);

    if state.is_packed_app {
        content = content.push(
            row![
                checkbox(
                    i18n.t("Create Desktop shortcut", "Создать ярлык на рабочем столе"),
                    state.create_desktop_shortcut,
                )
                .on_toggle(Message::InstallModalShortcutToggled)
                .size(16),
                checkbox(
                    i18n.t("Create Start Menu shortcut", "Создать ярлык в меню «Пуск»"),
                    state.create_start_menu_shortcut,
                )
                .on_toggle(Message::InstallModalStartShortcutToggled)
                .size(16),
            ]
            .spacing(18),
        );
    }

    content = content.push(
        row![
            horizontal_space(),
            button(text(i18n.t("Cancel", "Отмена")).size(13))
                .padding([8, 16])
                .style(theme::secondary_button)
                .on_press(Message::CloseModal),
            button(text(action_label).size(13))
                .padding([8, 18])
                .style(theme::primary_button)
                .on_press(Message::ConfirmInstallTarget),
        ]
        .spacing(10),
    );

    let modal = container(content)
        .width(Length::Fixed(600.0))
        .style(theme::modal_card);

    centered_backdrop(modal.into())
}

/// Confirmation modal for one-way conversion Portable -> Workspace.
pub fn confirm_convert_modal<'a>(program_count: usize, lang: Language) -> Element<'a, Message> {
    let i18n = I18n::new(lang);
    let modal = container(
        column![
            row![
                text(i18n.t("Switch to Workspace mode?", "Перевести в рабочий режим?"))
                    .size(18)
                    .font(Font {
                        weight: iced::font::Weight::Bold,
                        ..Font::DEFAULT
                    })
                    .color(theme::TEXT_PRIMARY),
                horizontal_space(),
                button(text("×").size(16))
                    .padding([4, 10])
                    .style(theme::secondary_button)
                    .on_press(Message::CloseModal),
            ]
            .align_y(Alignment::Center),
            text(i18n.convert_extract_desc(program_count))
                .size(13)
                .color(theme::TEXT_PRIMARY),
            text(i18n.t(
                "All embedded data will be stripped from the .exe file (shrinking it to ~10 MB), and SoftVault will automatically restart in Workspace mode.",
                "Все встроенные данные будут удалены изнутри .exe файла (он уменьшится до ~10 МБ), после чего программа автоматически перезапустится в Рабочем режиме.",
            ))
            .size(13)
            .color(theme::TEXT_SECONDARY),
            text(i18n.t(
                "Note: this is a one-way conversion — you cannot switch back to Portable mode (in Workspace mode you can build a new standalone .exe installer).",
                "Внимание: переход односторонний — обратно в портативный режим переключиться нельзя (в Рабочем режиме можно собрать новый отдельный .exe установщик).",
            ))
            .size(12)
            .color(theme::DANGER),
            row![
                horizontal_space(),
                button(text(i18n.t("Cancel", "Отмена")).size(13))
                    .padding([8, 16])
                    .style(theme::secondary_button)
                    .on_press(Message::CloseModal),
                button(
                    text(i18n.t("Switch to Workspace mode", "Перевести в рабочий режим")).size(13),
                )
                .padding([8, 18])
                .style(theme::primary_button)
                .on_press(Message::ConfirmConvertToWorkspace),
            ]
            .spacing(10),
        ]
        .spacing(12)
        .padding(22),
    )
    .width(Length::Fixed(560.0))
    .style(theme::modal_card);

    centered_backdrop(modal.into())
}

/// Floating card context menu (`...`).
pub fn card_context_menu<'a>(
    entry: &'a ProgramEntry,
    status: &'a InstallStatus,
    anchor: Point,
    window_size: Size,
    can_toggle_7z: bool,
    lang: Language,
) -> Element<'a, Message> {
    let i18n = I18n::new(lang);
    let menu_width = 220.0_f32;
    let est_height = 240.0_f32;

    let left = (anchor.x - menu_width + 16.0)
        .max(12.0)
        .min((window_size.width - menu_width - 12.0).max(12.0));
    let top = (anchor.y + 8.0)
        .max(12.0)
        .min((window_size.height - est_height - 12.0).max(12.0));

    let mut items = column![
        menu_item(
            i18n.t("Edit", "Изменить"),
            Message::OpenEditModal(entry.id.clone()),
        ),
        menu_item(
            i18n.t("Change icon", "Сменить иконку"),
            Message::PickProgramIcon(entry.id.clone()),
        ),
    ]
    .spacing(2);

    if matches!(entry.kind, PackageKind::PackedInstalled { .. }) {
        items = items.push(menu_item(
            i18n.t("Repack from disk", "Перепаковать с диска"),
            Message::RepackProgram(entry.id.clone()),
        ));
    } else if can_toggle_7z {
        let label = if entry.package_compressed {
            i18n.t("Unpack from .7z", "Распаковать из 7z")
        } else {
            i18n.t("Pack to .7z", "Упаковать в 7z")
        };
        items = items.push(menu_item(
            label,
            Message::TogglePackageCompression(entry.id.clone()),
        ));
    }

    if !matches!(entry.kind, PackageKind::ListOnly) {
        let reinstall_label = match &entry.kind {
            PackageKind::StandaloneOrScript { .. } => {
                i18n.t("Place in folder...", "Поместить в папку...")
            }
            _ => i18n.t("Install / reinstall", "Установить / переустановить"),
        };
        items = items.push(menu_item(
            reinstall_label,
            Message::InstallProgram(entry.id.clone()),
        ));
    }

    if let Some(ref dir) = status.install_dir {
        if !dir.trim().is_empty() {
            items = items.push(menu_item(
                i18n.t("Open folder", "Открыть папку"),
                Message::OpenPath(dir.clone()),
            ));
        }
    }

    if let Some(ref url) = entry.homepage_url {
        if !url.trim().is_empty() {
            items = items.push(menu_item(
                i18n.t("Open website", "Открыть сайт"),
                Message::OpenPath(url.clone()),
            ));
        }
    }

    items = items.push(horizontal_rule(1));
    items = items.push(
        button(text(i18n.t("Delete", "Удалить")).size(13))
            .width(Length::Fill)
            .padding([7, 12])
            .style(theme::context_menu_danger_item)
            .on_press(Message::DeleteProgram(entry.id.clone())),
    );

    let popup = container(items)
        .width(Length::Fixed(menu_width))
        .padding(6)
        .style(theme::context_menu_popup);

    let positioned = container(opaque(popup))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top,
            right: 0.0,
            bottom: 0.0,
            left,
        });

    opaque(
        mouse_area(positioned)
            .on_press(Message::CloseContextMenu)
            .on_right_press(Message::CloseContextMenu),
    )
    .into()
}

fn menu_item<'a>(label: &'a str, msg: Message) -> Element<'a, Message> {
    button(text(label).size(13))
        .width(Length::Fill)
        .padding([7, 12])
        .style(theme::context_menu_item)
        .on_press(msg)
        .into()
}

/// Busy progress modal overlay.
pub fn busy_overlay<'a>(status_text: &'a str, lang: Language) -> Element<'a, Message> {
    let i18n = I18n::new(lang);
    let modal = container(
        column![
            text(i18n.t("Operation in progress...", "Выполняется операция..."))
                .size(16)
                .font(Font {
                    weight: iced::font::Weight::Bold,
                    ..Font::DEFAULT
                })
                .color(theme::TEXT_PRIMARY),
            text(status_text).size(13).color(theme::TEXT_SECONDARY),
            text(i18n.t(
                "Please wait while files are being processed.",
                "Пожалуйста, подождите — выполняется обработка файлов.",
            ))
            .size(12)
            .color(theme::TEXT_MUTED),
        ]
        .spacing(10)
        .padding(24)
        .align_x(Alignment::Center),
    )
    .width(Length::Fixed(460.0))
    .style(theme::modal_card);

    centered_backdrop(modal.into())
}

fn mode_btn(label: &str, mode: AddModeChoice, active: AddModeChoice) -> Element<'_, Message> {
    button(text(label).size(12))
        .padding([7, 12])
        .style(theme::tab_button(mode == active))
        .on_press(Message::FormModeChanged(mode))
        .into()
}

fn labeled_input<'a>(
    label: &'a str,
    placeholder: &'a str,
    value: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    column![
        text(label).size(12).color(theme::TEXT_SECONDARY),
        smart_input(placeholder, value)
            .on_input(on_input)
            .padding(8)
            .style(theme::clean_input),
    ]
    .spacing(4)
    .width(Length::Fill)
    .into()
}

fn centered_backdrop<'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    opaque(
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(theme::modal_backdrop),
    )
    .into()
}
