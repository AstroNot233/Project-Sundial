// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Axolotl Launcher UI layer: design tokens and the component vocabulary the
//! frontend is allowed to use.
//!
//! Presentation comes from [GPUI Kit](https://gpui-kit.com) — its `gpui-base`
//! behaviour layer, its `gpui-component` styled components, and the Lucide
//! assets bundle. This crate re-exports and styles Kit controls
//! under one import path so the frontend never reaches into Kit internals, and
//! it owns the app-specific palette.
//!
//! Swapping the component system later means rewriting this crate alone.

mod asset_source;
mod breadcrumb;
mod button;
mod card;
mod cart;
mod controls;
mod feedback;
mod home;
mod indicators;
mod list;
mod loader;
mod menu;
mod overlays;
mod palette;
mod select;
mod shell;
mod tabs;
mod toggle;
mod tokens;
mod toolbar;
mod tooltip;

// Enable the styled components' support for Base's observed elements in tests.
#[cfg(feature = "test-support")]
use gpui_component as _;

pub use asset_source::{DesignIcon, LauncherAssets};
pub use breadcrumb::{breadcrumb, breadcrumb_item};
pub use button::Button;
pub use card::{
    card_art, card_body, card_footer, card_loader, gallery_badge, gallery_body, gallery_cover,
    gallery_favorite, instance_card, new_instance_card,
};
pub use cart::{
    NoteTone, cart_art, cart_caption, cart_field, cart_field_trigger, cart_header_action,
    cart_hint, cart_install_button, cart_instance_meta, cart_instance_selector, cart_list,
    cart_list_header, cart_list_title, cart_note, cart_pack_summary, cart_panel, cart_progress_row,
    cart_remove_button, cart_row, cart_row_name, cart_row_status, cart_row_text, cart_section,
};
pub use controls::{
    active_filter_button, active_select, add_button, compact_secondary_button, compact_select,
    filled_icon_button, filter_button, glass_button, launch_button, outlined_button, play_button,
    prepend_icon_button, primary_button, search_input, secondary_button, square_icon_button,
    text_input, tonal_button,
};
pub use feedback::{ProgressState, QuietProgress, quiet_progress, quiet_toast, quiet_toast_action};
pub use home::{
    home_account, home_dock, home_dock_actions, home_stat, home_stats, home_version_block,
    home_version_loader,
};
pub use indicators::{TagKind, category_chip, edge_tabs, navigation_rail, navigation_tile, tag};
pub use list::{
    ListColumn, ListRowKind, ListSort, list_action_spacer, list_actions, list_art, list_badge,
    list_cell, list_description, list_game_version, list_group_header, list_group_toggle,
    list_header, list_header_cell, list_icon_button, list_loader, list_meta, list_meta_line,
    list_primary, list_row, list_section_label, list_slot_icon, list_stat, list_stat_line,
    list_title, list_update_icon, list_version,
};
pub use loader::{LoaderMark, loader_mark};
pub use menu::{
    QuietFilterItem, QuietFilterMenu, QuietMenu, QuietMenuItem, quiet_dropdown,
    quiet_filter_dropdown,
};
pub use overlays::{
    ConfirmationKind, open_quiet_confirmation, open_quiet_dialog, quiet_popover, quiet_tooltip,
};
pub use palette::Palette;
pub use select::{Select, SelectEvent, SelectState};
pub use shell::{shell_title_bar, shell_window_options};
pub use tabs::QuietTabs;
pub use toggle::{CheckboxState, QuietSwitch, quiet_checkbox, quiet_row_checkbox};
pub use toolbar::{
    detail_header_surface, detail_header_title, detail_toolbar_surface, toolbar_divider,
    toolbar_surface,
};

#[cfg(feature = "test-support")]
pub use gpui_kit::base::test_support::snapshots as accessibility_snapshots;

pub use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, IconName, IndexPath, Placement, Sizable, Size, StyledExt,
    WindowExt,
    button::ButtonVariants,
    checkbox::Checkbox,
    dialog::{Dialog, DialogEntrance, DialogFooter},
    group_box::{GroupBox, GroupBoxVariants},
    h_flex,
    input::{Input, InputEvent, InputState, NumberInput, Textarea, TextareaState},
    label::Label,
    link::Link,
    notification::NotificationType,
    pagination::Pagination,
    progress::Progress,
    radio::RadioGroup,
    resizable::{HandleEdge, resize_handle},
    scroll::{ScrollableElement, ScrollableMask, Scrollbar, ScrollbarMode},
    select::{SearchableVec, SelectDelegate, SelectItem},
    separator::Separator,
    set_locale as set_component_locale,
    sidebar::{Sidebar, SidebarMenu},
    skeleton::Skeleton,
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    tab::{Tab, TabBar},
    text::{MarkdownExtensions, MarkdownNode, TextView, TextViewState},
    tooltip::Tooltip,
    v_flex,
};
pub use gpui_kit::{self as kit, *};

/// Decodes the embedded application icon for the X11 window backend.
#[cfg(target_os = "linux")]
pub fn application_icon() -> std::sync::Arc<image::RgbaImage> {
    let png = include_bytes!("../../../packaging/icons/axolotl-launcher.png");
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("decode the embedded Axolotl Launcher icon");
    std::sync::Arc::new(image.into_rgba8())
}
